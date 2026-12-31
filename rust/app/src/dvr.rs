//! Recording, seen from the app. The recorder is a program of its own.
//!
//! What is wanted goes into `STATE`; `worker` makes the recorder do it and says
//! what it did. A source must not change before the recorder has stopped, so
//! such a change waits until it says so: `dvr_defer_transition`.

mod audio;
mod config;
mod worker;

use std::ffi::{c_char, OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard};

use hdhero_common::time::monotonic_ms;
use hdhero_common::trace;

use crate::ffi::{self, g_setting, video_resolution_t};
use crate::log::{error, info, warning};
use config::Snapshot;

#[no_mangle]
static dvr_is_recording: AtomicBool = AtomicBool::new(false);
#[no_mangle]
static record_pending: AtomicBool = AtomicBool::new(false);

/// Seconds before each try to start a recording again that ended by itself.
const RETRY_DELAYS: [u32; 3] = [1, 3, 10];
/// Recording this long earns a fresh set of tries.
const RETRY_STABLE: u32 = 60;
/// How long to wait for the card or the recorder.
const RETRY_WAIT: u32 = 30;
/// After giving up, a signal does not start a recording for this long.
const RETRY_REST: u32 = 60;
const NOTICE: u32 = 10;
/// A label from the race timer is for the race that starts soon, not for
/// whatever is recorded afterwards.
const LABEL_KEPT: u32 = 5 * 60;
const LABEL_LENGTH: usize = ffi::REC_labelMAXLEN as usize - 1;

type Resume = unsafe extern "C" fn(usize);

/// What the pilot is told.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Restarting = 1,
    Restarted,
    NoCard,
    Full,
    GaveUp,
    NoRecorder,
}

struct Retry {
    /// Waiting to start again.
    pending: bool,
    /// The start that is under way is a retry.
    retrying: bool,
    tries: usize,
    due: u32,
    lost_at: u32,
    good_since: Option<u32>,
    rest_until: u32,
}

const NO_RETRY: Retry =
    Retry { pending: false, retrying: false, tries: 0, due: 0, lost_at: 0, good_since: None, rest_until: 0 };

struct State {
    initialized: bool,
    /// No recorder has answered since the goggles were switched on, so nobody can
    /// have told it to record.
    fresh: bool,
    /// It should be recording.
    desired: bool,
    live_stop: bool,
    pause: bool,
    paused: bool,
    resuming: bool,
    star: bool,
    /// The recorder says that it does not record.
    idle: bool,
    /// How many stops were asked for, and how many of those are done.
    stop: u32,
    stopped: u32,
    video: video_resolution_t,
    video_changes: u32,
    /// What to record, once something was asked for.
    snapshot: Option<Snapshot>,
    /// What to do once the recorder has stopped.
    resume: Option<(Resume, usize)>,
    /// The worker is in the middle of something.
    busy: bool,
    /// The recorder is late, or does not want to stop.
    trouble: bool,
    /// Recording counts as stopped: changes of source go ahead without the
    /// recorder, and nothing can be started, until it answers again.
    unavailable: bool,
    refusal_logged: bool,
    retry: Retry,
    /// With the second when it ends, if it does.
    notice: Option<(Notice, Option<u32>)>,
    label: String,
    label_time: u32,
    clip: OsString,
    clip_began: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    initialized: false,
    fresh: false,
    desired: false,
    live_stop: false,
    pause: false,
    paused: false,
    resuming: false,
    star: false,
    idle: false,
    stop: 0,
    stopped: 0,
    video: ffi::VR_720P60,
    video_changes: 1,
    snapshot: None,
    resume: None,
    busy: true,
    trouble: false,
    unavailable: false,
    refusal_logged: false,
    retry: NO_RETRY,
    notice: None,
    label: String::new(),
    label_time: 0,
    clip: OsString::new(),
    clip_began: 0,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap()
}

fn seconds() -> u32 {
    (monotonic_ms() / 1000) as u32
}

/// The card is in, and mounted.
fn card() -> (bool, bool) {
    // SAFETY: plain flags.
    unsafe { (ffi::g_sdcard_enable, ffi::g_sdcard_enable && ffi::g_sdcard_ready) }
}

