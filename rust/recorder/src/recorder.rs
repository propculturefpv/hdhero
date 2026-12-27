//! Decides when to record and to stream, and puts the frames where they belong.

use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use hdhero_common::ini::Ini;
use hdhero_common::share::{Frame, Share};
use hdhero_common::time::{tick_ms, LocalTime};
use hdhero_common::{debug, error, info, trace};

use crate::audio::{Capture, Monitor};
use crate::conf::{self, Input, Record, Sound, SoundCodec, Video};
use crate::health::WriteHealth;
use crate::mux::Mux;
use crate::status::{self, Board, Status};
use crate::venc::{Channel, Encoder};
use crate::{clips, daily_log, disk, snapshot};

macro_rules! dvr_trace { ($($arg:tt)*) => { trace::write("rec", format_args!($($arg)*)) } }

/// Loop recording starts to make room below LOW, or MARGIN above "full" if that
/// is more, and stops HEADROOM higher, or at TARGET. All in megabytes.
const ROLL_LOW: u32 = 512;
const ROLL_MARGIN: u32 = 256;
const ROLL_TARGET: u32 = 1024;
const ROLL_HEADROOM: u32 = 512;
/// Tries in one go, so that a card that went read-only cannot hold things up.
const ROLL_TRIES: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Idle,
    Run,
    Stop,
}

/// The open file and its clocks. The encoder threads write to it.
#[derive(Default)]
struct Writer {
    mux: Option<Mux>,
    video_frames: u32,
    audio_frames: u32,
    /// Time of the first frame of each kind. Picture and sound have clocks of
    /// their own, and the later one is moved by how much it came later.
    video_base: u64,
    audio_base: u64,
    video_delay: u64,
    audio_delay: u64,
    fps_since: u32,
    fps_frames: u32,
    health: WriteHealth,
    failed: bool,
}

impl Writer {
    fn begin(&mut self, mux: Mux) {
        *self = Self { mux: Some(mux), fps_since: tick_ms(), ..Default::default() };
    }

    fn note(&mut self, ok: bool) {
        if self.health.report(ok, tick_ms()) {
            self.failed = true; // Recorder::run stops the recording.
        }
    }

    /// False: a key frame is needed first.
    fn video(&mut self, data: &[u8], frame: Frame, time: u64) -> bool {
        let Some(mux) = &mut self.mux else { return true };
        if self.video_frames == 0 {
            if frame != Frame::Key {
                return false;
            }
            debug!("first picture: {} bytes, time {time}", data.len());
            self.video_base = time;
        }
        if self.audio_frames == 0 {
            self.audio_delay = time.wrapping_sub(self.video_base);
        }
        let time = time.wrapping_sub(self.video_base).wrapping_add(self.video_delay) / 10;
        let ok = mux.write_video(data, frame == Frame::Key, time);
        self.note(ok);
        self.video_frames += 1;
        self.fps_frames += 1;
        true
    }

    fn audio(&mut self, data: &[u8], time: u64) {
        let Some(mux) = &mut self.mux else { return };
        if self.audio_frames == 0 {
            debug!("first sound: {} bytes, time {time}", data.len());
            self.audio_base = time;
        }
        if self.video_frames == 0 {
            self.video_delay = time.wrapping_sub(self.audio_base);
        }
        let time = time.wrapping_sub(self.audio_base).wrapping_add(self.audio_delay) / 10;
        let ok = mux.write_audio(data, time);
        self.note(ok);
        self.audio_frames += 1;
    }

    /// Finish the file. False if that failed.
    fn close(&mut self, reason: &str) -> bool {
        let Some(mux) = self.mux.take() else { return true };
        let path = mux.path().to_owned();
        dvr_trace!(
            "record_close begin reason={reason} file='{path}' frames={} bytes={}",
            self.video_frames,
            mux.bytes()
        );
        let closed = mux.close();
        dvr_trace!(
            "record_close end reason={reason} file='{path}' flush={} trailer={} io={}",
            closed.flush,
            closed.trailer,
            closed.io
        );
        closed.flush >= 0 && closed.trailer >= 0 && closed.io >= 0
    }
}

/// How the running recording is set up. A new file gets the same.
#[derive(Clone, Copy, Debug, Default)]
struct Setup {
    input: Input,
    video: Video,
    sound: Option<(Sound, SoundCodec)>,
}

pub struct Recorder {
    pub config: String,
    pub params: Record,
    /// The app is about to switch the video input: nothing may use it.
    pub paused: bool,
    pub stream_enabled: bool,
    /// A file could not be finished. The app resets this before it stops us.
    pub close_failed: bool,

