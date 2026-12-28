//! What the video comes from, and switching to it.
//!
//! A recording or a live stream has to end before the source can change. The
//! recorder then calls us back, see `wait_for_recorder`.

use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::app::{self, save_setting, set_setting, setting};
use super::look;
use super::menu::Page;
use super::widgets::{self, Choice, Rows};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Grid, Object, LAST};
use crate::scan;
use crate::shared::Shared;

const HAS_BUILT_IN_ANALOG: bool = !cfg!(feature = "goggle");
/// The G2 can also use an expansion module.
const HAS_TWO_MODULES: bool = cfg!(feature = "goggle2");

/// Finds out by itself what is received. Only with a built-in analog receiver.
const AUTO_ROW: usize = 0;
const HDZERO_ROW: usize = HAS_BUILT_IN_ANALOG as usize;
const ANALOG_ROW: usize = HDZERO_ROW + 1;
const HDMI_ROW: usize = HDZERO_ROW + 2;
const AV_ROW: usize = HDZERO_ROW + 3;
const BANDWIDTH_ROW: usize = HDZERO_ROW + 4;
/// Only if there are two.
const MODULE_ROW: usize = HDZERO_ROW + 5;
const RATIO_ROW: usize = HDZERO_ROW + 5 + HAS_TWO_MODULES as usize;
/// Only for the self-test. Without that, it is the row to go back.
const PATTERN_ROW: usize = RATIO_ROW + 1;
const NOTE_ROW: usize = PATTERN_ROW + 2;

pub static PAGE: Page = Page { enter, leave, click, ..Page::new("Source", &ROWS, create) };
static ROWS: Rows = Rows::new(0);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 106, 106, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 40, 40, 40, LAST] }
} else {
    Grid {
        columns: &[160, 160, 160, 160, 160, 160, LAST],
        rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST],
    }
};

static BANDWIDTH: Choice = Choice::new();
static MODULE: Choice = Choice::new();
static RATIO: Choice = Choice::new();
static IS_OPEN: AtomicBool = AtomicBool::new(false);
/// What the display shows for the self-test, one of `PATTERNS`.
static PATTERN: AtomicU8 = AtomicU8::new(0);
const PATTERNS: [&str; 6] = ["Normal", "Color Bar", "Grid", "All Black", "All White", "Boot logo"];

#[derive(Clone, Copy)]
struct Labels {
    auto: Object,
    hdzero: Object,
    analog: Object,
    hdmi: Object,
    av: Object,
    pattern: Object,
}
static LABELS: Shared<Labels> = Shared::new(Labels {
    auto: Object::NONE,
    hdzero: Object::NONE,
    analog: Object::NONE,
    hdmi: Object::NONE,
    av: Object::NONE,
    pattern: Object::NONE,
});

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Source"));
    let content = widgets::content(section, &GRID, &ROWS);
    let label = |text: &str, row: usize| widgets::label(content, text, 1, row as _, 3);
    let input = tr("In");
    let auto = if HAS_BUILT_IN_ANALOG { label(tr("Auto"), AUTO_ROW) } else { Object::NONE };
    let hdzero = label("HDZero", HDZERO_ROW);
    let analog = label(tr("Analog"), ANALOG_ROW);
    let hdmi = label(&format!("HDMI {input}"), HDMI_ROW);
    let av = label(&format!("AV {input}"), AV_ROW);

    // With "Auto", everything looks for both, so nobody has to know what the
    // transmitter uses. It takes longer.
    let bandwidths = [tr("Wide"), tr("Narrow"), tr("Auto")];
    BANDWIDTH.create(content, tr("HDZero BW"), &bandwidths, BANDWIDTH_ROW as _);
    BANDWIDTH.select(setting!(source.hdzero_bw) as _);
    if !HAS_BUILT_IN_ANALOG && !setting!(source.analog_auto) {
        // Older firmware let the pilot choose between NTSC and PAL.
        save_setting!(source.analog_auto = true);
    }
    if HAS_TWO_MODULES {
        MODULE.create(content, tr("Analog Module"), &[tr("Built-in"), tr("Expansion")], MODULE_ROW as _);
        MODULE.select(setting!(source.analog_module) as _);
    }
    RATIO.create(content, tr("Analog Ratio"), &[tr("4:3"), tr("16:9")], RATIO_ROW as _);
    RATIO.select(setting!(source.analog_ratio) as _);

    let has_patterns = setting!(storage.selftest);
    let pattern = if has_patterns { label("Display Pattern: Normal", PATTERN_ROW) } else { Object::NONE };
    let back_row = PATTERN_ROW + usize::from(has_patterns);
    label(&format!("< {}", tr("Back")), back_row);
    ROWS.set_count(back_row + 1);
    if !look::IS_SMALL {
        let note = label(tr("Analog input requires Expansion Module"), NOTE_ROW);
        note.set_font(look::note_font());
    }
    LABELS.set(Labels { auto, hdzero, analog, hdmi, av, pattern });
    page
}

