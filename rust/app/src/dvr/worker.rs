//! The thread that talks with the recorder.

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::Ordering::SeqCst;

use hdhero_common::control::{Answer, Client, Command, Order};
use hdhero_common::trace;

use super::config::{Config, Snapshot};
use super::{dvr_is_recording, dvr_space_allows_start, seconds, state};
use crate::driver::i2c::{self, Chip};
use crate::driver::sleep_us;
use crate::ffi::{self, g_hw_stat, video_resolution_t};
use crate::log::{error, info, warning};

/// How long a change of source waits for a recorder that is missing, just being
/// replaced, or does not want to stop. Then it goes ahead without it.
const GRACE: u32 = 5;
/// An answer this late is shown to the pilot,
const LATE: u32 = 15;
/// and after this long the recorder counts as gone.
const ABANDON: u32 = 30;
const HELLO_WAIT: u32 = 2;

/// The recorder or its queue is gone. With the error that told so.
struct Gone(i32);

impl From<std::io::Error> for Gone {
    fn from(error: std::io::Error) -> Self {
        Self(error.raw_os_error().unwrap_or(libc::EIO))
    }
}

struct Worker {
    client: Option<Client>,
    /// Who answered the first hello. 0: nobody yet.
    recorder: u32,
    /// Whether the recorder knows that logging is on.
    trace: bool,
    config: Option<Config>,
    recording: bool,
    /// Which change of the video the recorder knows.
    video: u32,
    last_hello: u32,
}

/// What to do now.
struct Plan {
    stop: bool,
    pause: bool,
    /// What to record.
    start: Option<Snapshot>,
    live_stop: bool,
    star: bool,
    epoch: u32,
    video: video_resolution_t,
    video_changes: u32,
}

pub fn run() {
    let mut worker =
        Worker { client: None, recorder: 0, trace: false, config: None, recording: false, video: 0, last_hello: 0 };
    let answer = worker.connect();
    worker.config = Config::prepare();
    if worker.config.is_none() {
        return state().set_unavailable(true, "no runtime config");
    }
    worker.adopt(answer, 0);
    worker.work();
}

impl Worker {
    fn work(&mut self) {
        let mut refusing_since = None;
        let mut logged_error = 0;
        let mut clip_seen = (false, 0);
        self.last_hello = seconds();
        loop {
            if clip_seen != (self.recording, seconds()) {
                clip_seen = (self.recording, seconds());
                super::see_clip(self.recording);
            }
            let plan = self.plan();
            let halting = plan.stop || plan.pause;
            let result = if halting {
                self.halt(&plan)
            } else if plan.start.is_some() || plan.video_changes != self.video || plan.live_stop {
                self.configure(&plan)
            } else if plan.star {
                write_star();
                Ok(0)
            } else if trace::enabled() != self.trace || seconds() - self.last_hello >= 1 {
                // Also while idle, to notice a new recorder before the next change
                // of source, and to tell it about logging.
                self.hello(plan.epoch)
            } else {
                Ok(0)
            };
            let error = *result.as_ref().unwrap_or_else(|gone| {
                warning!("DVR recorder {} lost (error {}), reconnecting", self.recorder, gone.0);
                trace::write("app", format_args!("recorder {} lost error={}", self.recorder, gone.0));
                &0
            });
            self.recording &= result.is_ok();
            // Only a recorder that keeps refusing to stop holds up a change of
            // source, and only for a while. Other errors are logged and forgotten.
            let refused = halting && error != 0;
            refusing_since = if refused { refusing_since.or(Some(seconds())) } else { None };
            self.report(error, refusing_since);
            if error != 0 && error != logged_error {
                error!("DVR control error {error}");
            }
            if error != 0 || self.recording {
                logged_error = error; // A signal asks again and again; log it once.
            }
            sleep_us(if error != 0 { 500_000 } else { 10_000 });
            if result.is_err() {
                self.reconnect();
                (refusing_since, logged_error) = (None, 0);
            }
        }
    }

    /// Tell the rest of the app what came out of it.
    fn report(&self, error: i32, refusing_since: Option<u32>) {
        let mut state = state();
        if error != 0 {
            state.lost();
        }
        if self.recording {
            if state.desired && !dvr_is_recording.load(SeqCst) {
                state.began();
            }
            state.idle = false;
        }
        state.show_recording(self.recording);
        if refusing_since.is_some_and(|since| seconds() - since >= GRACE) {
            state.set_unavailable(true, "recorder does not stop");
        }
        state.trouble = refusing_since.is_some() && !state.unavailable;
        state.busy = false;
    }

