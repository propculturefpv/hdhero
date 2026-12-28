//! What is recorded, how loud everything is, and a test for each of them.

use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use super::app::{self, save_setting, setting, Save};
use super::look;
use super::menu::Page;
use super::widgets::{self, Choice, Rows, Slider};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{rgb, Cells, Grid, Object, CENTER, LAST, START};
use crate::shared::Shared;
use crate::util::wav_duration_ms;

const RECORD_ROW: usize = 0;
const SOURCE_ROW: usize = 1;
const VOLUME_TITLE_ROW: usize = 2;
const FIRST_VOLUME_ROW: usize = 3;
const TEST_ROW: usize = 7;
const BACK_ROW: usize = 8;
const NOTE_ROW: usize = 9;

pub static PAGE: Page = Page { leave, update, turn, click, ..Page::new("Audio", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 132, 132, 106, 80, 80, LAST], rows: &[36, 36, 36, 36, 36, 36, 36, 36, 36, 36, LAST] }
} else {
    Grid { columns: &[160, 200, 200, 160, 120, 120, LAST], rows: &[50, 50, 50, 50, 50, 50, 50, 50, 50, 50, LAST] }
};
const TEST_BUTTON: (i32, i32) = if look::IS_SMALL { (84, 28) } else { (122, 40) };
const TEST_BUTTON_GAP: i32 = if look::IS_SMALL { 8 } else { 12 };
const TEST_BUTTON_COLOR: ffi::lv_color_t = if look::IS_SMALL { rgb(0x64, 0x64, 0x64) } else { rgb(0x40, 0x40, 0x40) };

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

#[derive(Clone, Copy)]
struct TestButton {
    button: Object,
    /// Grows from left to right while the test runs.
    filling: Object,
    label: Object,
}
static BUTTONS: Shared<[TestButton; 4]> =
    Shared::new([TestButton { button: Object::NONE, filling: Object::NONE, label: Object::NONE }; 4]);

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

/// What the buttons show.
#[derive(Clone, Copy)]
struct Shown {
    phase: Option<Phase>,
    phase_ms: u32,
    /// Decides whether a button that blinks is bright.
    blink_ms: u32,
}
static SHOWN: Shared<Shown> = Shared::new(Shown { phase: None, phase_ms: 0, blink_ms: 0 });

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Audio"));
    let content = widgets::content(section, &GRID, &ROWS);
    RECORD.create(content, tr("Record Audio"), &[tr("Yes"), tr("No")], RECORD_ROW as _);
    SOURCE.create(content, tr("Audio Source"), &[tr("Mic"), tr("Line In"), tr("A/V In")], SOURCE_ROW as _);
    widgets::label(content, &format!("{}:", tr("Volume Control")), 0, VOLUME_TITLE_ROW as _, 2);
    widgets::label(content, tr("Run Test"), 1, TEST_ROW as _, 1);
    create_test_buttons(content);
    for (volume, row) in VOLUMES.iter().zip(FIRST_VOLUME_ROW as u32..) {
        volume.slider.create(content, tr(volume.name), volume.most, volume.get(), row);
        volume.slider.move_to_column(1, row);
    }
    widgets::back(content, BACK_ROW);
    // On the G1, the menu disturbs the sound a little: about 130 clicks a second,
    // which recordings of a video do not have. No software can change that. On the
    // others, a video that is received works for the tests too, not only a cable.
    let note = if cfg!(feature = "goggle") {
        tr("1. Mic: record 5s, auto playback.\n2. Line/AV: record 5s, auto playback.\n3. Test fill: pulsing = loading, red = recording, green = playback.\n4. Clicking or static during tests is normal in the menu, flight recordings are unaffected.")
    } else {
        tr("1. Mic: record 5s, auto playback.\n2. Line/AV: record 5s, auto playback.\n3. Test fill: pulsing = loading, red = recording, green = playback.\n4. Live & Line/AV need an active analog audio source.")
    };
    let note = widgets::note(content, note, NOTE_ROW);
    note.set_padding_top(0);
    note.place((START, START), Cells(1, 5), Cells(NOTE_ROW as _, 1));

    RECORD.select(i32::from(!setting!(record.audio)));
    SOURCE.select(setting!(record.audio_source) as _);
    update_rows();
    page
}

