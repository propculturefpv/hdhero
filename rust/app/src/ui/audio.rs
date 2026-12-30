//! What is recorded, how loud everything is, and a test for each of them.

use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use super::app::{self, save_setting, setting, Save};
use super::look::px;
use super::menu::Page;
use super::style;
use super::widgets::{self, Choice, Rows, Slider};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Object, DIAL, INDICATOR};
use crate::shared::Shared;
use crate::util::wav_duration_ms;

const RECORD_ROW: usize = 0;
const SOURCE_ROW: usize = 1;
const FIRST_VOLUME_ROW: usize = 2;
const TEST_ROW: usize = 6;
const BACK_ROW: usize = 7;

pub static PAGE: Page = Page { hint, fact, leave, update, turn, click, ..Page::new("Audio", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

const PROGRESS_SIZE: (i32, i32) = (px(200), px(16));

static RECORD: Choice = Choice::new();
static SOURCE: Choice = Choice::new();

/// A row with a number from 0 to `most`.
struct Volume {
    name: &'static str,
    key: &'static CStr,
    most: i32,
    slider: Slider,
    /// In the settings.
    value: fn() -> *mut i32,
    /// Called when the pilot is done with it.
    apply: fn(i32),
}

fn records_microphone() -> bool {
    setting!(record.audio_source) == ffi::SETTING_RECORD_AUDIO_SOURCE_MIC
}

// SAFETY, for all of these: only numbers, from the thread of the menu.
static VOLUMES: [Volume; 4] = [
    Volume {
        name: "DVR Playback",
        key: c"dvr_audio_volume_v2",
        most: 8,
        slider: Slider::new(),
        value: || unsafe { &raw mut ffi::g_setting.record.dvr_audio_volume },
        apply: |_| (),
    },
    Volume {
        name: "Live Volume",
        key: c"live_audio_volume",
        most: 10,
        slider: Slider::new(),
        value: || unsafe { &raw mut ffi::g_setting.record.live_audio_volume },
        apply: |volume| unsafe { ffi::dvr_set_live_audio_volume(volume) },
    },
    Volume {
        name: "Mic Gain",
        key: c"mic_gain",
        most: 7,
        slider: Slider::new(),
        value: || unsafe { &raw mut ffi::g_setting.record.mic_gain },
        apply: |gain| {
            if records_microphone() {
                unsafe { ffi::dvr_set_mic_gain(gain) };
            }
        },
    },
    Volume {
        name: "Line/AV Gain",
        key: c"linein_gain",
        most: 7,
        slider: Slider::new(),
        value: || unsafe { &raw mut ffi::g_setting.record.linein_gain },
        apply: |gain| {
            if !records_microphone() {
                unsafe { ffi::dvr_set_linein_gain(gain) };
            }
        },
    },
];

impl Volume {
    fn get(&self) -> i32 {
        // SAFETY, here and below: a part of the settings.
        unsafe { (self.value)().read_volatile() }
    }

    fn set(&self, value: i32) {
        unsafe { (self.value)().write_volatile(value) };
        self.slider.set(value);
    }
}

/// The volume that the dial changes, and whether it has.
static ACTIVE: Shared<Option<(usize, bool)>> = Shared::new(None);

/// The four tests, by the order of their buttons.
#[derive(Clone, Copy, PartialEq)]
enum Test {
    /// Plays a file.
    Dvr,
    /// What comes in goes right to the headphones.
    Live,
    /// Records a few seconds and plays them.
    Microphone,
    LineIn,
}
const TESTS: [(Test, &str); 4] =
    [(Test::Dvr, "DVR"), (Test::Live, "Live"), (Test::Microphone, "Mic"), (Test::LineIn, "Line/AV")];
const TEST_SECONDS: u32 = 5;

/// The test that was chosen last.
static TEST: Choice = Choice::new();
/// How far the running one is.
static PROGRESS: Shared<Object> = Shared::new(Object::NONE);

/// The dial chooses a test.
static IS_CHOOSING_TEST: AtomicBool = AtomicBool::new(false);
static CHOSEN_TEST: AtomicUsize = AtomicUsize::new(0);

/// What a running test does now.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Preparing,
    Recording,
    Playing,
}

/// Which test runs, and its phase with its length in ms. That is 0 if nobody
/// knows it.
type Running = Option<(usize, Phase, u32)>;
static RUNNING: Shared<Running> = Shared::new(None);

/// The phase that is shown, and for how long already.
static SHOWN: Shared<(Option<Phase>, u32)> = Shared::new((None, 0));

fn hint() -> &'static str {
    if IS_CHOOSING_TEST.load(Relaxed) {
        "Turn: choose a test. Press: start"
    } else {
        "Right button: back"
    }
}

