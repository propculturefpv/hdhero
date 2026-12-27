//! Sound from the goggles' input: encoded for the recording, or straight to
//! the headphones.

use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use aw_sys::*;
use hdhero_common::{debug, error};

use crate::conf::{Sound, SoundCodec};
use crate::mpp::{check, first_free, Code, NONE};
use crate::venc::bytes;

fn attributes(sound: &Sound) -> AIO_ATTR_S {
    AIO_ATTR_S {
        u32ChnCnt: sound.channels as u32,
        enSamplerate: sound.sample_rate as AUDIO_SAMPLE_RATE_E,
        enBitwidth: (sound.bits / 8 - 1) as AUDIO_BIT_WIDTH_E,
        ..Default::default()
    }
}

fn open_input(device: AUDIO_DEV) -> Result<AI_CHN, Code> {
    // SAFETY: plain numbers.
    first_free("sound input", K_AIO_MAX_CHN_NUM, |c| unsafe { AW_MPI_AI_CreateChn(device, c) })
}

fn close_input(device: AUDIO_DEV, channel: AI_CHN, disable_device: bool) {
    // SAFETY: plain numbers.
    unsafe {
        AW_MPI_AI_ResetChn(device, channel);
        AW_MPI_AI_DestroyChn(device, channel);
        if disable_device {
            AW_MPI_AI_Disable(device);
        }
    }
}

/// Input to encoder.
pub struct Capture {
    device: AUDIO_DEV,
    input: AI_CHN,
    output: AENC_CHN,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn new() -> Self {
        Self { device: 0, input: NONE, output: NONE, stop: Default::default(), thread: None }
    }

    /// After an error call `stop`, which takes down what is there.
    pub fn prepare(&mut self, sound: &Sound, codec: &SoundCodec) -> Result<(), Code> {
        self.device = sound.device;
        let encoder = AENC_CHN_ATTR_S {
            AeAttr: AENC_ATTR_S {
                Type: if codec.aac { PT_AAC } else { PT_MP3 },
                sampleRate: sound.sample_rate,
                channels: sound.channels,
                bitRate: codec.bits_per_second,
                bitsPerSample: sound.bits,
                attachAACHeader: 1, // ADTS, which both file types need.
            },
        };
        // SAFETY: all pointers are valid during the calls.
        unsafe {
            AW_MPI_AI_SetPubAttr(self.device, &attributes(sound));
            self.input = open_input(self.device)?;
            let mut callback = MPPCallbackInfo { cookie: ptr::null_mut(), callback: None };
            AW_MPI_AI_RegisterCallback(self.device, self.input, &mut callback);
            self.output = first_free("sound encoder", K_AENC_MAX_CHN_NUM, |c| AW_MPI_AENC_CreateChn(c, &encoder))?;
            callback.callback = Some(ignore_event);
            AW_MPI_AENC_RegisterCallback(self.output, &mut callback);
            let mut from = MPP_CHN_S { mModId: MOD_ID_AI, mDevId: self.device, mChnId: self.input };
            let mut to = MPP_CHN_S { mModId: MOD_ID_AENC, mDevId: 0, mChnId: self.output };
            check("connect sound to encoder", AW_MPI_SYS_Bind(&mut from, &mut to))
        }
    }