    encoder: Encoder,
    live: Encoder,
    capture: Capture,
    monitor: Monitor,
    writer: Arc<Mutex<Writer>>,
    share: Arc<Mutex<Option<Share>>>,
    snapshot: Option<JoinHandle<()>>,

    watch: disk::Watch,
    disk: disk::Status,
    board: Board,
    /// What is wanted, and what is so.
    wanted: State,
    state: State,
    setup: Option<Setup>,
    next_index: i32,
    began: u32,
    nothing_left: bool,
}

impl Recorder {
    pub fn new(config: String) -> Self {
        let params = conf::record(&Ini::load(&config));
        info!("{params:?}");
        let share = Share::open().map_err(|e| error!("live stream: {e}")).ok();
        let mut board = Board::new();
        board.set(Status::Idle);
        Self {
            watch: disk::Watch::start(&params.disk),
            config,
            params,
            paused: false,
            stream_enabled: true,
            close_failed: false,
            encoder: Encoder::new(),
            live: Encoder::new(),
            capture: Capture::new(),
            monitor: Monitor::new(),
            writer: Default::default(),
            share: Arc::new(Mutex::new(share)),
            snapshot: None,
            disk: Default::default(),
            board,
            wanted: State::Idle,
            state: State::Idle,
            setup: None,
            next_index: 0,
            began: 0,
            nothing_left: false,
        }
    }