impl State {
    fn notify(&mut self, notice: Notice, seconds_shown: Option<u32>) {
        self.notice = Some((notice, seconds_shown.map(|shown| seconds() + shown)));
    }

    fn shows(&self, notice: Notice) -> bool {
        self.notice.is_some_and(|(shown, _)| shown == notice)
    }

    /// The recorder has done all that was asked, and touches no video.
    fn at_rest(&self) -> bool {
        self.paused && self.idle && self.stop == self.stopped && !self.trouble && !self.busy
    }

    fn give_up(&mut self, notice: Notice) {
        // A card that comes back is a fresh start, so a signal may record at once.
        let rest_until = if notice == Notice::NoCard { 0 } else { seconds() + RETRY_REST };
        self.retry = Retry { rest_until, ..NO_RETRY };
        self.stop += 1; // The recorder may still be trying by itself.
        self.notify(notice, Some(3 * NOTICE));
        error!("DVR not recording, giving up ({})", notice as i32);
    }

    /// It should be recording and is not. Plan another start, unless a stop was
    /// asked for.
    fn lost(&mut self) {
        if !std::mem::take(&mut self.desired) || self.resume.is_some() || self.stop != self.stopped {
            return;
        }
        let now = seconds();
        let retry = &mut self.retry;
        if retry.good_since.take().is_some_and(|since| now - since >= RETRY_STABLE) {
            retry.tries = 0;
        }
        retry.retrying = false;
        let (card, _) = card();
        if card && !dvr_space_allows_start() {
            self.give_up(Notice::Full);
        } else if let Some(delay) = RETRY_DELAYS.get(retry.tries) {
            retry.pending = true;
            retry.lost_at = now;
            retry.due = now + delay;
            retry.tries += 1;
            warning!("DVR stopped without being asked, try {} in {delay} s", retry.tries);
            self.notify(if card { Notice::Restarting } else { Notice::NoCard }, None);
        } else {
            self.give_up(Notice::GaveUp);
        }
    }

    fn retry_when_due(&mut self) {
        let now = seconds();
        let (_, card) = card();
        if !self.retry.pending && card && self.shows(Notice::NoCard) {
            self.notice = None;
        }
        if !self.retry.pending || now < self.retry.due {
            return;
        }
        if card && !dvr_space_allows_start() {
            self.give_up(Notice::Full);
        } else if card && !self.unavailable {
            if self.pause || self.paused || self.stop != self.stopped {
                return;
            }
            self.retry.pending = false;
            self.retry.retrying = true;
            self.desired = true;
            self.idle = false;
        } else if now - self.retry.lost_at >= RETRY_WAIT {
            self.give_up(if card { Notice::GaveUp } else { Notice::NoCard });
        }
    }

    fn began(&mut self) {
        self.retry.good_since = Some(seconds());
        if self.retry.retrying {
            self.notify(Notice::Restarted, Some(NOTICE));
        }
        self.retry.pending = false;
        self.retry.retrying = false;
    }

    fn show_recording(&self, recording: bool) {
        dvr_is_recording.store(recording, SeqCst);
        record_pending.store(self.desired && !recording, SeqCst);
    }

    fn set_unavailable(&mut self, unavailable: bool, why: &str) {
        let changed = std::mem::replace(&mut self.unavailable, unavailable) != unavailable;
        if unavailable {
            self.lost();
            // A change that waits still needs its pause: if a recorder answers
            // before `dvr_poll` goes ahead, that pause lets the change finish.
            self.pause &= self.resume.is_some();
            record_pending.store(false, SeqCst);
            self.trouble = false;
        } else {
            self.refusal_logged = false;
            if self.shows(Notice::NoRecorder) {
                self.notice = None;
            }
        }
        if !changed {
            return;
        }
        if unavailable {
            error!("DVR recorder unavailable ({why}): DVR treated as stopped");
        } else {
            info!("DVR recorder available ({why})");
        }
        trace::write("app", format_args!("recorder {} ({why})", if unavailable { "unavailable" } else { "available" }));
    }

    /// The clip, and for how many milliseconds it has been going on.
    fn clip(&self) -> Option<(&OsStr, u32)> {
        (!self.clip.is_empty()).then(|| (self.clip.as_os_str(), (monotonic_ms() - self.clip_began) as u32))
    }
}

