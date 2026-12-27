//! What comes out of the source: the picture to the panel and the sound to the
//! headphones, each through a decoder.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::Arc;

use aw_sys::*;

use super::library::{check, first_free, Code};
use super::source::{Picture as PictureInfo, Sound as SoundInfo, Source};
use crate::ffi::{self, g_setting};
use crate::log::debug;

/// "No channel".
const NONE: i32 = -1;
/// The sound output. There is one.
pub const SPEAKER: AUDIO_DEV = 0;
/// The panel. There is one, and layer 8 on it belongs to the menu.
const PANEL: VO_DEV = 0;
const MENU: VO_LAYER = 8;

/// What the libraries need when they report something, from threads of their own.
/// A channel is in here for as long as it is open.
pub struct Shared {
    pub source_ended: AtomicBool,
    picture_decoder: AtomicI32,
    layer: AtomicI32,
    screen: AtomicI32,
    sound_decoder: AtomicI32,
    speaker: AtomicI32,
    picture: End,
    sound: End,
}

/// How far the end of the clip has come. A decoder still has something when the
/// file ends, and so has the output when the decoder ends.
#[derive(Default)]
struct End {
    decoder_told: AtomicBool,
    decoder_ended: AtomicBool,
    output_told: AtomicBool,
    output_ended: AtomicBool,
}

impl End {
    fn reset(&self) {
        for part in [&self.decoder_told, &self.decoder_ended, &self.output_told, &self.output_ended] {
            part.store(false, Relaxed);
        }
    }
}

fn open(channel: &AtomicI32) -> Option<i32> {
    Some(channel.load(Relaxed)).filter(|&channel| channel != NONE)
}

impl Shared {
    pub fn new() -> Self {
        let none = || AtomicI32::new(NONE);
        Self {
            source_ended: AtomicBool::new(false),
            picture_decoder: none(),
            layer: none(),
            screen: none(),
            sound_decoder: none(),
            speaker: none(),
            picture: End::default(),
            sound: End::default(),
        }
    }

    /// For a channel that is closed before `self` goes away.
    pub fn callback(&self) -> MPPCallbackInfo {
        MPPCallbackInfo { cookie: (&raw const *self).cast_mut().cast(), callback: Some(report) }
    }

    /// The file is at its end.
    fn end_picture_decoder(&self) {
        if !self.picture.decoder_told.load(Relaxed) {
            if let Some(channel) = open(&self.picture_decoder) {
                // SAFETY: it is open.
                unsafe { AW_MPI_VDEC_SetStreamEof(channel, 1) };
            }
            self.picture.decoder_told.store(true, Relaxed);
        }
    }

    fn end_sound_decoder(&self) {
        if !self.sound.decoder_told.load(Relaxed) {
            if let Some(channel) = open(&self.sound_decoder) {
                // SAFETY: it is open.
                unsafe { AW_MPI_ADEC_SetStreamEof(channel, 1) };
            }
            self.sound.decoder_told.store(true, Relaxed);
        }
    }

    fn end_screen(&self) {
        if let Some(channel) = open(&self.screen) {
            // SAFETY: it is open.
            unsafe { AW_MPI_VO_SetStreamEof(self.layer.load(Relaxed), channel, 1) };
        }
    }

    fn end_speaker(&self) {
        if let Some(channel) = open(&self.speaker) {
            // SAFETY: it is open.
            unsafe { AW_MPI_AO_SetStreamEof(SPEAKER, channel, 1, 0) };
        }
    }

    /// Pass the end of the file on, as far as it has come.
    pub fn pass_end_on(&self) {
        self.end_picture_decoder();
        if self.picture.decoder_ended.load(Relaxed) && !self.picture.output_told.load(Relaxed) {
            self.end_screen();
            self.picture.output_told.store(true, Relaxed);
        }
        self.end_sound_decoder();
        if self.sound.decoder_ended.load(Relaxed) && !self.sound.output_told.load(Relaxed) {
            self.end_speaker();
            self.sound.output_told.store(true, Relaxed);
        }
    }

    /// The last picture was shown.
    pub fn has_ended(&self) -> bool {
        self.picture.output_ended.load(Relaxed)
    }
}

