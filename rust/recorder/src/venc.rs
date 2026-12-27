//! Capture port to hardware video encoder.

use std::slice;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::thread::JoinHandle;

use aw_sys::*;
use hdhero_common::share::Frame;
use hdhero_common::{debug, error, warning};

use crate::conf::{Codec, Input, Rate, Video};
use crate::mpp::{check, first_free, Code, NONE};
use crate::sps;

const PORT: VI_DEV = 0;
const ISP: ISP_DEV = 0;
/// From linux/videodev2.h: whole pictures, not interlaced fields.
const V4L2_FIELD_NONE: u32 = 1;
const CAPTURE_BUFFERS: u32 = 7;
const FRAME_TIMEOUT_MS: i32 = 4000;

/// Bring up the media libraries. Once per process, before anything else.
pub fn init() -> Result<(), Code> {
    let conf = MPP_SYS_CONF_S { nAlignWidth: 32, ..Default::default() };
    // SAFETY: the pointer is valid during the call.
    unsafe {
        AW_MPI_SYS_SetConf(&conf);
        check("media system init", AW_MPI_SYS_Init())
    }
}

pub fn exit() {
    // SAFETY: no arguments. Every channel is gone by now.
    unsafe { AW_MPI_SYS_Exit() };
}

/// A running encoder, as seen from its frame callback.
#[derive(Clone, Copy)]
pub struct Channel {
    id: VENC_CHN,
    codec: Codec,
    fps: i32,
}

impl Channel {
    pub fn request_key_frame(self) {
        // SAFETY: plain numbers.
        unsafe { AW_MPI_VENC_RequestIDR(self.id, 1) };
    }

    /// Stream headers with the frame rate written in.
    pub fn headers(self) -> Result<Vec<u8>, Code> {
        let mut data = VencHeaderData::default();
        // SAFETY: the pointer is valid during the call.
        let code = unsafe {
            match self.codec {
                Codec::H264 => AW_MPI_VENC_GetH264SpsPpsInfo(self.id, &mut data),
                Codec::H265 => AW_MPI_VENC_GetH265SpsPpsInfo(self.id, &mut data),
            }
        };
        check("get stream headers", code)?;
        // SAFETY: the library filled in the buffer and its length.
        let raw = unsafe { bytes(data.pBuffer, data.nLength) };
        let patched = match self.codec {
            Codec::H264 => sps::patch_h264(raw, self.fps as u32),
            Codec::H265 => sps::patch_h265(raw, self.fps as u32),
        };
        Ok(patched.unwrap_or_else(|| raw.to_vec()))
    }
}

/// # Safety
/// Unless null, the pointer has to be good for this many bytes for `'a`.
pub unsafe fn bytes<'a>(data: *const u8, len: u32) -> &'a [u8] {
    if data.is_null() || len == 0 {
        return &[];
    }
    // SAFETY: promised by the caller.
    unsafe { slice::from_raw_parts(data, len as usize) }
}