/// The recorder names its clip in a file, and a new one when it goes on to the
/// next. The worker looks once a second, so times can be that much off.
fn see_clip(recording: bool) {
    let mut name = if recording { std::fs::read("/tmp/now_recording").unwrap_or_default() } else { Vec::new() };
    name.truncate(name.iter().position(|c| b"\r\n\0".contains(c)).unwrap_or(name.len()));
    let mut state = state();
    // It may be writing that file just now. Keep what we have then.
    if (!recording || !name.is_empty()) && state.clip.as_bytes() != name {
        state.clip = OsString::from_vec(name);
        state.clip_began = monotonic_ms();
    }
}

#[no_mangle]
extern "C" fn dvr_init() {
    let mut state = state();
    // The emulator has no recorder.
    if !std::mem::replace(&mut state.initialized, true) && !cfg!(feature = "emulator") {
        state.fresh = config::is_first();
        let worker = std::thread::Builder::new().name("dvr".into()).spawn(worker::run);
        state.unavailable |= worker.is_err();
    }
}

#[no_mangle]
extern "C" fn dvr_trace_init() {
    trace::start();
}

#[no_mangle]
extern "C" fn dvr_trace_set_enabled(enabled: bool) {
    trace::set_enabled(enabled);
}

/// The video that comes in from now on.
#[no_mangle]
extern "C" fn dvr_update_vi_conf(video: video_resolution_t) {
    let mut state = state();
    if state.video != video {
        state.video = video;
        state.video_changes += 1;
    }
}

/// Mark this moment in the clip.
#[no_mangle]
extern "C" fn dvr_star() {
    state().star = true;
}

/// Stop recording and the live stream. The stream starts anew with the next video.
#[no_mangle]
extern "C" fn dvr_stop_live() {
    dvr_cmd(ffi::DVR_STOP);
    state().live_stop = true;
}

/// Whether to wait before a change of source. `resume` is then called once the
/// recorder has stopped, or has not answered for some seconds: in the main thread,
/// with LVGL's mutex. Without it, the caller asks again.
#[no_mangle]
extern "C" fn dvr_defer_transition(resume: Option<Resume>, argument: usize) -> bool {
    if cfg!(feature = "emulator") {
        return false;
    }
    let mut state = state();
    if state.resuming || state.unavailable || state.at_rest() && !state.desired {
        return false;
    }
    state.notice = None;
    state.retry = NO_RETRY;
    if state.fresh {
        // The pilot is waiting for the first picture, and nothing records yet.
        state.desired = false;
        state.show_recording(false);
        return false;
    }
    if state.resume.is_none() {
        state.resume = resume.map(|resume| (resume, argument));
    }
    state.desired = false;
    state.live_stop = false; // That was for the old source.
    state.pause = true;
    if state.stop == state.stopped {
        state.stop += 1;
    }
    true
}

#[no_mangle]
extern "C" fn dvr_poll() {
    let mut state = state();
    if !state.unavailable && !state.at_rest() {
        return;
    }
    let Some((resume, argument)) = state.resume.take() else { return };
    state.resuming = true;
    if state.unavailable {
        state.pause = false; // It goes ahead without the recorder.
    }
    drop(state);
    // SAFETY: this is the main thread, with LVGL's mutex, as was promised.
    let asleep = unsafe {
        resume(argument);
        ffi::g_app_state == ffi::APP_STATE_SLEEP
    };
    if !asleep {
        dvr_stop_live();
    }
    self::state().resuming = false;
}

#[no_mangle]
extern "C" fn dvr_transition_status() -> *const c_char {
    let state = state();
    let text = if state.trouble {
        c"DVR: recorder delayed/error - keep card inserted"
    } else {
        match state.notice {
            Some((notice, until)) if until.is_none_or(|until| seconds() < until) => match notice {
                Notice::Restarting => c"Recording stopped. Starting again...",
                Notice::Restarted => c"Recording again. There is a gap in the footage.",
                Notice::NoCard => c"NOT RECORDING: no SD card",
                Notice::Full => c"NOT RECORDING: SD card is full",
                Notice::NoRecorder => c"NOT RECORDING: the recorder does not answer. Restart the goggles.",
                Notice::GaveUp => c"NOT RECORDING: check the SD card",
            },
            _ => return std::ptr::null(),
        }
    };
    text.as_ptr()
}