    fn writer(&self) -> MutexGuard<'_, Writer> {
        self.writer.lock().unwrap()
    }

    pub fn ini(&self) -> Ini {
        Ini::load(&self.config)
    }

    pub fn load_params(&mut self) {
        let ini = self.ini();
        self.params = conf::record(&ini);
        let kind = ini.get("record", "type").unwrap_or_default();
        dvr_trace!("loadConf conf={} rawType='{kind}' packType='{}'", self.config, self.params.kind);
    }

    /// A file is open.
    pub fn recording(&self) -> bool {
        self.writer().mux.is_some()
    }

    /// The encoder runs.
    pub fn encoding(&self) -> bool {
        self.encoder.running()
    }

    pub fn want_start(&mut self) {
        self.run(State::Run);
    }

    pub fn want_stop(&mut self) {
        self.run(State::Stop);
    }

    /// Everything that has to be looked after twice a second.
    pub fn tick(&mut self) {
        self.check_disk();
        self.make_room();
        self.board.retry();
        self.run(self.wanted);
        self.next_file_if_due();
    }

    fn run(&mut self, wanted: State) {
        self.wanted = wanted;
        if self.wanted != self.state {
            match self.wanted {
                State::Run => {
                    if let Err(e) = self.start() {
                        error!("start failed: {e:x}");
                        self.stop(false);
                    }
                }
                State::Stop => self.stop(false),
                State::Idle => {}
            }
        } else if self.state == State::Run {
            if self.must_stop() {
                self.stop(false);
            } else if self.writer().failed {
                // Stop for good: the app decides whether to try again, and tells the pilot.
                error!("writes to the card keep failing");
                dvr_trace!("write failure, stopping");
                self.wanted = State::Stop;
                self.stop(true);
            } else {
                self.check_frames();
            }
        }
    }

    fn check_frames(&mut self) {
        let now = tick_ms();
        let mut writer = self.writer();
        let (since, frames) = (writer.fps_since, writer.fps_frames);
        let late = self.board.status() == Some(Status::NoFrames);
        let status = if now.wrapping_sub(since) >= 1000 {
            (frames < 10).then_some(Status::NoFrames)
        } else if late {
            Some(Status::Recording)
        } else {
            return;
        };
        (writer.fps_since, writer.fps_frames) = (now, 0);
        drop(writer);
        if let Some(status) = status {
            self.board.set(status);
        }
    }

    fn must_stop(&self) -> bool {
        self.disk.full || !self.disk.mounted
    }

    fn clip_path(&self, stem: &str, kind: &str) -> String {
        format!("{}{stem}.{kind}", self.params.folder)
    }

    fn new_stem(&self) -> String {
        clips::stem(self.params.naming, self.next_index, &self.params.label, LocalTime::now())
    }

    fn open_file(&mut self, setup: &Setup, path: &str) -> Result<Mux, i32> {
        let headers = self.encoder.channel().headers().unwrap_or_default();
        Mux::create(path, &setup.video, &headers, setup.sound.as_ref().map(|(sound, codec)| (sound, codec)))
    }

    fn start(&mut self) -> Result<(), i32> {
        if self.recording() || self.must_stop() {
            return Ok(());
        }
        let ini = self.ini();
        let setup = Setup {
            input: conf::input(&ini),
            video: conf::video(&ini, false),
            sound: self.params.audio.then(|| (conf::sound(&ini), conf::sound_codec(&ini))),
        };
        self.setup = Some(setup);
        self.encoder.prepare(&setup.input, &setup.video)?;
        if let Some((sound, codec)) = &setup.sound {
            self.capture.prepare(sound, codec)?;
        }

        let stem = self.new_stem();
        let path = self.clip_path(&stem, self.params.kind);
        dvr_trace!("record_start file='{path}' packType='{}' conf='{}'", self.params.kind, self.config);
        let mux = self.open_file(&setup, &path).inspect_err(|_| self.board.set(Status::FileError))?;
        self.writer().begin(mux);
        self.began = tick_ms();

        let writer = self.writer.clone();
        self.encoder.start(move |channel, data, frame, time| {
            let good = writer.lock().unwrap().video(data, frame, time);
            if !good {
                channel.request_key_frame();
            }
        })?;
        if setup.sound.is_some() {
            let writer = self.writer.clone();
            self.capture.start(move |data, time| writer.lock().unwrap().audio(data, time))?;
        }

        self.state = State::Run;
        self.board.set(Status::Recording);
        self.file_opened(&stem, &path);
        info!("{setup:?}");
        Ok(())
    }

    fn file_opened(&mut self, stem: &str, path: &str) {
        self.next_index += 1;
        status::publish_clip(path);
        self.join_snapshot();
        self.snapshot = snapshot::take(self.encoder.port(), self.clip_path(stem, "jpg"));
    }

    fn join_snapshot(&mut self) {
        if let Some(thread) = self.snapshot.take() {
            let _ = thread.join();
        }
    }

    fn stop(&mut self, file_error: bool) {
        let had_file = self.recording();
        if had_file {
            dvr_trace!("record_stop begin packType='{}'", self.params.kind);
        }
        self.capture.stop(!self.monitor.playing());
        self.join_snapshot(); // It uses the port, which may go away now.
        self.encoder.stop(!self.live.running());
        let closed = self.writer().close("stop");
        self.close_failed |= !closed;
        self.state = State::Stop;

        let status = if file_error {
            Status::FileError
        } else if !self.disk.mounted {
            Status::NoDisk
        } else if self.disk.full {
            Status::DiskFull
        } else {
            Status::Idle
        };
        self.board.set(status);
        status::clear_clip();
        if had_file {
            dvr_trace!("record_stop end status={}", status as u8);
        }
    }

    /// Go on in a new file when this one is long or large enough. The encoder
    /// keeps running, so only the pictures up to the next key frame are lost.
    fn next_file_if_due(&mut self) {
        if self.wanted != State::Run || self.state != State::Run {
            return;
        }
        let Some(setup) = self.setup else { return };
        let writer = self.writer.clone();
        let mut writer = writer.lock().unwrap(); // Frames wait meanwhile.
        let long = tick_ms().wrapping_sub(self.began) >= self.params.duration_ms;
        if !long && writer.mux.as_ref().is_none_or(|mux| mux.bytes() < self.params.size) {
            return;
        }
        let closed = writer.close("segment_rollover");
        self.close_failed |= !closed;
        let stem = self.new_stem();
        let path = self.clip_path(&stem, self.params.kind);
        match self.open_file(&setup, &path) {
            Ok(mux) => {
                writer.begin(mux);
                drop(writer);
                self.began = tick_ms();
                self.encoder.channel().request_key_frame();
                self.file_opened(&stem, &path);
            }
            Err(_) => {
                dvr_trace!("segment start failed file='{path}'");
                drop(writer); // The encoder thread needs it to finish.
                self.wanted = State::Stop;
                self.stop(true);
            }
        }
    }

    pub fn check_disk(&mut self) {
        if !self.watch.update(self.params.full_mb, &mut self.disk) {
            return;
        }
        if !self.disk.inserted || !self.disk.mounted {
            error!("no card: {:?}", self.disk);
            self.board.set(Status::NoDisk);
        } else if !disk::ensure_folder(&self.params.folder) {
            self.board.set(Status::NoFolder);
        } else if self.disk.full {
            error!("card full");
            self.board.set(Status::DiskFull);
        } else {
            self.next_index = clips::highest_index(&self.params.folder) + 1;
            debug!("next clip: {}", self.next_index);
        }
    }

    /// Loop recording: remove the oldest clips before the card is full.
    ///
    /// Only while a recording is wanted. A full card that is just being browsed
    /// must not lose a file. With nothing left to remove the recording stops on
    /// a full card, as it does without loop recording.
    fn make_room(&mut self) {
        if !self.params.rolling || self.wanted != State::Run || !self.disk.mounted {
            self.nothing_left = false;
            return;
        }
        let low = ROLL_LOW.max(self.params.full_mb + ROLL_MARGIN);
        let target = ROLL_TARGET.max(low + ROLL_HEADROOM);
        let mut free = disk::free_mb(&self.params.disk);
        if free >= low {
            self.nothing_left = false;
            return;
        }
        // Ask the writer and not the file for the app, which may be missing.
        let current = self.writer().mux.as_ref().map(|mux| mux.name().to_owned());
        let clips = clips::oldest(&self.params.folder, current.as_deref());
        if clips.is_empty() {
            if !self.nothing_left {
                error!("rolling: {free} MB free, nothing left to reclaim");
                daily_log::write(true, format_args!("rolling: {free} MB free, nothing left to reclaim"));
            }
            self.nothing_left = true;
            return;
        }
        self.nothing_left = false;

        let (mut removed, mut failed) = (false, false);
        for clip in clips.iter().take(ROLL_TRIES) {
            if free >= target {
                break;
            }
            if let Err(e) = clips::remove(&self.params.folder, clip) {
                if !failed {
                    error!("rolling: could not remove {clip}: {e}");
                }
                failed = true;
                continue;
            }
            removed = true;
            free = disk::free_mb(&self.params.disk);
            info!("rolling: removed {clip}, {free} MB free");
            daily_log::write(false, format_args!("rolling: removed {clip}, {free} MB free"));
        }
        if removed {
            // The watch may still have the old number, and that must not stop
            // the recording.
            self.disk.full = free < self.params.full_mb;
        }
    }

    pub fn save_config(&self) {
        let mut ini = self.ini();
        let (input, video) = (self.setup.map(|s| s.input), self.setup.map(|s| s.video));
        conf::store(&mut ini, &self.params, input, video);
        if let Err(e) = ini.save(&self.config) {
            error!("{}: {e}", self.config);
        }
    }

    pub fn play_sound(&mut self) {
        let sound = conf::sound(&self.ini());
        if self.monitor.start(&sound).is_err() {
            self.stop_sound();
        }
    }

    pub fn stop_sound(&mut self) {
        self.monitor.stop(!(self.encoding() && self.params.audio));
    }

    /// Encode the live stream only while someone watches.
    pub fn stream_if_watched(&mut self) {
        if self.paused {
            return;
        }
        let watched = self.share.lock().unwrap().as_mut().is_some_and(Share::connected);
        if !watched {
            self.stop_stream();
        } else if self.stream_enabled {
            self.start_stream();
        }
    }

    pub fn start_stream(&mut self) {
        if self.live.running() {
            return;
        }
        if let Err(e) = self.try_stream() {
            error!("live stream failed: {e:x}");
            self.live.stop(!self.encoder.running());
        }
    }

    fn try_stream(&mut self) -> Result<(), i32> {
        let ini = self.ini();
        let (input, video) = (conf::input(&ini), conf::video(&ini, true));
        self.live.prepare(&input, &video)?;
        let share = self.share.clone();
        let mut begun: Option<(u64, Vec<u8>)> = None;
        self.live.start(move |channel: Channel, data, frame, time| {
            if begun.is_none() {
                if frame != Frame::Key {
                    channel.request_key_frame();
                    return;
                }
                let Ok(headers) = channel.headers() else { return };
                begun = Some((time, headers));
            }
            let Some((base, headers)) = &begun else { return };
            let millis = (time.wrapping_sub(*base) / 1000) as u32;
            if let Some(share) = share.lock().unwrap().as_mut() {
                if frame == Frame::Key {
                    share.add_video(headers, Frame::Headers, millis);
                }
                share.add_video(data, frame, millis);
            }
        })?;
        info!("live stream: {input:?} {video:?}");
        Ok(())
    }

    pub fn stop_stream(&mut self) {
        if self.live.running() {
            self.live.stop(!self.encoder.running());
            if let Some(share) = self.share.lock().unwrap().as_mut() {
                share.reset();
            }
        }
    }

    pub fn shut_down(mut self) {
        self.stop(false);
        self.stop_stream();
        self.stop_sound();
    }
}