fn update_rows() {
    let is_recorded = RECORD.selected() == 0;
    SOURCE.enable(is_recorded);
    ROWS.allow(SOURCE_ROW, is_recorded);
    ROWS.allow(VOLUME_TITLE_ROW, false);
    ROWS.allow(NOTE_ROW, false);
}

fn create_test_buttons(content: Object) {
    let (width, height) = TEST_BUTTON;
    let count = TESTS.len() as i32;
    let container = content.panel();
    container.set_size(count * width + (count - 1) * TEST_BUTTON_GAP, height);
    container.never_scroll();
    container.add_style(&super::style::CONTENT, crate::lvgl::MAIN);
    container.set_background_opacity(0);
    container.set_border_width(0);
    container.set_padding(0);
    container.place((START, CENTER), Cells(2, 4), Cells(TEST_ROW as _, 1));

    let mut x = 0;
    BUTTONS.set(TESTS.map(|(_, name)| {
        let button = container.button();
        button.set_size(width, height);
        button.set_position(x, 0);
        x += width + TEST_BUTTON_GAP;
        button.set_background(TEST_BUTTON_COLOR);
        button.set_background_opacity(255);
        button.set_shadow_width(0);
        button.set_border(0, rgb(0xff, 0xff, 0xff));
        button.set_corner_radius(6);
        // Also the filling gets round corners.
        button.clip_corners(true);
        button.set_padding(0);

        let filling = button.panel();
        filling.remove_all_styles();
        filling.set_size(0, height);
        filling.align(ffi::LV_ALIGN_LEFT_MID as _, 0, 0);
        filling.set_background_opacity(0);
        filling.never_scroll();

        let label = button.label();
        label.set_text(tr(name));
        label.set_font(look::note_font());
        label.set_text_color(look::TEXT);
        label.center(0, 0);
        TestButton { button, filling, label }
    }));
}

/// Show the test that the dial is on, and how far a running one is.
fn update(milliseconds: u32) {
    let running = RUNNING.get();
    let phase = running.map(|(_, phase, _)| phase);
    let mut shown = SHOWN.get();
    shown.blink_ms = shown.blink_ms.wrapping_add(milliseconds);
    if shown.phase == phase {
        shown.phase_ms = shown.phase_ms.wrapping_add(milliseconds);
    } else {
        (shown.phase, shown.phase_ms) = (phase, 0);
    }
    SHOWN.set(shown);

    let chosen = IS_CHOOSING_TEST.load(Relaxed).then(|| CHOSEN_TEST.load(Relaxed));
    let width = TEST_BUTTON.0;
    for (i, TestButton { button, filling, label }) in BUTTONS.get().into_iter().enumerate() {
        let is_chosen = chosen == Some(i);
        label.set_text_color(rgb(0xff, 0xff, 0xff));
        button.set_background(if is_chosen { rgb(0, 0xa0, 0) } else { TEST_BUTTON_COLOR });
        button.set_border_width(if is_chosen { 2 } else { 0 });

        let (color, opacity, filled) = match running.filter(|&(test, ..)| test == i) {
            None => (TEST_BUTTON_COLOR, 0, 0),
            // Blink, as setting up the sound can take a while.
            Some((_, Phase::Preparing, _)) => {
                let is_bright = shown.blink_ms / 250 % 2 == 0;
                (rgb(0xff, 0xff, 0xff), if is_bright { ffi::LV_OPA_40 } else { ffi::LV_OPA_20 } as u8, width)
            }
            Some((_, phase, length)) => {
                let color = if phase == Phase::Recording { rgb(0xff, 0x20, 0x20) } else { rgb(0, 0xc0, 0) };
                let part = match length {
                    0 => width,
                    _ => (width as u64 * u64::from(shown.phase_ms.min(length)) / u64::from(length)) as i32,
                };
                (color, 255, part)
            }
        };
        filling.set_width(filled);
        filling.set_background(color);
        filling.set_background_opacity(opacity);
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
    SHOWN.update(|shown| shown.blink_ms = 0);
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
