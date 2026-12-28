//! A video in place of what the receiver shows. It comes from an MPEG-1 file and
//! repeats. pl_mpeg, which is C, decodes it.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::log::{error, info};

extern "C" {
    fn plm_create_with_filename(path: *const c_char) -> *mut c_void;
    fn plm_set_audio_enabled(decoder: *mut c_void, on: c_int);
    fn plm_set_loop(decoder: *mut c_void, on: c_int);
    fn plm_get_width(decoder: *mut c_void) -> c_int;
    fn plm_get_height(decoder: *mut c_void) -> c_int;
    fn plm_get_framerate(decoder: *mut c_void) -> f64;
    fn plm_decode_video(decoder: *mut c_void) -> *mut c_void;
    fn plm_frame_to_rgb(frame: *mut c_void, rgb: *mut u8, stride: c_int);
    fn plm_destroy(decoder: *mut c_void);
}

struct Decoder(NonNull<c_void>);

// SAFETY: it does not matter which thread uses it, only that it is one at a time.
unsafe impl Send for Decoder {}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: from `plm_create_with_filename`, and not used after this.
        unsafe { plm_destroy(self.0.as_ptr()) };
    }
}

struct Video {
    width: c_int,
    height: c_int,
    /// The newest picture. Empty until there is one.
    picture: Mutex<Vec<u8>>,
    paused: AtomicBool,
}

static VIDEO: OnceLock<Video> = OnceLock::new();

/// Play this file for as long as the emulator runs, once it is not paused. The
/// pictures should have this size, as they are not scaled. False if it cannot.
pub fn start(path: &CStr, (width, height): (c_int, c_int)) -> bool {
    let name = path.to_string_lossy();
    // SAFETY: a C string.
    let Some(decoder) = NonNull::new(unsafe { plm_create_with_filename(path.as_ptr()) }).map(Decoder) else {
        error!("video_emu: cannot open '{name}'");
        return false;
    };
    // SAFETY: the decoder is valid.
    let (w, h, rate) = unsafe {
        let decoder = decoder.0.as_ptr();
        plm_set_audio_enabled(decoder, 0);
        plm_set_loop(decoder, 1);
        (plm_get_width(decoder), plm_get_height(decoder), plm_get_framerate(decoder))
    };
    if w <= 0 || h <= 0 {
        error!("video_emu: no video in '{name}'");
        return false;
    }
    if (w, h) != (width, height) {
        info!("video_emu: clip is {w}x{h} but compositor wants {width}x{height} (re-encode to match for video)");
    }
    let video = Video { width: w, height: h, picture: Mutex::default(), paused: AtomicBool::new(true) };
    if VIDEO.set(video).is_err() {
        return false;
    }
    let step = Duration::from_secs_f64(1.0 / if rate > 0.0 { rate } else { 30.0 });
    std::thread::spawn(move || play(decoder, VIDEO.wait(), step));
    info!("video_emu: playing '{name}' -> {w}x{h} RGB24 @ {rate:.2} fps");
    true
}

fn play(decoder: Decoder, video: &Video, step: Duration) {
    let mut next = vec![0; video.width as usize * video.height as usize * 3];
    loop {
        // As with a receiver that is off. The menu needs no video.
        if video.paused.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let start = Instant::now();
        // SAFETY: the decoder is valid, and the frame until the next one.
        let frame = unsafe { plm_decode_video(decoder.0.as_ptr()) };
        if frame.is_null() {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        // SAFETY: there is room for a whole picture.
        unsafe { plm_frame_to_rgb(frame, next.as_mut_ptr(), video.width * 3) };
        {
            let mut picture = video.picture.lock().unwrap();
            std::mem::swap(&mut *picture, &mut next);
        }
        next.resize(video.width as usize * video.height as usize * 3, 0);
        std::thread::sleep(step.saturating_sub(start.elapsed()));
    }
}

/// Copy the newest picture. False if there is none of this size.
pub fn copy_picture(copy: &mut Vec<u8>, size: (c_int, c_int)) -> bool {
    let Some(video) = VIDEO.get().filter(|video| (video.width, video.height) == size) else { return false };
    let picture = video.picture.lock().unwrap();
    copy.clone_from(&picture);
    !picture.is_empty()
}

pub fn pause(paused: bool) {
    if let Some(video) = VIDEO.get() {
        video.paused.store(paused, Relaxed);
    }
}