    /// `on_frame` gets the data and its time in microseconds.
    pub fn start(&mut self, mut on_frame: impl FnMut(&[u8], u64) + Send + 'static) -> Result<(), Code> {
        // SAFETY: plain numbers.
        unsafe {
            check("start sound input", AW_MPI_AI_EnableChn(self.device, self.input))?;
            check("start sound encoder", AW_MPI_AENC_StartRecvPcm(self.output))?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        let output = self.output;
        let thread = std::thread::Builder::new().name("aenc".into()).spawn(move || {
            while !stop.load(Relaxed) {
                let mut stream = AUDIO_STREAM_S::default();
                // SAFETY: the pointer is valid, and the data is used before the
                // library gets its buffer back.
                unsafe {
                    if AW_MPI_AENC_GetStream(output, &mut stream, 100) == 0 {
                        on_frame(bytes(stream.pStream.cast(), stream.mLen as u32), stream.mTimeStamp as u64);
                        AW_MPI_AENC_ReleaseStream(output, &mut stream);
                    } else {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            }
            debug!("sound encoder thread ends");
        });
        self.thread = Some(thread.map_err(|e| {
            error!("sound thread: {e}");
            NONE
        })?);
        Ok(())
    }

    /// `disable_device`: the headphones do not use the input either.
    pub fn stop(&mut self, disable_device: bool) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // SAFETY: plain numbers. The order is the vendor's.
        unsafe {
            if self.input >= 0 {
                AW_MPI_AI_DisableChn(self.device, self.input);
            }
            if self.output >= 0 {
                AW_MPI_AENC_StopRecvPcm(self.output);
            }
            if self.input >= 0 {
                close_input(self.device, self.input, disable_device);
            }
            if self.output >= 0 {
                AW_MPI_AENC_ResetChn(self.output);
                AW_MPI_AENC_DestroyChn(self.output);
            }
        }
        (self.input, self.output) = (NONE, NONE);
    }
}

/// Input to headphones. The libraries move the sound by themselves.
pub struct Monitor {
    device: AUDIO_DEV,
    input: AI_CHN,
    output: AO_CHN,
    clock: CLOCK_CHN,
}

const HEADPHONES: AUDIO_DEV = 0;

impl Monitor {
    pub fn new() -> Self {
        Self { device: 0, input: NONE, output: NONE, clock: NONE }
    }

    pub fn playing(&self) -> bool {
        self.clock >= 0
    }

    /// After an error call `stop`, which takes down what is there.
    pub fn start(&mut self, sound: &Sound) -> Result<(), Code> {
        if self.output >= 0 {
            return Ok(());
        }
        self.device = sound.device;
        let attributes = attributes(sound);
        let mut clock = CLOCK_CHN_ATTR_S { nWaitMask: 1 << K_CLOCK_PORT_INDEX_AUDIO, ..Default::default() };
        // SAFETY: all pointers are valid during the calls.
        unsafe {
            AW_MPI_AI_SetPubAttr(self.device, &attributes);
            AW_MPI_AO_SetPubAttr(HEADPHONES, &attributes);
            AW_MPI_AI_Enable(self.device);
            AW_MPI_AO_Enable(HEADPHONES);
            self.input = open_input(self.device)?;
            self.output = first_free("sound output", K_AIO_MAX_CHN_NUM, |c| AW_MPI_AO_EnableChn(HEADPHONES, c))?;
            let clock: *mut _ = &mut clock;
            self.clock = first_free("clock", K_CLOCK_MAX_CHN_NUM, |c| AW_MPI_CLOCK_CreateChn(c, clock))?;
            let mut callback = MPPCallbackInfo { cookie: ptr::null_mut(), callback: Some(ignore_event) };
            AW_MPI_AO_RegisterCallback(HEADPHONES, self.output, &mut callback);

            let mut input = MPP_CHN_S { mModId: MOD_ID_AI, mDevId: self.device, mChnId: self.input };
            let mut output = MPP_CHN_S { mModId: MOD_ID_AO, mDevId: HEADPHONES, mChnId: self.output };
            let mut clock = MPP_CHN_S { mModId: MOD_ID_CLOCK, mDevId: 0, mChnId: self.clock };
            let _ = check("connect input to headphones", AW_MPI_SYS_Bind(&mut input, &mut output));
            check("connect clock to headphones", AW_MPI_SYS_Bind(&mut clock, &mut output))?;

            AW_MPI_CLOCK_Start(self.clock);
            check("start sound input", AW_MPI_AI_EnableChn(self.device, self.input))?;
            check("start headphones", AW_MPI_AO_StartChn(HEADPHONES, self.output))
        }
    }

    /// `disable_device`: no recording uses the input either.
    pub fn stop(&mut self, disable_device: bool) {
        // SAFETY: plain numbers. The order is the vendor's.
        unsafe {
            if self.input >= 0 {
                AW_MPI_AI_DisableChn(self.device, self.input);
            }
            if self.clock >= 0 {
                AW_MPI_CLOCK_Stop(self.clock);
            }
            if self.output >= 0 {
                AW_MPI_AO_StopChn(HEADPHONES, self.output);
                AW_MPI_AO_DisableChn(HEADPHONES, self.output);
            }
            if self.input >= 0 {
                close_input(self.device, self.input, disable_device);
            }
            if self.clock >= 0 {
                AW_MPI_CLOCK_DestroyChn(self.clock);
            }
        }
        (self.input, self.output, self.clock) = (NONE, NONE, NONE);
    }
}

unsafe extern "C" fn ignore_event(
    _cookie: *mut std::ffi::c_void,
    _channel: *mut MPP_CHN_S,
    _event: MPP_EVENT_TYPE,
    _data: *mut std::ffi::c_void,
) -> ERRORTYPE {
    0
}