/// `PROTOCOL_*`, by what is shown now.
fn is_analog() -> bool {
    app::source() == ffi::SOURCE_AV_MODULE
}

/// Text that the C side keeps in a buffer of its own.
///
/// # Safety
/// It must be a C string.
unsafe fn owned(text: *const c_char) -> String {
    // SAFETY: promised by the caller.
    unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
}

/// Like "A1".
pub fn analog_channel() -> String {
    channel_name(false, false, setting!(source.analog_channel))
}

/// Channels count from 1.
pub fn channel_name(is_hdzero: bool, is_low_band: bool, channel: u8) -> String {
    // SAFETY: LVGL's mutex is held, which also protects the buffer.
    unsafe { owned(ffi::channel2str(is_hdzero.into(), is_low_band.into(), channel)) }
}

/// Also what the channel can be used for, like "R1/Dual".
pub fn tagged_channel(is_analog: bool) -> String {
    let (protocol, channel) = if is_analog {
        (ffi::PROTOCOL_ANALOG, setting!(source.analog_channel))
    } else {
        (ffi::PROTOCOL_HDZ, (setting!(scan.channel) & 0x7f) as u8)
    };
    // SAFETY: as above.
    unsafe { owned(ffi::channel2str_tagged(protocol as _, channel)) }
}

/// A channel that does not exist becomes the first one.
fn hdzero_channel() -> String {
    let channel = setting!(scan.channel) & 0x7f;
    if setting!(source.hdzero_band) != ffi::SETTING_SOURCES_HDZERO_BAND_RACEBAND {
        if channel > 8 {
            set_setting!(scan.channel = 1);
        }
        return format!("L{channel}");
    }
    match channel {
        0..=8 => format!("R{channel}"),
        9..=12 => format!("F{}", (channel - 8) * 2),
        _ => {
            set_setting!(scan.channel = 1);
            "R1".to_string()
        }
    }
}

/// Called again and again, to show what the inputs receive.
#[no_mangle]
extern "C" fn source_status_timer() {
    if !IS_OPEN.load(Relaxed) {
        return;
    }
    let state = |is_there: u8| match is_there {
        0 => format!("#C0C0C0 {}#", tr("No signal")),
        _ => format!("#00FF00 {}#", tr("Signal detected")),
    };
    // SAFETY: plain numbers.
    let sources = unsafe { (&raw const ffi::g_source_info).read_volatile() };
    let labels = LABELS.get();
    labels.hdzero.set_text(&format!("HDZero: {}", hdzero_channel()));
    let analog = if !HAS_BUILT_IN_ANALOG {
        state(sources.av_bay_status)
    } else if HAS_TWO_MODULES && setting!(source.analog_module) != ffi::SETTING_SOURCES_ANALOG_MODULE_INTERNAL {
        tr("Expansion Module").to_string()
    } else {
        analog_channel()
    };
    labels.analog.set_text(&format!("{}: {analog}", tr("Analog")));
    if HAS_BUILT_IN_ANALOG {
        labels.auto.set_text(&format!("{}: {}", tr("Auto"), tagged_channel(is_analog())));
    }
    labels.hdmi.set_text(&format!("HDMI {}: {}", tr("In"), state(sources.hdmi_in_status)));
    labels.av.set_text(&format!("AV {}: {}", tr("In"), state(sources.av_in_status)));
    if setting!(storage.selftest) {
        let pattern = PATTERNS[usize::from(PATTERN.load(Relaxed))];
        labels.pattern.set_text(&format!("Display Pattern: {pattern}"));
    }
}

/// What can wait for the recorder.
#[derive(Clone, Copy)]
enum Change {
    HdZero,
    Hdmi,
    AvIn,
    Analog,
    Auto,
    Toggle,
    Cycle,
}
const CHANGES: [(Change, fn()); 7] = [
    (Change::HdZero, select_hdzero),
    (Change::Hdmi, select_hdmi),
    (Change::AvIn, select_av_in),
    (Change::Analog, select_analog),
    (Change::Auto, select_auto),
    (Change::Toggle, toggle),
    (Change::Cycle, cycle),
];

/// True if it has to end something first. It does this change afterwards.
fn wait_for_recorder(change: Change) -> bool {
    unsafe extern "C" fn resume(change: usize) {
        if let Some((_, run)) = CHANGES.get(change) {
            run();
        }
    }
    // SAFETY: the recorder calls it with LVGL's mutex.
    unsafe { ffi::dvr_defer_transition(Some(resume), change as usize) }
}