/// Called by the libraries.
///
/// # Safety
/// `shared` comes from `Shared::callback`.
unsafe extern "C" fn report(
    shared: *mut c_void,
    from: *mut MPP_CHN_S,
    event: MPP_EVENT_TYPE,
    _: *mut c_void,
) -> ERRORTYPE {
    if event != MPP_EVENT_NOTIFY_EOF {
        return 0;
    }
    // SAFETY: it outlives the channel, and both pointers are valid during the call.
    let (shared, module) = unsafe { (&*shared.cast::<Shared>(), (*from).mModId) };
    debug!("end of the clip at {module}");
    match module {
        MOD_ID_DEMUX => {
            shared.source_ended.store(true, Relaxed);
            shared.end_picture_decoder();
            shared.end_sound_decoder();
        }
        MOD_ID_VDEC => {
            shared.end_screen();
            shared.picture.decoder_ended.store(true, Relaxed);
        }
        MOD_ID_VOU => shared.picture.output_ended.store(true, Relaxed),
        MOD_ID_ADEC => {
            shared.end_speaker();
            shared.sound.decoder_ended.store(true, Relaxed);
        }
        MOD_ID_AO => shared.sound.output_ended.store(true, Relaxed),
        _ => {}
    }
    0
}

type Place = (MOD_ID_E, i32, i32);

/// Send what comes out of the one into the other.
pub fn bind(from: Place, to: Place) {
    let [mut from, mut to] =
        [from, to].map(|(module, device, channel)| MPP_CHN_S { mModId: module, mDevId: device, mChnId: channel });
    // SAFETY: both are valid during the call.
    unsafe { AW_MPI_SYS_Bind(&mut from, &mut to) };
}

/// The picture. It is there only if all of it could be opened.
pub struct Picture {
    shared: Arc<Shared>,
    decoder: VDEC_CHN,
    screen: Screen,
}

impl Picture {
    pub fn open(source: &Source, shared: &Arc<Shared>) -> Result<Self, Code> {
        let decoder = open_picture_decoder(&source.picture)?;
        shared.picture_decoder.store(decoder, Relaxed);
        // SAFETY: it is open.
        unsafe { AW_MPI_VDEC_RegisterCallback(decoder, &mut shared.callback()) };
        let screen = Screen::open(shared).inspect_err(|_| close_picture_decoder(shared, decoder))?;
        let place = (MOD_ID_VOU, screen.layer, screen.channel);
        bind((MOD_ID_DEMUX, 0, source.demuxer), (MOD_ID_VDEC, 0, decoder));
        bind((MOD_ID_VDEC, 0, decoder), place);
        bind((MOD_ID_CLOCK, 0, source.clock), place);
        Ok(Self { shared: shared.clone(), decoder, screen })
    }

    pub fn start(&self) -> Result<(), Code> {
        // SAFETY: both are open.
        let result = unsafe {
            AW_MPI_VDEC_StartRecvStream(self.decoder);
            check(AW_MPI_VO_StartChn(self.screen.layer, self.screen.channel))
        };
        self.shared.picture.reset();
        result
    }

    pub fn pause(&self) {
        // SAFETY: both are open.
        unsafe {
            AW_MPI_VDEC_Pause(self.decoder);
            AW_MPI_VO_PauseChn(self.screen.layer, self.screen.channel);
        }
    }

    /// The output goes first, as it gives its pictures back to the decoder.
    pub fn stop(&self) {
        // SAFETY: both are open.
        unsafe {
            AW_MPI_VO_StopChn(self.screen.layer, self.screen.channel);
            AW_MPI_VDEC_StopRecvStream(self.decoder);
        }
    }

