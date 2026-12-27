//! Plays one clip.

use std::ffi::{c_char, CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::library::System;
use super::output::{Picture, Shared, Sound};
use super::source::Source;
use crate::ffi::{self, media_info_t, notify_cb_t, player_cmd_t};
use crate::log::{error, info};

/// Shown as the time once the clip is over.
const OVER: i32 = -2;

/// They are closed in this order.
struct Clip {
    sound: Option<Sound>,
    picture: Picture,
    _system: System,
    source: Source,
    _panel: Panel,
    shared: Arc<Shared>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    started: bool,
    completed: bool,
    /// In ms.
    time: i32,
}

/// The panel runs at the frame rate of the clip, if it can.
struct Panel {
    changed: bool,
}

impl Drop for Panel {
    fn drop(&mut self) {
        if self.changed {
            // SAFETY: the clip is closed.
            unsafe { ffi::Display_UI() };
        }
    }
}

impl Clip {
    fn open(path: &Path) -> Option<Self> {
        let shared = Arc::new(Shared::new());
        let system = System::new();
        let source = Source::open(path, &shared)?;
        // SAFETY: nothing is shown yet.
        let panel = Panel { changed: unsafe { ffi::Display_Playback(source.picture.rate.into()) } };
        let Ok(picture) = Picture::open(&source, &shared) else {
            drop(system); // Before the source.
            drop(source);
            return None;
        };
        let sound = source.sound.as_ref().map(|sound| Sound::open(sound, &source, &shared));
        Some(Self { sound, picture, _system: system, source, _panel: panel, shared, state: Default::default() })
    }

    fn start(&self, state: &mut State) {
        if self.picture.start().is_ok() {
            if let Some(sound) = &self.sound {
                sound.start();
            }
            self.source.start(&self.shared);
        }
        state.started = true;
        state.completed = false;
    }

    fn pause(&self) {
        if self.source.pause(&self.shared).is_ok() {
            if let Some(sound) = &self.sound {
                sound.pause();
            }
            self.picture.pause();
        }
    }

    fn stop(&self) {
        if self.source.stop().is_ok() {
            if let Some(sound) = &self.sound {
                sound.stop();
            }
            self.picture.stop();
        }
    }

    fn seek(&self, ms: i32) {
        if self.source.seek(ms).is_ok() {
            if let Some(sound) = &self.sound {
                sound.seek();
            }
            self.picture.seek();
        }
    }

    /// Where the clip is now. At its end, this stops it.
    fn update(&self, state: &mut State) -> i32 {
        if state.started && !state.completed {
            if self.shared.source_ended.load(Relaxed) {
                self.shared.pass_end_on();
            }
            if self.shared.has_ended() {
                self.stop();
                state.completed = true;
            }
        }
        if self.shared.has_ended() {
            state.time = OVER;
        } else if let Ok(time) = self.source.time() {
            state.time = time;
        }
        state.time
    }
}

/// What the page has. `media_t` in C.
struct Media {
    clip: Arc<Clip>,
    leaves: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// NULL if it cannot be played. `notify` is called ten times a second, from a
/// thread, until `media_exit`.
///
/// # Safety
/// `path` must be a C string.
#[no_mangle]
unsafe extern "C" fn media_instantiate(path: *mut c_char, notify: notify_cb_t) -> *mut Media {
    // SAFETY: promised by the caller.
    let path = Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(path) }.to_bytes()));
    let Some(clip) = Clip::open(path) else {
        error!("cannot play {}", path.display());
        return std::ptr::null_mut();
    };
    info!("ready to play");
    let clip = Arc::new(clip);
    let leaves = Arc::new(AtomicBool::new(false));
    let thread = std::thread::spawn({
        let (clip, leaves) = (clip.clone(), leaves.clone());
        move || {
            while !leaves.load(Relaxed) {
                let time = clip.update(&mut clip.state.lock().unwrap());
                let mut info = media_info_t { playing_time: time as u32, duration: clip.source.duration };
                if let Some(notify) = notify.filter(|_| !leaves.load(Relaxed)) {
                    // SAFETY: the page is there until `media_exit`, and copies this.
                    unsafe { notify(&mut info) };
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
    Box::into_raw(Box::new(Media { clip, leaves, thread }))
}

/// # Safety
/// `media` comes from `media_instantiate`, and `command` is valid.
#[no_mangle]
unsafe extern "C" fn media_control(media: *mut Media, command: *const player_cmd_t) {
    // SAFETY: promised by the caller.
    let (clip, command) = unsafe { (&(*media).clip, *command) };
    let mut state = clip.state.lock().unwrap();
    match command.opt {
        ffi::PLAYER_START => clip.start(&mut state),
        ffi::PLAYER_STOP => clip.stop(),
        ffi::PLAYER_PAUSE => clip.pause(),
        ffi::PLAYER_SEEK => clip.seek(command.params as i32),
        _ => {}
    }
}

/// # Safety
/// `media` comes from `media_instantiate`, and is not used after this. Not while
/// holding what `notify` waits for.
#[no_mangle]
unsafe extern "C" fn media_exit(media: *mut Media) {
    // SAFETY: promised by the caller.
    let Media { clip, leaves, thread } = *unsafe { Box::from_raw(media) };
    leaves.store(true, Relaxed);
    let _ = thread.join();
    clip.stop();
}