/// The recorder makes room itself if the pilot wants that.
#[no_mangle]
extern "C" fn dvr_space_allows_start() -> bool {
    // SAFETY: a plain flag, and sound at any time.
    unsafe { g_setting.record.rolling || !ffi::sdcard_is_full() }
}

#[no_mangle]
extern "C" fn dvr_input_blocked() -> bool {
    let state = state();
    state.resume.is_some() && !state.resuming
}

#[no_mangle]
extern "C" fn dvr_toggle() {
    dvr_cmd(ffi::DVR_TOGGLE);
}

#[no_mangle]
extern "C" fn dvr_cmd(command: ffi::osd_dvr_cmd_t) {
    // Reading the clock takes a while.
    let snapshot = (command != ffi::DVR_STOP).then(Snapshot::take);
    let mut state = state();
    let start = snapshot.filter(|_| command == ffi::DVR_START || !state.desired);
    state.retry = NO_RETRY;
    if let Some(mut snapshot) = start {
        if state.unavailable {
            // Never without a notice in between: that would beep for each time a
            // signal asks.
            state.notify(Notice::NoRecorder, Some(3 * NOTICE));
            if !std::mem::replace(&mut state.refusal_logged, true) {
                warning!("DVR start refused: recorder unavailable");
            }
        } else {
            state.notice = None;
            if state.resume.is_none() && !state.resuming && !state.pause && !state.paused {
                let by_label = snapshot.record.naming == ffi::SETTING_NAMING_ELRS;
                if by_label && seconds() - state.label_time <= LABEL_KEPT {
                    snapshot.label.clone_from(&state.label);
                }
                state.snapshot = Some(snapshot);
                state.desired = true;
                state.idle = false;
            }
        }
    } else {
        state.notice = None;
        state.desired = false;
        state.stop += 1;
    }
    record_pending.store(state.desired && !dvr_is_recording.load(SeqCst), SeqCst);
}

/// There is a signal; nobody asked. Called many times a second, so retries that
/// wait or rest go first. Without a card there is nothing to do either.
#[no_mangle]
extern "C" fn dvr_auto_start() {
    let state = state();
    let wait =
        state.desired || state.retry.pending || seconds() < state.retry.rest_until || state.shows(Notice::NoCard);
    drop(state);
    if !wait {
        dvr_cmd(ffi::DVR_START);
    }
}

/// # Safety
/// `path` must have room for `size` bytes, and `elapsed_ms` must be valid.
#[no_mangle]
unsafe extern "C" fn dvr_current_clip(path: *mut c_char, size: usize, elapsed_ms: *mut u32) -> bool {
    let state = state();
    let Some((clip, ms)) = state.clip() else { return false };
    let clip = clip.as_bytes();
    if clip.len() >= size {
        return false;
    }
    // SAFETY: promised by the caller, and it fits.
    unsafe {
        path.copy_from_nonoverlapping(clip.as_ptr().cast(), clip.len());
        *path.add(clip.len()) = 0;
        *elapsed_ms = ms;
    }
    true
}

/// A race timer names the next recording, over the backpack. Only what is safe
/// in a file name is kept.
///
/// # Safety
/// `label` must have `length` bytes.
#[no_mangle]
unsafe extern "C" fn dvr_set_race_label(label: *const u8, length: u16) {
    let label = if length == 0 {
        &[]
    } else {
        // SAFETY: promised by the caller.
        unsafe { std::slice::from_raw_parts(label, length.into()) }
    };
    let mut clean = String::new();
    for &c in label {
        if c.is_ascii_alphanumeric() || b"-_".contains(&c) {
            clean.push(c.into());
        } else if c == b' ' && !clean.is_empty() && !clean.ends_with('-') {
            clean.push('-');
        }
        if clean.len() == LABEL_LENGTH {
            break;
        }
    }
    // SAFETY: a plain number.
    if unsafe { g_setting.record.naming } != ffi::SETTING_NAMING_ELRS {
        return dvr_clear_race_label();
    }
    info!("dvr race label set to \"{clean}\"");
    let mut state = state();
    state.label = clean;
    state.label_time = seconds();
}

#[no_mangle]
extern "C" fn dvr_clear_race_label() {
    state().label.clear();
}
