//! What the video comes from, and switching to it.
//!
//! A recording or a live stream has to end before the source can change. The
//! recorder then calls us back, see `wait_for_recorder`.

use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::app::{self, save_setting, set_setting, setting};
use super::look::{self, px};
use super::menu::Page;
use super::widgets::{self, Choice, Rows};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::Object;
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

pub static PAGE: Page = Page {
    fact: super::status_bar::source_text,
    fact_name: "Watching",
    enter,
    leave,
    click,
    ..Page::new("Source", &ROWS, create)
};
static ROWS: Rows = Rows::new(0);

static BANDWIDTH: Choice = Choice::new();
static MODULE: Choice = Choice::new();
static RATIO: Choice = Choice::new();
static IS_OPEN: AtomicBool = AtomicBool::new(false);
/// What the display shows for the self-test, one of `PATTERNS`.
static PATTERN: AtomicU8 = AtomicU8::new(0);
const PATTERNS: [&str; 6] = ["Normal", "Color Bar", "Grid", "All Black", "All White", "Boot logo"];

/// One of the sources.
#[derive(Clone, Copy)]
struct Tile {
    card: Object,
    /// Large, for those with channels.
    channel: Object,
    signal: Object,
    /// Whether it is being watched.
    state: Object,
}
const NO_TILE: Tile = Tile { card: Object::NONE, channel: Object::NONE, signal: Object::NONE, state: Object::NONE };
/// In the order of the rows.
static TILES: Shared<[Tile; AV_ROW + 1]> = Shared::new([NO_TILE; AV_ROW + 1]);
static PATTERN_LABEL: Shared<Object> = Shared::new(Object::NONE);

const TILE_HEIGHT: i32 = px(340);

impl Tile {
    fn create(content: Object, row: usize, name: &str) -> Self {
        const COUNT: i32 = AV_ROW as i32 + 1;
        const WIDTH: i32 = (look::WIDTH - (COUNT - 1) * look::GAP) / COUNT;
        const PADDING: (i32, i32) = (px(28), px(30));
        let card = widgets::card(content, (row as i32 * (WIDTH + look::GAP), 0), (WIDTH, TILE_HEIGHT));
        card.set_border(0, look::WHITE);
        ROWS.add(row, card);
        let text = |font, color| {
            let label = widgets::card_text(card, "", font, color);
            label.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
            label.set_width(WIDTH - 2 * PADDING.0);
            label
        };
        let title = text(look::list(), look::WHITE);
        title.set_text(name);
        title.set_position(PADDING.0, PADDING.1);
        let channel = text(look::title(), look::WHITE);
        channel.set_position(PADDING.0, px(136));
        let signal = text(look::small_bold(), look::LIGHT);
        let state = text(look::small_bold(), look::WHITE);
        state.align(ffi::LV_ALIGN_BOTTOM_LEFT as _, PADDING.0, -px(26));
        Self { card, channel, signal, state }
    }

    /// After `show_signal`, which it makes room for.
    fn show(self, row: usize, is_watched: bool) {
        let width = if is_watched { px(4) } else { 0 };
        self.card.set_border_width(width);
        // The outline moves nothing.
        self.card.set_padding(-width);
        let text = match is_watched {
            true => tr("Watching now"),
            false if ROWS.is_marked() && ROWS.current() == row => tr("Press to watch"),
            false => "",
        };
        self.state.say(text);
        let bottom = if text.is_empty() { 26 } else { 68 };
        self.signal.align(ffi::LV_ALIGN_BOTTOM_LEFT as _, px(28), -px(bottom));
    }