/// What a running test does.
fn fact() -> String {
    RUNNING.get().map_or(String::new(), |(test, phase, _)| {
        let phase = match phase {
            Phase::Preparing => "Preparing",
            Phase::Recording => "Recording",
            Phase::Playing => "Playing",
        };
        format!("{}: {}", tr(TESTS[test].1), tr(phase))
    })
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Audio"));
    // On the G1, the menu disturbs the sound a little: about 130 clicks a second,
    // which recordings of a video do not have. No software can change that. On the
    // others, a video that is received works for the tests too, not only a cable.
    let how = "Mic and Line/AV: record 5 s, then play it.";
    let note = if cfg!(feature = "goggle") {
        "Clicks or static in a test are normal here. Flight recordings do not have them."
    } else {
        "Live and Line/AV need an active analog audio source."
    };
    let rest = widgets::space(widgets::note(content, &format!("{}\n{}", tr(how), tr(note))));

    ROWS.create(content, BACK_ROW + 1, rest);
    RECORD.create(&ROWS, tr("Record Audio"), &[tr("Yes"), tr("No")], RECORD_ROW);
    SOURCE.create(&ROWS, tr("Audio Source"), &[tr("Mic"), tr("Line In"), tr("A/V In")], SOURCE_ROW);
    for (volume, row) in VOLUMES.iter().zip(FIRST_VOLUME_ROW..) {
        volume.slider.create(&ROWS, tr(volume.name), volume.most, volume.get(), row);
    }
    TEST.create(&ROWS, tr("Run Test"), &TESTS.map(|(_, name)| tr(name)), TEST_ROW);
    let progress = widgets::progress_bar(ROWS.card(TEST_ROW), PROGRESS_SIZE);
    progress.add_style(&style::LINE_DIAL, DIAL);
    progress.add_style(&style::FILLING_DIAL, INDICATOR | DIAL);
    progress.align(ffi::LV_ALIGN_RIGHT_MID as _, -px(28), 0);
    progress.show(false);
    PROGRESS.set(progress);
    ROWS.back(BACK_ROW);

    RECORD.select(i32::from(!setting!(record.audio)));
    SOURCE.select(setting!(record.audio_source) as _);
    update_rows();
    page
}

fn update_rows() {
    ROWS.enable(SOURCE_ROW, RECORD.selected() == 0);
}

/// Show how far a running test is.
fn update(milliseconds: u32) {
    let running = RUNNING.get();
    let phase = running.map(|(_, phase, _)| phase);
    let (shown, shown_ms) = SHOWN.get();
    let passed = if shown == phase { shown_ms.wrapping_add(milliseconds) } else { 0 };
    SHOWN.set((phase, passed));
    let progress = PROGRESS.get();
    if progress.is_shown() != phase.is_some() {
        progress.show(phase.is_some());
    }
    match running {
        // Nobody knows how long that takes.
        Some((_, Phase::Preparing, _)) => progress.set_value(0),
        Some((.., length)) if length > 0 => {
            progress.set_value((u64::from(passed.min(length)) * 100 / u64::from(length)) as _);
        }
        _ => progress.set_value(100),
    }
}