pub struct Encoder {
    port: VI_DEV,
    input: VI_CHN,
    output: VENC_CHN,
    settings: Video,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Encoder {
    pub fn new() -> Self {
        Self {
            port: NONE,
            input: NONE,
            output: NONE,
            settings: Video::default(),
            stop: Default::default(),
            thread: None,
        }
    }

    /// Between a successful `start` and `stop`.
    pub fn running(&self) -> bool {
        self.thread.is_some()
    }

    pub fn port(&self) -> VI_DEV {
        self.port
    }

    pub fn channel(&self) -> Channel {
        Channel { id: self.output, codec: self.settings.codec, fps: self.settings.fps }
    }

    /// After an error call `stop`, which takes down what is there.
    pub fn prepare(&mut self, input: &Input, video: &Video) -> Result<(), Code> {
        self.port = PORT;
        self.settings = *video;
        // Fails when the recording and the live stream share the port. Fine.
        let _ = open_port(input);
        // SAFETY: plain numbers; no attributes.
        self.input = first_free("capture", K_VIU_MAX_CHN_NUM, |c| unsafe {
            AW_MPI_VI_CreateVirChn(PORT, c, std::ptr::null_mut())
        })?;
        let attributes = attributes(input, video);
        // SAFETY: the pointer is valid during the call.
        self.output = first_free("encoder", K_VENC_MAX_CHN_NUM, |c| unsafe { AW_MPI_VENC_CreateChn(c, &attributes) })?;
        let rate = VENC_FRAME_RATE_S { SrcFrmRate: input.fps, DstFrmRate: video.fps };
        let mut callback = MPPCallbackInfo { cookie: std::ptr::null_mut(), callback: Some(ignore_event) };
        let mut from = MPP_CHN_S { mModId: MOD_ID_VIU, mDevId: PORT, mChnId: self.input };
        let mut to = MPP_CHN_S { mModId: MOD_ID_VENC, mDevId: 0, mChnId: self.output };
        // SAFETY: all pointers are valid during the calls, and the library
        // copies the callback.
        unsafe {
            AW_MPI_VENC_SetFrameRate(self.output, &rate);
            AW_MPI_VENC_RegisterCallback(self.output, &mut callback);
            check("connect capture to encoder", AW_MPI_SYS_Bind(&mut from, &mut to))
        }
    }

    /// `on_frame` gets the data, what it is, and its time in microseconds. It
    /// runs on the encoder's own thread.
    pub fn start(&mut self, mut on_frame: impl FnMut(Channel, &[u8], Frame, u64) + Send + 'static) -> Result<(), Code> {
        // SAFETY: plain numbers.
        unsafe {
            check("start capture", AW_MPI_VI_EnableVirChn(self.port, self.input))?;
            check("start encoder", AW_MPI_VENC_StartRecvPic(self.output))?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        let channel = self.channel();
        let thread = std::thread::Builder::new().name("venc".into()).spawn(move || {
            let mut data = Vec::new();
            while !stop.load(Relaxed) {
                match next_frame(channel, &mut data) {
                    Some((frame, time)) if !data.is_empty() => on_frame(channel, &data, frame, time),
                    Some(_) => {}
                    None => break,
                }
            }
            debug!("encoder {} thread ends", channel.id);
        });
        self.thread = Some(thread.map_err(|e| {
            error!("encoder thread: {e}");
            NONE
        })?);
        Ok(())
    }

    /// `release_port`: nobody else uses the capture port.
    pub fn stop(&mut self, release_port: bool) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // SAFETY: plain numbers. The order is the vendor's.
        unsafe {
            if self.input >= 0 {
                AW_MPI_VI_DisableVirChn(self.port, self.input);
            }
            if self.output >= 0 {
                AW_MPI_VENC_StopRecvPic(self.output);
            }
            if self.input >= 0 {
                AW_MPI_VI_DestoryVirChn(self.port, self.input);
            }
            if self.output >= 0 {
                AW_MPI_VENC_ResetChn(self.output);
                AW_MPI_VENC_DestroyChn(self.output);
            }
            if release_port && self.port >= 0 {
                AW_MPI_VI_DisableVipp(self.port);
                AW_MPI_VI_DestoryVipp(self.port);
                AW_MPI_ISP_Stop(ISP);
            }
        }
        (self.port, self.input, self.output) = (NONE, NONE, NONE);
    }
}

fn next_frame(channel: Channel, data: &mut Vec<u8>) -> Option<(Frame, u64)> {
    let mut pack = VENC_PACK_S::default();
    let mut stream = VENC_STREAM_S { mpPack: &mut pack, mPackCount: 1, ..Default::default() };
    data.clear();
    // SAFETY: `stream` points to `pack`, and both outlive the calls. The data
    // is copied before the library gets its buffer back.
    unsafe {
        let code = AW_MPI_VENC_GetStream(channel.id, &mut stream, FRAME_TIMEOUT_MS);
        if code < 0 {
            error!("no frame from encoder {}: {code:x}", channel.id);
            return None;
        }
        data.extend_from_slice(bytes(pack.mpAddr0, pack.mLen0));
        data.extend_from_slice(bytes(pack.mpAddr1, pack.mLen1));
        if AW_MPI_VENC_ReleaseStream(channel.id, &mut stream) < 0 {
            warning!("encoder {}: buffer not taken back", channel.id);
        }
        let frame = match channel.codec {
            Codec::H264 => match pack.mDataType.enH264EType {
                H264E_NALU_ISLICE => Frame::Key,
                H264E_NALU_PSLICE => Frame::Delta,
                _ => Frame::Headers,
            },
            Codec::H265 => match pack.mDataType.enH265EType {
                H265E_NALU_ISLICE => Frame::Key,
                H265E_NALU_PSLICE => Frame::Delta,
                _ => Frame::Headers,
            },
        };
        Some((frame, pack.mPTS))
    }
}

fn open_port(input: &Input) -> Result<(), Code> {
    let mut attributes = VI_ATTR_S::default();
    attributes.type_ = V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE;
    attributes.memtype = V4L2_MEMORY_MMAP;
    attributes.format.pixelformat = K_V4L2_PIX_FMT_NV21M as _;
    attributes.format.field = V4L2_FIELD_NONE;
    attributes.format.width = input.width as u32;
    attributes.format.height = input.height as u32;
    attributes.nbufs = CAPTURE_BUFFERS;
    attributes.nplanes = 2;
    attributes.fps = input.fps as u32;
    // SAFETY: the pointer is valid during the call.
    unsafe {
        check("create capture port", AW_MPI_VI_CreateVipp(PORT))?;
        // The C recorder went on after these two failed, so do the same.
        let _ = check("set up capture port", AW_MPI_VI_SetVippAttr(PORT, &mut attributes));
        let _ = check("enable capture port", AW_MPI_VI_EnableVipp(PORT));
        AW_MPI_ISP_Run(ISP);
    }
    Ok(())
}

fn attributes(input: &Input, video: &Video) -> VENC_CHN_ATTR_S {
    let mut all = VENC_CHN_ATTR_S::default();
    let (width, height, fps) = (video.width as u32, video.height as u32, video.fps as u32);
    let bits_per_second = video.bits_per_second as u32;

    all.VeAttr.MaxKeyInterval = video.key_interval;
    all.VeAttr.SrcPicWidth = input.width as u32;
    all.VeAttr.SrcPicHeight = input.height as u32;
    all.VeAttr.PixelFormat = MM_PIXEL_FORMAT_YVU_SEMIPLANAR_420;
    all.VeAttr.Field = VIDEO_FIELD_FRAME;
    let codec = &mut all.VeAttr.__bindgen_anon_1;
    match video.codec {
        Codec::H264 => {
            all.VeAttr.Type = PT_H264;
            codec.AttrH264e = VENC_ATTR_H264_S {
                bByFrame: 1,
                Profile: video.profile,
                PicWidth: width,
                PicHeight: height,
                ..Default::default()
            };
        }
        Codec::H265 => {
            all.VeAttr.Type = PT_H265;
            codec.AttrH265e = VENC_ATTR_H265_S {
                mbByFrame: 1,
                mProfile: video.profile,
                mPicWidth: width,
                mPicHeight: height,
                ..Default::default()
            };
        }
    }

    // The H.265 members are other names for the same H.264 types.
    let h264 = video.codec == Codec::H264;
    let rate = &mut all.RcAttr.__bindgen_anon_1;
    match video.rate {
        Rate::Constant => {
            all.RcAttr.mRcMode = if h264 { VENC_RC_MODE_H264CBR } else { VENC_RC_MODE_H265CBR };
            rate.mAttrH264Cbr =
                VENC_ATTR_H264_CBR_S { mSrcFrmRate: fps, mBitRate: bits_per_second, ..Default::default() };
        }
        Rate::Variable { min_qp, max_qp } => {
            all.RcAttr.mRcMode = if h264 { VENC_RC_MODE_H264VBR } else { VENC_RC_MODE_H265VBR };
            rate.mAttrH264Vbr = VENC_ATTR_H264_VBR_S {
                mSrcFrmRate: fps,
                mMinQp: min_qp,
                mMaxQp: max_qp,
                mMaxBitRate: bits_per_second,
                ..Default::default()
            };
        }
        Rate::Fixed { i_qp, p_qp } => {
            all.RcAttr.mRcMode = if h264 { VENC_RC_MODE_H264FIXQP } else { VENC_RC_MODE_H265FIXQP };
            rate.mAttrH264FixQp =
                VENC_ATTR_H264_FIXQP_S { mSrcFrmRate: fps, mIQp: i_qp, mPQp: p_qp, ..Default::default() };
        }
    }
    all
}

unsafe extern "C" fn ignore_event(
    _cookie: *mut std::ffi::c_void,
    _channel: *mut MPP_CHN_S,
    _event: MPP_EVENT_TYPE,
    _data: *mut std::ffi::c_void,
) -> ERRORTYPE {
    0
}