    fn show_signal(self, is_there: bool) {
        self.signal.say(tr(if is_there { "Signal detected" } else { "No signal" }));
        self.signal.set_text_color(if is_there { look::GOOD } else { look::LIGHT });
        self.card.child(0).set_text_color(if is_there { look::WHITE } else { look::LIGHT });
    }
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Source"));
    let input = tr("In");
    let (hdmi, av) = (format!("HDMI {input}"), format!("AV {input}"));
    TILES.set(std::array::from_fn(|row| {
        let name = match row {
            HDZERO_ROW => "HDZero",
            ANALOG_ROW => tr("Analog"),
            HDMI_ROW => &hdmi,
            AV_ROW => &av,
            _ => tr("Auto"),
        };
        Tile::create(content, row, name)
    }));
    // Without the self-test, there is one row less.
    let has_patterns = setting!(storage.selftest);
    let back_row = PATTERN_ROW + usize::from(has_patterns);
    ROWS.set_count(back_row + 1);
    ROWS.create_below(content, BANDWIDTH_ROW, TILE_HEIGHT + px(28), back_row + 1 - BANDWIDTH_ROW, 0);

    // With "Auto", everything looks for both, so nobody has to know what the
    // transmitter uses. It takes longer.
    let bandwidths = [tr("Wide"), tr("Narrow"), tr("Auto")];
    BANDWIDTH.create(&ROWS, tr("HDZero BW"), &bandwidths, BANDWIDTH_ROW);
    BANDWIDTH.select(setting!(source.hdzero_bw) as _);
    if !HAS_BUILT_IN_ANALOG && !setting!(source.analog_auto) {
        // Older firmware let the pilot choose between NTSC and PAL.
        save_setting!(source.analog_auto = true);
    }
    if HAS_TWO_MODULES {
        MODULE.create(&ROWS, tr("Analog Module"), &[tr("Built-in"), tr("Expansion")], MODULE_ROW);
        MODULE.select(setting!(source.analog_module) as _);
    }
    RATIO.create(&ROWS, tr("Analog Ratio"), &[tr("4:3"), tr("16:9")], RATIO_ROW);
    RATIO.select(setting!(source.analog_ratio) as _);

    if has_patterns {
        PATTERN_LABEL.set(ROWS.text_with_value(PATTERN_ROW, "Display Pattern", PATTERNS[0]));
    }
    ROWS.back(back_row);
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
    // SAFETY: plain numbers.
    let sources = unsafe { (&raw const ffi::g_source_info).read_volatile() };
    let tiles = TILES.get();
    let is_auto = HAS_BUILT_IN_ANALOG && setting!(source.auto_protocol_detect);
    let watched = match app::source() {
        ffi::SOURCE_HDMI_IN => HDMI_ROW,
        ffi::SOURCE_AV_IN => AV_ROW,
        _ if is_auto => AUTO_ROW,
        ffi::SOURCE_HDZERO => HDZERO_ROW,
        _ => ANALOG_ROW,
    };
    for (row, tile) in tiles.into_iter().enumerate() {
        tile.show(row, row == watched);
    }

    tiles[HDZERO_ROW].channel.say(&hdzero_channel());
    if !HAS_BUILT_IN_ANALOG {
        tiles[ANALOG_ROW].show_signal(sources.av_bay_status != 0);
    } else if HAS_TWO_MODULES && setting!(source.analog_module) != ffi::SETTING_SOURCES_ANALOG_MODULE_INTERNAL {
        tiles[ANALOG_ROW].channel.say("");
        tiles[ANALOG_ROW].signal.say(tr("Expansion Module"));
    } else {
        tiles[ANALOG_ROW].channel.say(&analog_channel());
        tiles[ANALOG_ROW].signal.say("");
    }
    if HAS_BUILT_IN_ANALOG {
        // What the channel can be used for goes below its name.
        let channel = tagged_channel(is_analog());
        let (name, use_for) = channel.split_once('/').unwrap_or((&channel, ""));
        tiles[AUTO_ROW].channel.say(name);
        tiles[AUTO_ROW].signal.say(use_for);
    }
    tiles[HDMI_ROW].show_signal(sources.hdmi_in_status != 0);
    tiles[AV_ROW].show_signal(sources.av_in_status != 0);
    PATTERN_LABEL.get().say(PATTERNS[usize::from(PATTERN.load(Relaxed))]);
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