    fn plan(&self) -> Plan {
        let mut state = state();
        state.retry_when_due();
        Plan {
            stop: state.stop != state.stopped || self.recording && !state.desired,
            pause: state.pause,
            start: (state.desired
                && !self.recording
                && state.resume.is_none()
                && !state.pause
                && !state.paused
                && super::card().1
                && dvr_space_allows_start())
            .then(|| state.snapshot.clone())
            .flatten(),
            live_stop: state.live_stop && state.resume.is_none(),
            star: std::mem::take(&mut state.star),
            epoch: state.stop,
            video: state.video,
            video_changes: state.video_changes,
        }
    }

    /// Ask the recorder, and wait for its answer. `None`: a start that nobody
    /// wants any more.
    fn ask(&mut self, command: Command, epoch: u32, limit: u32) -> Result<Option<Answer>, Gone> {
        let Some(client) = &self.client else { return Err(Gone(libc::EIO)) };
        let trace = trace::enabled();
        let path = self.config.as_ref().map(|config| config.path.to_string_lossy()).unwrap_or_default();
        let order = Order::new(command, &path, trace);
        state().busy = true;
        let began = seconds();
        loop {
            if command == Command::Start {
                let state = state();
                if state.stop != epoch || !state.desired || state.resume.is_some() {
                    return Ok(None);
                }
            }
            match client.send(&order) {
                Ok(()) => break,
                Err(e) if matches!(e.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) => {}
                Err(e) => return Err(e.into()),
            }
            if seconds() - began >= 5 {
                return Err(Gone(libc::EAGAIN));
            }
            sleep_us(10_000);
        }
        loop {
            if let Some(answer) = client.answer(&order)? {
                if self.recorder != 0 && self.recorder != answer.recorder {
                    return Err(Gone(libc::ESRCH));
                }
                self.recorder = answer.recorder;
                self.trace = trace;
                return Ok(Some(answer));
            }
            // SAFETY: signal 0 only asks whether the process exists.
            if self.recorder != 0
                && unsafe { libc::kill(self.recorder as i32, 0) } != 0
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
            {
                return Err(Gone(libc::ESRCH));
            }
            // A late answer is still waited for. A change of source only goes ahead
            // without it once the recorder counts as gone.
            let waited = seconds() - began;
            if waited >= LATE {
                state().trouble = true;
            }
            if waited >= limit {
                return Err(Gone(libc::ETIMEDOUT));
            }
            sleep_us(10_000);
        }
    }

    /// Stop recording, or let go of the video as well.
    fn halt(&mut self, plan: &Plan) -> Result<i32, Gone> {
        let (command, what) = if plan.stop { (Command::Stop, "stop") } else { (Command::Pause, "pause") };
        let Some(answer) = self.ask(command, plan.epoch, ABANDON)? else { return Ok(0) };
        self.recording = answer.recording;
        if answer.recording {
            return Ok(if answer.error == 0 { libc::EBUSY } else { answer.error });
        }
        let mut state = state();
        // It has closed its file. Nothing gets better by closing it again.
        if answer.error != 0 {
            warning!("DVR {what} finished with error {}", answer.error);
        } else {
            state.set_unavailable(false, "stopped");
        }
        if plan.stop {
            state.stopped = plan.epoch;
        } else {
            state.pause = false;
            state.paused = true;
        }
        state.idle = true;
        Ok(0)
    }

    /// Start recording or the live stream, or tell about a new video.
    fn configure(&mut self, plan: &Plan) -> Result<i32, Gone> {
        state().busy = true;
        let Some(config) = &mut self.config else { return Ok(libc::EIO) };
        let Some(before) = config.change(plan.video, plan.start.as_ref()) else {
            return Ok(libc::EIO);
        };
        self.video = plan.video_changes;
        // On the goggles, HDMI in has no overlay.
        if let Some(snapshot) = &plan.start {
            if cfg!(feature = "boxpro") || snapshot.source != ffi::SOURCE_HDMI_IN {
                // SAFETY: sound in any thread.
                unsafe {
                    ffi::Display_Osd(snapshot.record.osd);
                    ffi::Display_Osd_Readback();
                }
            }
            trace_capture(snapshot, plan.video);
        }
        let command = match plan {
            Plan { start: Some(_), .. } => Command::Start,
            Plan { live_stop: true, .. } => Command::LiveStop,
            _ => Command::Config,
        };
        let mut result = self.ask(command, plan.epoch, ABANDON);
        if matches!(result, Ok(None)) {
            result = self.ask(Command::Config, plan.epoch, ABANDON);
        }
        let error = match &result {
            Ok(answer) => Ok(answer.map_or(0, |answer| answer.error)),
            Err(gone) => Err(gone.0),
        };
        if let Some(config) = &mut self.config {
            config.answered(before, error);
        }
        let Some(answer) = result? else { return Ok(0) };
        self.recording = answer.recording;
        let mut state = state();
        if plan.live_stop {
            state.live_stop = false;
            state.paused = false;
        }
        let still_wanted = plan.start.is_some() && state.desired && state.stop == plan.epoch;
        Ok(match answer.error {
            _ if still_wanted && answer.recording => 0, // Also if it did so already.
            0 if still_wanted => libc::EIO,
            error => error,
        })
    }