fn leave() {
    leave_volume();
    IS_CHOOSING_TEST.store(false, Relaxed);
}

/// Returns whether the dial was changing one.
fn leave_volume() -> bool {
    let Some((index, has_changed)) = ACTIVE.get() else { return false };
    let volume = &VOLUMES[index];
    volume.slider.set_active(false);
    app::select_row();
    if has_changed {
        volume.get().save(c"record", volume.key);
        (volume.apply)(volume.get());
    }
    ACTIVE.set(None);
    true
}

fn turn(key: u8) {
    if IS_CHOOSING_TEST.load(Relaxed) {
        let count = TESTS.len() as i32;
        let next = (CHOSEN_TEST.load(Relaxed) as i32 + app::step(key)).rem_euclid(count);
        CHOSEN_TEST.store(next as _, Relaxed);
        TEST.select(next);
    } else if let Some((index, _)) = ACTIVE.get() {
        let volume = &VOLUMES[index];
        let value = (volume.slider.value() + app::step(key)).clamp(0, volume.most);
        if value != volume.get() {
            volume.set(value);
            ACTIVE.set(Some((index, true)));
        }
    }
}

fn click(row: usize) {
    if leave_volume() {
        return;
    }
    if IS_CHOOSING_TEST.load(Relaxed) {
        if RUNNING.get().is_none() {
            IS_CHOOSING_TEST.store(false, Relaxed);
            app::select_row();
            start_test();
        }
        return;
    }
    match row {
        RECORD_ROW => {
            save_setting!(record.audio = RECORD.select_next() == 0);
            update_rows();
        }
        SOURCE_ROW => save_setting!(record.audio_source = SOURCE.select_next() as _),
        TEST_ROW => {
            if can_test() {
                IS_CHOOSING_TEST.store(true, Relaxed);
                app::change_value();
            }
        }
        FIRST_VOLUME_ROW..TEST_ROW => {
            let index = row - FIRST_VOLUME_ROW;
            ACTIVE.set(Some((index, false)));
            app::change_value();
            VOLUMES[index].slider.set_active(true);
        }
        _ => {}
    }
}

/// A test changes where the sound comes from, which would spoil a recording.
fn can_test() -> bool {
    // SAFETY: a plain flag.
    let is_recording = unsafe { (&raw const ffi::dvr_is_recording).read_volatile() };
    RUNNING.get().is_none() && !is_recording
}

fn start_test() {
    if !can_test() {
        return;
    }
    let index = CHOSEN_TEST.load(Relaxed);
    RUNNING.set(Some((index, Phase::Preparing, 0)));
    let thread = std::thread::Builder::new().spawn(move || {
        run_test(index);
        RUNNING.set(None);
    });
    if thread.is_err() {
        RUNNING.set(None);
    }
}

// SAFETY, for everything below: any thread may call these functions, and
// nothing else uses the sound while the menu is open.

fn run_test(index: usize) {
    let source_before = setting!(record.audio_source) as u8;
    let was_live = unsafe { ffi::dvr_live_audio_is_enabled() };
    let set_phase = |phase, length| RUNNING.set(Some((index, phase, length)));
    const LENGTH: u32 = TEST_SECONDS * 1000;
    let recorded = c"/tmp/hdzero_audio_test.wav";

    let test = TESTS[index].0;
    match test {
        Test::Dvr => {
            unsafe { ffi::dvr_mute_live_audio() };
            prepare_playing();
            let sample = sample();
            set_phase(Phase::Playing, wav_duration_ms(crate::c::os(sample)));
            play(sample);
            end_playing(was_live);
        }
        Test::Live => {
            let set_volume = || {
                let volume = setting!(record.live_audio_volume);
                unsafe { ffi::dvr_set_live_audio_volume(volume) };
            };
            unsafe {
                ffi::dvr_select_audio_source(ffi::SETTING_RECORD_AUDIO_SOURCE_LINE_IN as _);
                ffi::dvr_enable_line_out(true);
            }
            set_volume();
            set_phase(Phase::Playing, LENGTH);
            std::thread::sleep(Duration::from_secs(TEST_SECONDS.into()));
            if was_live {
                set_volume();
            } else {
                unsafe { ffi::dvr_enable_line_out(false) };
            }
        }
        Test::Microphone | Test::LineIn => {
            unsafe { ffi::dvr_mute_live_audio() };
            unsafe {
                ffi::dvr_select_audio_source(if test == Test::Microphone {
                    ffi::SETTING_RECORD_AUDIO_SOURCE_MIC
                } else {
                    ffi::SETTING_RECORD_AUDIO_SOURCE_LINE_IN
                } as _);
            }
            set_phase(Phase::Recording, LENGTH);
            record(recorded);
            prepare_playing();
            set_phase(Phase::Playing, LENGTH);
            play(recorded);
            end_playing(was_live);
        }
    }
    if test != Test::Dvr {
        unsafe { ffi::dvr_select_audio_source(source_before) };
    }
}