    /// Forget what is on its way.
    pub fn seek(&self) {
        let Screen { layer, channel, .. } = self.screen;
        // SAFETY: both are open.
        unsafe {
            AW_MPI_VDEC_SetStreamEof(self.decoder, 0);
            AW_MPI_VO_SetStreamEof(layer, channel, 0);
            AW_MPI_VDEC_Seek(self.decoder);
            AW_MPI_VO_Seek(layer, channel);
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // The output gives its pictures back to the decoder, so it goes first.
        self.screen.close();
        close_picture_decoder(&self.shared, self.decoder);
    }
}

fn open_picture_decoder(picture: &PictureInfo) -> Result<VDEC_CHN, Code> {
    // SAFETY: zeros are fine for plain numbers.
    let mut attributes: VDEC_CHN_ATTR_S = unsafe { std::mem::zeroed() };
    attributes.mType = picture.codec;
    attributes.mPicWidth = picture.width.into();
    attributes.mPicHeight = picture.height.into();
    attributes.mOutputPixelFormat = MM_PIXEL_FORMAT_YVU_PLANAR_420;
    attributes.__bindgen_anon_1.mVdecVideoAttr = VDEC_ATTR_VIDEO_S { mMode: VIDEO_MODE_FRAME, ..Default::default() };
    // SAFETY: the attributes are copied.
    let open = |channel| unsafe { AW_MPI_VDEC_CreateChn(channel, &attributes) };
    first_free("video decoder", K_VDEC_MAX_CHN_NUM, |code| code == K_ERR_VDEC_EXIST, open)
}

fn close_picture_decoder(shared: &Shared, channel: VDEC_CHN) {
    // SAFETY: it was opened by us, and nothing uses it any more.
    unsafe { AW_MPI_VDEC_DestroyChn(channel) };
    shared.picture_decoder.store(NONE, Relaxed);
}

/// A layer on the panel, below the menu.
struct Screen {
    shared: Arc<Shared>,
    layer: VO_LAYER,
    channel: VO_CHN,
}

impl Screen {
    fn open(shared: &Arc<Shared>) -> Result<Self, Code> {
        // SAFETY: plain numbers.
        unsafe {
            AW_MPI_VO_Enable(PANEL);
            AW_MPI_VO_AddOutsideVideoLayer(MENU);
        }
        // SAFETY: a plain number.
        let layer =
            first_free("layer", K_VO_MAX_LAYER_NUM, |_| true, |layer| unsafe { AW_MPI_VO_EnableVideoLayer(layer) })
                .inspect_err(|_| close_panel())?;
        let (width, height) = if cfg!(feature = "boxpro") { (1280, 720) } else { (1920, 1080) };
        // SAFETY: zeros are fine for plain numbers, and the library fills them in.
        unsafe {
            let mut panel: VO_PUB_ATTR_S = std::mem::zeroed();
            AW_MPI_VO_GetPubAttr(PANEL, &mut panel);
            panel.enIntfType = K_VO_INTF_BT1120 as VO_INTF_TYPE_E;
            panel.enIntfSync = VO_OUTPUT_NTSC;
            AW_MPI_VO_SetPubAttr(PANEL, &panel);
            let mut attributes: VO_VIDEO_LAYER_ATTR_S = std::mem::zeroed();
            AW_MPI_VO_GetVideoLayerAttr(layer, &mut attributes);
            attributes.stDispRect = RECT_S { X: 0, Y: 0, Width: width, Height: height };
            attributes.enPixFormat = MM_PIXEL_FORMAT_YVU_PLANAR_420;
            AW_MPI_VO_SetVideoLayerAttr(layer, &attributes);
        }
        // SAFETY: plain numbers.
        let open = |channel| unsafe { AW_MPI_VO_EnableChn(layer, channel) };
        let channel = first_free("video output", K_VO_MAX_CHN_NUM, |code| code == K_ERR_VO_CHN_NOT_DISABLE, open)
            .inspect_err(|_| close_layer(layer))?;
        shared.layer.store(layer, Relaxed);
        shared.screen.store(channel, Relaxed);
        // SAFETY: it is open.
        unsafe {
            AW_MPI_VO_RegisterCallback(layer, channel, &mut shared.callback());
            AW_MPI_VO_SetChnDispBufNum(layer, channel, 2);
        }
        Ok(Self { shared: shared.clone(), layer, channel })
    }

    /// Once.
    fn close(&mut self) {
        // SAFETY: it was opened by us.
        unsafe { AW_MPI_VO_DisableChn(self.layer, self.channel) };
        self.shared.screen.store(NONE, Relaxed);
        close_layer(self.layer);
    }
}

fn close_layer(layer: VO_LAYER) {
    // SAFETY: it was opened by us, and its channel is closed.
    unsafe { AW_MPI_VO_DisableVideoLayer(layer) };
    close_panel();
}

fn close_panel() {
    // SAFETY: plain numbers.
    unsafe {
        AW_MPI_VO_RemoveOutsideVideoLayer(MENU);
        AW_MPI_VO_Disable(PANEL);
    }
}

/// The sound. A clip without is better than none, so this has what could be opened.
pub struct Sound {
    shared: Arc<Shared>,
    decoder: Option<ADEC_CHN>,
    speaker: Option<AO_CHN>,
}

impl Sound {
    pub fn open(info: &SoundInfo, source: &Source, shared: &Arc<Shared>) -> Self {
        let attributes = ADEC_CHN_ATTR_S {
            mType: info.codec,
            sampleRate: info.rate.into(),
            channels: info.channels.into(),
            bitsPerSample: info.bits.into(),
            ..Default::default()
        };
        // SAFETY: the attributes are copied.
        let open = |channel| unsafe { AW_MPI_ADEC_CreateChn(channel, &attributes) };
        let decoder = first_free("sound decoder", K_ADEC_MAX_CHN_NUM, |code| code == K_ERR_ADEC_EXIST, open).ok();
        if let Some(decoder) = decoder {
            shared.sound_decoder.store(decoder, Relaxed);
            // SAFETY: it is open.
            unsafe { AW_MPI_ADEC_RegisterCallback(decoder, &mut shared.callback()) };
            bind((MOD_ID_DEMUX, 0, source.demuxer), (MOD_ID_ADEC, 0, decoder));
        }

        let speaker = open_speaker(info.channels.into(), info.bits, info.rate.into()).ok();
        if let Some(speaker) = speaker {
            shared.speaker.store(speaker, Relaxed);
            // SAFETY: it is open.
            unsafe { AW_MPI_AO_RegisterCallback(SPEAKER, speaker, &mut shared.callback()) };
            if let Some(decoder) = decoder {
                bind((MOD_ID_ADEC, 0, decoder), (MOD_ID_AO, 0, speaker));
            }
            bind((MOD_ID_CLOCK, 0, source.clock), (MOD_ID_AO, 0, speaker));
        }
        Self { shared: shared.clone(), decoder, speaker }
    }