/// The pilot wants this one, so do not look for another with the next click.
fn stop_auto() {
    if HAS_BUILT_IN_ANALOG && setting!(source.auto_protocol_detect) {
        save_setting!(source.auto_protocol_detect = false);
    }
}

fn set_progress(start: i32) {
    // SAFETY: a plain number.
    unsafe { (&raw mut ffi::progress_bar.start).write_volatile(start) };
}

/// The video is there, now the sound.
fn show(source: ffi::source_t) {
    app::go_to(ffi::APP_STATE_VIDEO);
    // SAFETY: a plain number, and LVGL's mutex is held.
    unsafe { (&raw mut ffi::g_source_info.source).write_volatile(source) };
}

fn start_sound() {
    let source = setting!(record.audio_source) as _;
    // SAFETY: LVGL's mutex is held.
    unsafe {
        ffi::dvr_select_audio_source(source);
        ffi::dvr_enable_line_out(true);
    }
}

// SAFETY, for these: LVGL's mutex is held.

fn select_hdzero() {
    if wait_for_recorder(Change::HdZero) {
        return;
    }
    stop_auto();
    set_progress(1);
    // If the transmitter uses the other bandwidth, `scan.rs` finds that out
    // within seconds. To look for it here would always take longer.
    unsafe { ffi::app_switch_to_hdzero(true) };
    show(ffi::SOURCE_HDZERO);
    start_sound();
    end_switch();
}

fn select_hdmi() {
    if wait_for_recorder(Change::Hdmi) {
        return;
    }
    stop_auto();
    unsafe {
        if (&raw const ffi::g_source_info.hdmi_in_status).read_volatile() != 0 {
            ffi::app_switch_to_hdmi_in();
        }
    }
    end_switch();
}

fn select_av_in() {
    if wait_for_recorder(Change::AvIn) {
        return;
    }
    stop_auto();
    unsafe { ffi::app_switch_to_analog(true) };
    show(ffi::SOURCE_AV_IN);
    start_sound();
    end_switch();
}

fn select_analog() {
    if wait_for_recorder(Change::Analog) {
        return;
    }
    stop_auto();
    unsafe { ffi::app_switch_to_analog(false) };
    show(ffi::SOURCE_AV_MODULE);
    start_sound();
    end_switch();
}

/// Look for both HDZero and analog on the current channel, and show what is
/// there, or else HDZero. From then on, a click of the dial does the same with
/// the next channel.
fn select_auto() {
    if !HAS_BUILT_IN_ANALOG || wait_for_recorder(Change::Auto) {
        return;
    }
    save_setting!(source.auto_protocol_detect = true);
    if HAS_TWO_MODULES {
        // Both use the same input.
        unsafe { ffi::Analog_Module_Power(false) };
    }

    super::status_bar::show_detecting(true);
    // To look for the bandwidth as well takes longer, so the bar is slower.
    let is_slow = setting!(source.hdzero_bw) == ffi::SETTING_SOURCES_HDZERO_BW_BOTH;
    unsafe { (&raw mut ffi::progress_bar.step).write_volatile(if is_slow { 23 } else { 0 }) };
    set_progress(1);
    app::draw();

    unsafe {
        ffi::HDZero_open(ffi::hdzero_effective_bw().into());
        if let Some(init) = (&raw const ffi::rtc6715.init).read() {
            init(true, false);
        }
        ffi::scan_core_notify_analog_powered_on();
    }
    let was_analog = is_analog();
    let entry = if was_analog {
        scan::with_analog((i32::from(setting!(source.analog_channel)) - 1) as i8)
    } else {
        let channel = setting!(scan.channel).wrapping_sub(1) & 0x7f;
        scan::with_hdzero(setting!(source.hdzero_band) as i8, channel as i8)
    };
    // Only with the bandwidth that it has now, as another takes two seconds.
    // `scan.rs` looks for that later.
    let found = entry.map_or(ffi::PROTOCOL_NONE, |entry| unsafe { ffi::scan_probe_both(entry) }.protocol);

    if found == ffi::PROTOCOL_ANALOG {
        if let Some(channel) = entry.and_then(|entry| u8::try_from(entry.analog_channel).ok()) {
            if setting!(source.analog_channel) != channel + 1 {
                save_setting!(source.analog_channel = channel + 1);
            }
        }
        unsafe { ffi::app_switch_to_analog(false) };
        show(ffi::SOURCE_AV_MODULE);
        // For HDZero, `app_switch_to_hdzero` does it.
        set_progress(0);
    } else {
        if found == ffi::PROTOCOL_HDZ && was_analog {
            if let Some(channel) = entry.and_then(|entry| u8::try_from(entry.hdz_channel).ok()) {
                let channel = i32::from(channel) + 1;
                if setting!(scan.channel) != channel {
                    save_setting!(scan.channel = channel);
                }
            }
        }
        unsafe { ffi::app_switch_to_hdzero(true) };
        show(ffi::SOURCE_HDZERO);
    }
    start_sound();
    super::status_bar::show_detecting(false);
}

