//! The small picture that goes with each clip.

use std::ffi::c_void;
use std::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Release},
};
use std::thread::JoinHandle;
use std::time::Duration;

use aw_sys::*;
use hdhero_common::{debug, error, trace};

use crate::mpp::{check, first_free, Code, NONE};
use crate::probe::probe;
use crate::venc::bytes;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const QUALITY: u32 = 60;
const THUMB_WIDTH: u32 = 320;
const THUMB_HEIGHT: u32 = 180;
const THUMB_QUALITY: i32 = 60;
const TIMEOUT_MS: i32 = 500;

/// Take the next frame from the port and write its thumbnail to the file. The
/// thread ends within two seconds; join it before the port goes away.
pub fn take(port: VI_DEV, path: String) -> Option<JoinHandle<()>> {
    let run = move || match thumbnail(port) {
        Ok(picture) if picture.is_empty() => debug!("no thumbnail for {path}"),
        Ok(picture) => match std::fs::write(&path, picture) {
            Ok(()) => debug!("wrote {path}"),
            Err(e) => error!("{path}: {e}"),
        },
        Err(code) => error!("no thumbnail for {path}: {code:x}"),
    };
    std::thread::Builder::new().name("jpeg".into()).spawn(run).map_err(|e| error!("snapshot thread: {e}")).ok()
}

/// Encoder channel and the flag it sets when it is done with the raw frame.
struct Jpeg {
    channel: VENC_CHN,
    returned: AtomicBool,
}

fn thumbnail(port: VI_DEV) -> Result<Vec<u8>, Code> {
    // SAFETY: plain numbers; no attributes.
    let input = first_free("snapshot capture", K_VIU_MAX_CHN_NUM, |c| unsafe {
        AW_MPI_VI_CreateVirChn(port, c, std::ptr::null_mut())
    })?;
    let mut frame = VIDEO_FRAME_INFO_S::default();
    let mut jpeg = Jpeg { channel: NONE, returned: AtomicBool::new(false) };
    let got = grab(port, input, &mut frame);
    // SAFETY: the frame is given back once, after its last use, and before the
    // encoder goes: that must not give back a frame that is not its own, which
    // is also why there is no reset. `jpeg` outlives the channel.
    unsafe {
        let result = got.and_then(|()| encode(&mut jpeg, &mut frame));
        if got.is_ok() {
            AW_MPI_VI_ReleaseFrame(port, input, &mut frame);
        }
        AW_MPI_VI_DisableVirChn(port, input);
        AW_MPI_VI_DestoryVirChn(port, input);
        if jpeg.channel != NONE {
            AW_MPI_VENC_StopRecvPic(jpeg.channel);
            AW_MPI_VENC_DestroyChn(jpeg.channel);
        }
        result
    }
}

fn grab(port: VI_DEV, input: VI_CHN, frame: &mut VIDEO_FRAME_INFO_S) -> Result<(), Code> {
    // SAFETY: the pointers are valid during the calls.
    unsafe {
        check("set up snapshot", AW_MPI_VI_SetVirChnAttr(port, input, std::ptr::null_mut()))?;
        check("start snapshot", AW_MPI_VI_EnableVirChn(port, input))?;
        check("get a raw frame", AW_MPI_VI_GetFrame(port, input, frame, TIMEOUT_MS))?;
        trace_picture(&frame.VFrame);
    }
    Ok(())
}

/// This frame has come straight from the capture port and has not been near an
/// encoder, so it shows which side of the encoder a broken picture comes from.
///
/// # Safety
/// The frame has to come from the capture port and not be given back yet.
unsafe fn trace_picture(frame: &VIDEO_FRAME_S) {
    if !trace::enabled() {
        return;
    }
    let (width, height) = (frame.mWidth as usize, frame.mHeight as usize);
    // SAFETY: this is not what the names and headers say, but what libmpp_vi.so
    // does: `mStride` is how many bytes each plane has, luma and then chroma.
    // The capture driver leaves no gap between rows of 1280 pixels.
    let (luma, chroma) = unsafe {
        (bytes(frame.mpVirAddr[0].cast(), frame.mStride[0]), bytes(frame.mpVirAddr[1].cast(), frame.mStride[1]))
    };
    let picture = match probe(luma, chroma, width, width, height) {
        Some(found) => {
            let [left, top, right, bottom] = found.picture.map_or([-1; 4], |p| p.map(|n| n as i32));
            format!("picture={left},{top}-{right},{bottom} green={}% black={}%", found.green, found.black)
        }
        None => "planes too small to look at".into(),
    };
    trace::write(
        "rec",
        format_args!(
            "raw frame {width}x{height} bytes={},{} format={} {picture}",
            luma.len(),
            chroma.len(),
            frame.mPixelFormat
        ),
    );
}