    pub fn start(&self) {
        // SAFETY: what is there is open. The mixer may be used at any time.
        unsafe {
            if let Some(speaker) = self.speaker {
                ffi::dvr_mute_live_audio();
                AW_MPI_AO_StartChn(SPEAKER, speaker);
                ffi::dvr_set_dvr_audio_volume(g_setting.record.dvr_audio_volume);
            }
            if let Some(decoder) = self.decoder {
                AW_MPI_ADEC_StartRecvStream(decoder);
            }
        }
        self.shared.sound.reset();
    }

    pub fn pause(&self) {
        // SAFETY: what is there is open.
        unsafe {
            if let Some(decoder) = self.decoder {
                AW_MPI_ADEC_Pause(decoder);
            }
            if let Some(speaker) = self.speaker {
                AW_MPI_AO_PauseChn(SPEAKER, speaker);
            }
        }
    }

    pub fn stop(&self) {
        // SAFETY: as in `start`.
        unsafe {
            if let Some(decoder) = self.decoder {
                AW_MPI_ADEC_StopRecvStream(decoder);
            }
            if let Some(speaker) = self.speaker {
                AW_MPI_AO_StopChn(SPEAKER, speaker);
                ffi::dvr_restore_live_audio();
            }
        }
    }

    /// Forget what is on its way. The output first: what it still has is in the
    /// memory of the decoder, which is gone once that starts anew.
    pub fn seek(&self) {
        // SAFETY: what is there is open.
        unsafe {
            if let Some(decoder) = self.decoder {
                AW_MPI_ADEC_SetStreamEof(decoder, 0);
            }
            if let Some(speaker) = self.speaker {
                AW_MPI_AO_SetStreamEof(SPEAKER, speaker, 0, 0);
                if AW_MPI_AO_Seek(SPEAKER, speaker) != 0 {
                    return;
                }
            }
            if let Some(decoder) = self.decoder {
                AW_MPI_ADEC_Seek(decoder);
            }
        }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        close_speaker(self.speaker);
        self.shared.speaker.store(NONE, Relaxed);
        if let Some(decoder) = self.decoder {
            // SAFETY: it was opened by us.
            unsafe { AW_MPI_ADEC_DestroyChn(decoder) };
            self.shared.sound_decoder.store(NONE, Relaxed);
        }
    }
}

/// Also after an error, `close_speaker` has to follow.
pub fn open_speaker(channels: u32, bits: u16, rate: u32) -> Result<AO_CHN, Code> {
    let attributes = AIO_ATTR_S {
        u32ChnCnt: channels,
        enBitwidth: (i32::from(bits / 8) - 1) as AUDIO_BIT_WIDTH_E,
        enSamplerate: rate,
        ..Default::default()
    };
    // SAFETY: the attributes are copied.
    unsafe {
        AW_MPI_AO_SetPubAttr(SPEAKER, &attributes);
        AW_MPI_AO_Enable(SPEAKER);
    }
    // SAFETY: plain numbers.
    let open = |channel| unsafe { AW_MPI_AO_EnableChn(SPEAKER, channel) };
    first_free("sound output", K_AIO_MAX_CHN_NUM, |code| code == K_ERR_AO_EXIST, open)
}

pub fn close_speaker(channel: Option<AO_CHN>) {
    // SAFETY: `open_speaker` opened the channel and turned the output on.
    unsafe {
        if let Some(channel) = channel {
            AW_MPI_AO_DisableChn(SPEAKER, channel);
        }
        AW_MPI_AO_Disable(SPEAKER);
    }
}