    fn hello(&mut self, epoch: u32) -> Result<i32, Gone> {
        let Some(answer) = self.ask(Command::Hello, epoch, ABANDON)? else { return Ok(0) };
        self.last_hello = seconds();
        let mut state = state();
        if self.recording && !answer.recording {
            state.lost();
            state.idle = true;
        } else if !self.recording && answer.recording && state.retry.pending {
            // It started again by itself, for example with the card. Keep that.
            state.retry.pending = false;
            state.retry.retrying = true;
            state.desired = true;
        }
        self.recording = answer.recording;
        Ok(answer.error)
    }

    /// The scripts for the card stop the recorder and start a new one, and it can
    /// crash. Find the next one, and do again what was not done.
    fn reconnect(&mut self) {
        let previous = self.recorder;
        let answer = self.connect();
        self.adopt(answer, previous);
        self.video = 0;
        self.last_hello = seconds();
    }

    /// Try until a recorder answers.
    fn connect(&mut self) -> Answer {
        let began = seconds();
        self.recorder = 0;
        loop {
            self.client = Client::open().ok();
            if self.client.is_some() {
                if let Ok(Some(answer)) = self.ask(Command::Hello, 0, HELLO_WAIT) {
                    return answer;
                }
            }
            let mut state = state();
            if seconds() - began >= GRACE {
                state.set_unavailable(true, "not reachable");
            }
            state.retry_when_due();
            drop(state);
            sleep_us(100_000);
        }
    }

    /// Take over what this recorder says. A new one has not paused, so a change
    /// that still waits must pause it again.
    fn adopt(&mut self, answer: Answer, previous: u32) {
        self.recording = answer.recording;
        let mut state = state();
        state.fresh = false;
        if previous != 0 && !(answer.recording && answer.recorder == previous) {
            state.lost();
        }
        state.pause |= state.paused && state.resume.is_some();
        state.paused = false;
        state.stopped = state.stop;
        state.idle = !answer.recording;
        state.show_recording(answer.recording);
        if previous != 0 {
            let recording = answer.recording as i32;
            info!("DVR recorder {} connected (was {previous}), recording={recording}", answer.recorder);
        }
        if answer.error == 0 && !answer.recording {
            state.set_unavailable(false, "connected");
        }
    }
}

fn write_star() {
    super::see_clip(dvr_is_recording.load(SeqCst));
    let state = state();
    let Some((clip, ms)) = state.clip() else { return };
    let mut path = clip.to_owned();
    drop(state);
    path.push(".star.txt");
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(path) {
        let _ = writeln!(file, "{}:{:02} star", ms / 60000, ms / 1000 % 60);
    }
}

/// How the video comes in when recording starts, for `docs/analog-dvr.md`. Only
/// reads, and only with logging on.
fn trace_capture(snapshot: &Snapshot, video: video_resolution_t) {
    use std::fmt::Write;
    if !trace::enabled() {
        return;
    }
    let Snapshot { source, camera, pal, .. } = snapshot;
    let mut text = format!("capture source={source} camera={camera} vi={video} pal={pal}");
    if cfg!(feature = "goggle2") {
        // SAFETY: plain numbers.
        let (pal, timing) = unsafe { (g_hw_stat.av_pal_w, g_hw_stat.vdpo_tmg) };
        let _ = write!(text, " pal_set={pal} vdpo={timing}");
        let chips: [(&str, Chip, &[u8]); 2] = [
            ("fpga", i2c::FPGA, &[0x06, 0x80, 0x89, 0x8c, 0x8d, 0x8e, 0x8f, 0xa7]),
            ("tp2825", i2c::TP2825, &[0x01, 0x07, 0x08, 0x09, 0x0a, 0x0b]),
        ];
        for (name, chip, registers) in chips {
            let _ = write!(text, " {name}");
            for (i, &register) in registers.iter().enumerate() {
                let space = if i == 0 { "" } else { " " };
                let _ = write!(text, "{space}[{register:02x}]={:02x}", chip.read(register));
            }
        }
    }
    trace::write("app", format_args!("{text}"));
}