/// Also what the scan at the start uses.
#[cfg(not(feature = "goggle"))]
#[no_mangle]
extern "C" fn page_source_select_auto_detect() {
    select_auto();
}

/// When a source was selected the last time.
static LAST_SWITCH: Mutex<Option<Instant>> = Mutex::new(None);
const SETTLE: Duration = Duration::from_millis(500);

fn end_switch() {
    *LAST_SWITCH.lock().unwrap() = Some(Instant::now());
}

/// A switch takes seconds. What the pilot presses meanwhile arrives all at once
/// afterwards, faster than any human can. To do all of that would switch again
/// and again, which can freeze the video hardware, so it is dropped.
#[no_mangle]
extern "C" fn source_switch_settling() -> bool {
    LAST_SWITCH.lock().unwrap().is_some_and(|switch| switch.elapsed() < SETTLE)
}

/// Between HDZero and analog.
fn toggle() {
    if source_switch_settling() || wait_for_recorder(Change::Toggle) {
        return;
    }
    unsafe { ffi::beep_dur(ffi::BEEP_SHORT as _) };
    match app::source() {
        ffi::SOURCE_HDZERO => select_analog(),
        _ => select_hdzero(),
    }
    release_module();
}

/// Through all of them. HDMI only if there is something.
fn cycle() {
    if source_switch_settling() || wait_for_recorder(Change::Cycle) {
        return;
    }
    unsafe { ffi::beep_dur(ffi::BEEP_SHORT as _) };
    let has_hdmi = unsafe { (&raw const ffi::g_source_info.hdmi_in_status).read_volatile() } != 0;
    match app::source() {
        ffi::SOURCE_HDZERO if has_hdmi => select_hdmi(),
        ffi::SOURCE_HDZERO | ffi::SOURCE_HDMI_IN => select_av_in(),
        ffi::SOURCE_AV_IN => select_analog(),
        _ => select_hdzero(),
    }
    release_module();
}

/// Turns the analog module off if nothing uses it.
fn release_module() {
    unsafe { ffi::Analog_Module_Power(false) };
}

#[no_mangle]
pub extern "C" fn source_toggle() {
    toggle();
}

#[no_mangle]
pub extern "C" fn source_cycle() {
    cycle();
}

fn click(row: usize) {
    unsafe extern "C" fn resume(row: usize) {
        click(row);
    }
    let changes_source = (0..=AV_ROW).contains(&row);
    if changes_source && unsafe { ffi::dvr_defer_transition(Some(resume), row) } {
        return;
    }
    match row {
        HDZERO_ROW => select_hdzero(),
        ANALOG_ROW => select_analog(),
        HDMI_ROW => select_hdmi(),
        AV_ROW => select_av_in(),
        BANDWIDTH_ROW => {
            save_setting!(source.hdzero_bw = BANDWIDTH.select_next() as _);
            if setting!(source.hdzero_bw) == ffi::SETTING_SOURCES_HDZERO_BW_BOTH {
                // Start with what is used now, so that the picture stays.
                unsafe {
                    let is_narrow = (&raw const ffi::g_hw_stat.hdz_bw).read_volatile() != 0;
                    (&raw mut ffi::g_hdz_detected_bw).write_volatile(is_narrow.into());
                }
            }
        }
        MODULE_ROW if HAS_TWO_MODULES => save_setting!(source.analog_module = MODULE.select_next() as _),
        RATIO_ROW => save_setting!(source.analog_ratio = RATIO.select_next() as _),
        PATTERN_ROW if setting!(storage.selftest) => {
            let pattern = PATTERN.load(Relaxed);
            set_pattern(pattern);
            PATTERN.store((pattern + 1) % PATTERNS.len() as u8, Relaxed);
        }
        _ if HAS_BUILT_IN_ANALOG && row == AUTO_ROW => select_auto(),
        _ => {}
    }
    release_module();
}

/// 0 shows the picture again.
fn set_pattern(pattern: u8) {
    unsafe {
        if let Some(set) = (&raw const ffi::screen.pattern).read() {
            set(pattern != 0, pattern.wrapping_sub(1), 4);
        }
    }
}

fn enter() {
    IS_OPEN.store(true, Relaxed);
}

fn leave() {
    if PATTERN.load(Relaxed) != 0 && setting!(storage.selftest) {
        unsafe {
            if let Some(set) = (&raw const ffi::screen.pattern).read() {
                set(false, 0, 4);
            }
        }
        PATTERN.store(0, Relaxed);
    }
    IS_OPEN.store(false, Relaxed);
}