/// # Safety
/// The frame has to come from the capture port and not be given back yet.
/// `jpeg` must stay where it is until its channel is destroyed.
unsafe fn encode(jpeg: &mut Jpeg, frame: &mut VIDEO_FRAME_INFO_S) -> Result<Vec<u8>, Code> {
    let mut attributes = VENC_CHN_ATTR_S::default();
    attributes.VeAttr.Type = PT_JPEG;
    attributes.VeAttr.__bindgen_anon_1.AttrJpeg = VENC_ATTR_JPEG_S {
        BufSize: (WIDTH * HEIGHT * 3 / 2 / 2 + WIDTH * HEIGHT / 3).next_multiple_of(1024),
        bByFrame: 1,
        PicWidth: WIDTH,
        PicHeight: HEIGHT,
        ..Default::default()
    };
    attributes.VeAttr.MaxKeyInterval = 1;
    attributes.VeAttr.SrcPicWidth = frame.VFrame.mWidth;
    attributes.VeAttr.SrcPicHeight = frame.VFrame.mHeight;
    attributes.VeAttr.Field = VIDEO_FIELD_FRAME;
    attributes.VeAttr.PixelFormat = frame.VFrame.mPixelFormat;

    let quality = VENC_PARAM_JPEG_S { Qfactor: QUALITY, ..Default::default() };
    let thumb = VENC_EXIFINFO_S {
        ThumbWidth: THUMB_WIDTH,
        ThumbHeight: THUMB_HEIGHT,
        thumb_quality: THUMB_QUALITY,
        ..Default::default()
    };
    let mut pack = VENC_PACK_S::default();
    let mut stream = VENC_STREAM_S { mpPack: &mut pack, mPackCount: 1, ..Default::default() };
    let mut found = VENC_JPEG_THUMB_BUFFER_S::default();
    // SAFETY: all pointers are valid during the calls, the flag for longer, and
    // the thumbnail is copied before the library gets its buffer back.
    unsafe {
        let channel = first_free("snapshot encoder", K_VENC_MAX_CHN_NUM, |c| AW_MPI_VENC_CreateChn(c, &attributes))?;
        jpeg.channel = channel;
        let cookie = (&raw const jpeg.returned).cast_mut().cast();
        AW_MPI_VENC_RegisterCallback(channel, &mut MPPCallbackInfo { cookie, callback: Some(on_event) });
        AW_MPI_VENC_SetJpegParam(channel, &quality);
        AW_MPI_VENC_ForbidDiscardingFrame(channel, 1);
        check("start snapshot encoder", AW_MPI_VENC_StartRecvPic(channel))?;
        AW_MPI_VENC_SetJpegExifInfo(channel, &thumb);
        AW_MPI_VENC_SendFrame(channel, frame, 0);
        let mut waited = 0;
        while !jpeg.returned.load(Acquire) {
            if waited == TIMEOUT_MS {
                error!("snapshot encoder too slow");
                return Err(NONE);
            }
            std::thread::sleep(Duration::from_millis(1));
            waited += 1;
        }
        check("get the snapshot", AW_MPI_VENC_GetStream(channel, &mut stream, TIMEOUT_MS))?;
        AW_MPI_VENC_GetJpegThumbBuffer(channel, &mut found);
        let picture = bytes(found.ThumbAddrVir.cast(), found.ThumbLen as u32).to_vec();
        AW_MPI_VENC_ReleaseStream(channel, &mut stream);
        Ok(picture)
    }
}

/// The encoder reports here, on a thread of its own, that it is done with the
/// raw frame.
unsafe extern "C" fn on_event(
    cookie: *mut c_void,
    _channel: *mut MPP_CHN_S,
    event: MPP_EVENT_TYPE,
    _data: *mut c_void,
) -> ERRORTYPE {
    match event {
        MPP_EVENT_RELEASE_VIDEO_BUFFER => {
            // SAFETY: the cookie is the flag in `Jpeg`, which outlives the channel.
            unsafe { &*cookie.cast::<AtomicBool>() }.store(true, Release);
            0
        }
        MPP_EVENT_VENC_BUFFER_FULL => 0,
        _ => K_ERR_VENC_ILLEGAL_PARAM as ERRORTYPE,
    }
}