/// The pilot's own file, if there is one on the card.
fn sample() -> &'static CStr {
    let own = c"/mnt/extsd/dvr_playback_volume_test.wav";
    if crate::c::os(own).exists() {
        own
    } else {
        c"/mnt/app/app/audio/dvr_playback_volume_test.wav"
    }
}

/// The kernel of the G1 adds noise with ALSA's tools, both when it plays and when
/// it records. The media libraries that the recorder uses do not. On the others,
/// ALSA is fine with a large buffer.
fn play(file: &CStr) {
    if cfg!(feature = "goggle") {
        unsafe { ffi::wav_test_play(file.as_ptr()) };
    } else {
        alsa("aplay", "", file);
    }
}

fn record(file: &CStr) {
    if cfg!(feature = "goggle") {
        unsafe { ffi::wav_test_record(file.as_ptr(), TEST_SECONDS as _) };
    } else {
        alsa("arecord", &format!("-t wav -f S16_LE -c2 -r 48000 -d {TEST_SECONDS} "), file);
    }
}

fn alsa(tool: &str, options: &str, file: &CStr) {
    let file = file.to_string_lossy();
    app::execute(&format!("/mnt/app/app/record/audio/{tool} -D plughw:audiocodec -B 500000 -F 125000 {options}{file}"));
}

/// One of the ways that the sound can take.
fn select(way: &str) {
    app::execute(&format!("/mnt/app/script/audio_sel.sh {way}"));
}

fn mixer(control: &str, value: &str) {
    app::execute(&format!("amixer cset name='{control}' {value}"));
}

fn prepare_playing() {
    let volume = setting!(record.dvr_audio_volume);
    select("out_on");
    if cfg!(feature = "goggle") {
        // As the player does it. With `out_dac_on`, the G1 adds noise.
        unsafe {
            ffi::dvr_mute_live_audio();
            ffi::dvr_set_dvr_audio_volume(volume);
        }
        return;
    }
    select("out_linein_off");
    // The microphones may be on since the start, and would be heard too.
    select("out_mic1_off");
    select("out_mic2_off");
    select("out_dac_on");
    // `aplay` uses the first of two channel pairs. Whatever else is mixed in is
    // heard as noise. The player sets this up by itself.
    mixer("DACL Mixer AIF1DA0L Switch", "1");
    mixer("DACR Mixer AIF1DA0R Switch", "1");
    mixer("DACL Mixer ADCL Switch", "0");
    mixer("DACR Mixer ADCR Switch", "0");
    unsafe { ffi::dvr_set_dvr_audio_volume(volume) };
    // That is for both pairs. The next one who plays something turns it up again.
    mixer("AIF1 DAC timeslot 1 volume", "0,0");
}

fn end_playing(was_live: bool) {
    if !cfg!(feature = "goggle") {
        select("out_dac_off");
    }
    if was_live {
        unsafe { ffi::dvr_restore_live_audio() };
    } else {
        select("out_off");
    }
}
