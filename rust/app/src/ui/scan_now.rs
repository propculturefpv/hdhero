//! Looks for transmitters on all channels, and lists what it finds.
//!
//! First the pilot picks what to look for, then the scan runs, and then the dial
//! chooses one of the results. A scan keeps the whole menu waiting.

use std::cmp::Reverse;
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

use super::app::{self, save_setting, setting};
use super::look::{self, px};
use super::menu::{self, Page};
use super::source::channel_name;
use super::style;
use super::widgets::{self, Rows};
use crate::ffi::{self, g_autoscan_exit};
use crate::language::tr;
use crate::log::info;
use crate::lvgl::{Object, CHOSEN, DIAL, MAIN, OFF};
use crate::scan::scan_freq_table;
use crate::shared::Shared;

pub static PAGE: Page =
    Page { fact, enter, leave, reopened: Some(reopened), turn, click, back, ..Page::new("Scan Now", &ROWS, create) };
/// It marks the buttons and the results in its own way.
static ROWS: Rows = Rows::new(0);

/// `scan_mode_t`: what to look for.
#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
enum Mode {
    HdZero,
    #[cfg(not(feature = "goggle"))]
    Analog,
    #[cfg(not(feature = "goggle"))]
    Auto,
}

/// The first goggles have no analog receiver of their own. So there is only one
/// thing to do, and the page does that when it is opened.
#[cfg(feature = "goggle")]
const MODES: [(Mode, &str); 1] = [(Mode::HdZero, "Rescan")];
#[cfg(not(feature = "goggle"))]
const MODES: [(Mode, &str); 3] = [(Mode::HdZero, "HDZero"), (Mode::Analog, "Analog"), (Mode::Auto, "Auto")];
const HAS_ONE_MODE: bool = MODES.len() == 1;
/// The button after those of the modes shows the last results again.
const LAST_SCAN: usize = MODES.len();

impl Mode {
    #[cfg(not(feature = "goggle"))]
    fn has_analog(self) -> bool {
        self != Self::HdZero
    }

    fn has_hdzero(self) -> bool {
        #[cfg(not(feature = "goggle"))]
        if self == Self::Analog {
            return false;
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Channel {
    /// The band is 0 for race and 1 for low, and the bandwidth is 0 for wide and 1
    /// for narrow.
    HdZero { band: u8, channel: u8, bandwidth: u8 },
    #[cfg_attr(feature = "goggle", allow(dead_code))]
    Analog(u8),
}

#[derive(Clone, Copy)]
struct Found {
    mhz: u16,
    channel: Channel,
    /// In percent.
    strength: u8,
}

/// What the next scan looks for, and what the last one did.
static MODE: Shared<Mode> = Shared::new(Mode::HdZero);
static RESULTS_MODE: Shared<Mode> = Shared::new(Mode::HdZero);
/// The strongest first.
static RESULTS: Mutex<Vec<Found>> = Mutex::new(Vec::new());
/// The dial goes through the results, not through the buttons.
static IS_IN_RESULTS: AtomicBool = AtomicBool::new(false);
static SELECTED_RESULT: AtomicUsize = AtomicUsize::new(0);
static SELECTED_BUTTON: AtomicUsize = AtomicUsize::new(0);
/// The pilot is on the page. Otherwise no button is marked.
static IS_FOCUSED: AtomicBool = AtomicBool::new(false);
/// The receiver still has the bandwidth of the first result, so going to one of
/// them is quick.
static IS_RECEIVER_READY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct Parts {
    /// Of the modes, and the last scan.
    buttons: [Object; LAST_SCAN + 1],
    names: [Object; LAST_SCAN + 1],
    results: Object,
    bar: Object,
    /// What happens or can be done now.
    state: Object,
    note: Object,
}

static PARTS: Shared<Parts> = Shared::new(Parts {
    buttons: [Object::NONE; LAST_SCAN + 1],
    names: [Object::NONE; LAST_SCAN + 1],
    results: Object::NONE,
    bar: Object::NONE,
    state: Object::NONE,
    note: Object::NONE,
});

/// Buttons, and results in each row.
const COLUMNS: usize = 4;
const TILE_WIDTH: i32 = (look::WIDTH - (COLUMNS as i32 - 1) * look::GAP) / COLUMNS as i32;
const BUTTON_HEIGHT: i32 = px(116);
/// One row of results, or two lower ones closer to the buttons.
const ONE_ROW: (i32, i32) = (px(188), px(300));
const TWO_ROWS: (i32, i32) = (px(140), px(236));
const RESULTS_HEIGHT: i32 = px(640);

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Scan Now"));
    if !HAS_ONE_MODE {
        let first = usize::from(setting!(source.scan_mode_initial));
        MODE.set(MODES.get(first).unwrap_or(&MODES[0]).0);
    }
    let mut parts = PARTS.get();
    let names = MODES.iter().map(|&(_, name)| name).chain(["Last scan"]);
    for (i, name) in names.enumerate() {
        let x = i as i32 * (TILE_WIDTH + look::GAP);
        parts.buttons[i] = widgets::card(content, (x, 0), (TILE_WIDTH, BUTTON_HEIGHT));
        parts.names[i] = widgets::option_text(parts.buttons[i], tr(name), look::list(), &style::CHOSEN_LIST);
        parts.names[i].center(0, px(4));
    }

    parts.results = content.area();
    parts.results.set_size(look::WIDTH, RESULTS_HEIGHT);
    parts.bar = widgets::progress_bar(content, (look::WIDTH, px(24)));
    parts.bar.set_position(0, px(320));
    parts.bar.show(false);

    parts.note = widgets::note(content, " ");
    parts.state = widgets::text(content, "", look::list_bold(), look::WHITE);
    PARTS.set(parts);
    show_state("Scan Ready");
    mark_button();
    show_parts();
    page
}

fn usual_note() -> &'static str {
    tr(if IS_IN_RESULTS.load(Relaxed) {
        "Turn the dial to choose. Press to watch."
    } else if HAS_ONE_MODE {
        "Dial to pick, press Enter to select"
    } else {
        "Dial to pick mode, press Enter to scan"
    })
}

/// Only while the pilot is on the page.
fn mark_button() {
    let Parts { buttons, names, .. } = PARTS.get();
    let is_on_buttons = IS_FOCUSED.load(Relaxed) && !IS_IN_RESULTS.load(Relaxed);
    for (i, (button, name)) in buttons.into_iter().zip(names).enumerate() {
        name.set_state(CHOSEN, !HAS_ONE_MODE && MODES.get(i).is_some_and(|&(mode, _)| mode == MODE.get()));
        button.set_state_of_all(DIAL, is_on_buttons && i == SELECTED_BUTTON.load(Relaxed));
    }
}

/// The results stay there while the pilot picks a mode.
fn show_parts() {
    let Parts { buttons, results, .. } = PARTS.get();
    let has_results = has_results();
    results.show(has_results || IS_IN_RESULTS.load(Relaxed));
    buttons[LAST_SCAN].set_state_of_all(OFF, !has_results);
    if HAS_ONE_MODE {
        // Without results there is nothing to pick.
        buttons[0].set_state_of_all(OFF, !has_results);
    }
}

/// At the bottom: the selected result or what happens, and what to do.
fn show_texts(state: &str) {
    let Parts { state: label, note, .. } = PARTS.get();
    label.set_text(state);
    note.set_text(expansion::note().unwrap_or_else(usual_note));
    label.set_position(0, look::CONTENT_HEIGHT - note.height_now() - px(62));
}

fn fact() -> String {
    match RESULTS.lock().unwrap().len() {
        0 => String::new(),
        count => format!("{count} {}", tr("found")),
    }
}

fn has_results() -> bool {
    !RESULTS.lock().unwrap().is_empty()
}

fn show_state(text: &str) {
    show_texts(tr(text));
}

// ------------------------------------------------------------------ the results

impl Found {
    fn channel(&self) -> String {
        match self.channel {
            Channel::HdZero { band, channel, .. } => channel_name(true, band == 1, channel + 1),
            Channel::Analog(channel) => channel_name(false, false, channel + 1),
        }
    }

    fn kind(&self) -> String {
        match self.channel {
            Channel::HdZero { bandwidth, .. } => {
                format!("HDZero, {}", tr(if bandwidth == 1 { "Narrow" } else { "Wide" }).to_lowercase())
            }
            Channel::Analog(_) => tr("Analog").to_owned(),
        }
    }

    /// From 1 to 4, and in a word.
    fn quality(&self) -> (i32, &'static str) {
        match self.strength {
            75.. => (4, "Strong"),
            50.. => (3, "Good"),
            25.. => (2, "Fair"),
            _ => (1, "Weak"),
        }
    }

    fn create_tile(&self, parent: Object, at: (i32, i32), height: i32) -> Object {
        const PADDING: (i32, i32) = (px(32), px(28));
        let tile = widgets::card(parent, at, (TILE_WIDTH, height));
        widgets::card_text(tile, &self.channel(), look::title(), look::WHITE)
            .set_position(PADDING.0, PADDING.1 - px(8));
        let (bars, quality) = self.quality();
        let quality = format!("{}, {}%", tr(quality), self.strength);
        for (text, color, y) in [(&self.kind(), look::WHITE, 38), (&quality, look::LIGHT, 0)] {
            let label = widgets::card_text(tile, text, look::small(), color);
            label.align(ffi::LV_ALIGN_BOTTOM_LEFT as _, PADDING.0, -PADDING.1 - px(y));
        }
        for i in 0..4 {
            let bar = tile.area();
            bar.set_size(px(14), px(14 + 12 * i));
            bar.align(ffi::LV_ALIGN_BOTTOM_RIGHT as _, -PADDING.0 - (3 - i) * px(21), -PADDING.1);
            let (style, on_dial) =
                if i < bars { (&style::FILLING, &style::FILLING_DIAL) } else { (&style::LINE, &style::LINE_DIAL) };
            bar.add_style(style, MAIN);
            bar.add_style(on_dial, DIAL);
        }
        tile
    }
}

/// The rows with the selected one, and whether the dial is on it.
fn show_results(is_marked: bool) {
    static TOP: AtomicUsize = AtomicUsize::new(0);
    let parent = PARTS.get().results;
    let results = RESULTS.lock().unwrap();
    let selected = SELECTED_RESULT.load(Relaxed);
    let ((y, height), rows) = if results.len() > COLUMNS { (TWO_ROWS, 2) } else { (ONE_ROW, 1) };
    let row = selected / COLUMNS;
    // Not further than needed.
    let top = TOP.load(Relaxed).clamp((row + 1).saturating_sub(rows), row);
    TOP.store(top, Relaxed);
    parent.delete_children();
    parent.set_y(y);
    for (i, found) in results.iter().enumerate().skip(top * COLUMNS).take(rows * COLUMNS) {
        let at = |place: usize, size: i32| place as i32 * (size + look::GAP);
        let tile = found.create_tile(parent, (at(i % COLUMNS, TILE_WIDTH), at(i / COLUMNS - top, height)), height);
        tile.set_state_of_all(DIAL, is_marked && i == selected);
    }
    if let Some(found) = results.get(selected).filter(|_| is_marked) {
        let kind = if matches!(found.channel, Channel::Analog(_)) { tr("Analog") } else { "HDZero" };
        show_texts(&format!("{kind} {}, {} MHz", found.channel(), found.mhz));
    }
}

/// Select the first one.
fn list_results() {
    SELECTED_RESULT.store(0, Relaxed);
    show_results(false);
}

/// One for each frequency: HDZero rather than analog, and otherwise the stronger.
fn add_result(results: &mut Vec<Found>, new: Found) {
    let is_hdzero = |found: &Found| matches!(found.channel, Channel::HdZero { .. });
    match results.iter_mut().find(|found| found.mhz == new.mhz) {
        Some(old) if (is_hdzero(&new), new.strength) > (is_hdzero(old), old.strength) => *old = new,
        Some(_) => {}
        None => results.push(new),
    }
}

// --------------------------------------------------------------------- the scan

/// The bar during a scan.
struct Steps {
    done: i32,
}

impl Steps {
    fn start(count: usize) -> Self {
        let Parts { bar, results, .. } = PARTS.get();
        results.show(false);
        bar.show(true);
        show_texts(&format!("{}...", tr("Scanning")));
        menu::show_frame();
        bar.set_bar_range(0, count as _);
        bar.set_value(0);
        app::draw();
        Self { done: 0 }
    }

    fn next(&mut self) {
        self.done += 1;
        PARTS.get().bar.set_value(self.done);
        app::draw();
    }
}

fn bandwidths() -> Vec<u8> {
    let mut all = [0; 2];
    // SAFETY: it writes up to two.
    let count = unsafe { ffi::scan_hdz_bw_list(all.as_mut_ptr()) };
    all[..count as usize].to_vec()
}

fn open_hdzero(bandwidth: u8) {
    // SAFETY: LVGL's mutex is held.
    unsafe { ffi::HDZero_open(bandwidth.into()) };
}

fn scan_hdzero(results: &mut Vec<Found>, bandwidths: &[u8], steps: &mut Steps) {
    for &bandwidth in bandwidths {
        open_hdzero(bandwidth);
        // For the receiver to settle.
        std::thread::sleep(Duration::from_millis(200));
        for entry in &scan_freq_table {
            if let Some((band, channel)) = entry.hdzero() {
                let (mut gain, mut is_valid) = (0, false);
                // SAFETY: the pointers are valid.
                unsafe { ffi::scan_probe_hdzero(band, channel, &mut gain, &mut is_valid) };
                if is_valid {
                    let strength = (u32::from(gain) * 100 / 60).min(100) as u8;
                    let channel = Channel::HdZero { band, channel, bandwidth };
                    add_result(results, Found { mhz: entry.freq_mhz, channel, strength });
                }
            }
            steps.next();
        }
    }
}

#[cfg(not(feature = "goggle"))]
mod analog {
    use super::*;

    pub fn power(on: bool) {
        // SAFETY: LVGL's mutex is held.
        if let Some(init) = unsafe { ffi::rtc6715.init } {
            unsafe { init(on, false) };
        }
    }

    fn strength(mv: u16) -> u8 {
        let (least, most) = (setting!(analog_rssi.calib_min), setting!(analog_rssi.calib_max));
        if most <= least {
            return 0;
        }
        let above = u32::from(mv.saturating_sub(least));
        (above * 100 / u32::from(most - least)).min(100) as u8
    }

    fn probe(mhz: u16, channel: u8) -> Option<Found> {
        let (mut mv, mut is_valid) = (0, false);
        // SAFETY: the pointers are valid.
        unsafe { ffi::scan_probe_analog(channel, &mut mv, &mut is_valid) };
        is_valid.then(|| Found { mhz, channel: Channel::Analog(channel), strength: strength(mv) })
    }

    fn start() {
        expansion::borrow_bay();
    }

    fn turn_on() {
        power(true);
        // SAFETY: only sets a flag.
        unsafe { ffi::scan_core_notify_analog_powered_on() };
    }

    /// All channels, also those that share a frequency.
    pub fn scan() -> Vec<Found> {
        start();
        let channels = &crate::scan::scan_analog_idx_to_mhz;
        let mut steps = Steps::start(channels.len());
        turn_on();
        let mut results = Vec::new();
        for (channel, &mhz) in channels.iter().enumerate() {
            results.extend(probe(mhz, channel as _));
            steps.next();
        }
        results
    }

    /// Both kinds.
    pub fn scan_both() -> Vec<Found> {
        start();
        turn_on();
        let bandwidths = bandwidths();
        let mut steps = Steps::start(scan_freq_table.len() * (bandwidths.len() + 1));
        let mut results = Vec::new();
        for entry in &scan_freq_table {
            if let Some(found) = entry.analog().and_then(|channel| probe(entry.freq_mhz, channel)) {
                add_result(&mut results, found);
            }
            steps.next();
        }
        scan_hdzero(&mut results, &bandwidths, &mut steps);
        results
    }
}

/// The expansion module and the receiver that is built in share one analog input,
/// and only the second one can scan. So a scan borrows the input: the setting
/// changes, but is not saved, and changes back when the pilot leaves. Only an analog
/// result that the pilot selects makes it stay.
#[cfg(feature = "goggle2")]
mod expansion {
    use super::*;
    use crate::ui::app::set_setting;

    static IS_BORROWED: AtomicBool = AtomicBool::new(false);
    /// What the pilot has to know about it.
    static NOTE: Shared<Option<&'static str>> = Shared::new(None);

    pub fn note() -> Option<&'static str> {
        NOTE.get().map(tr)
    }

    fn is_selected() -> bool {
        setting!(source.analog_module) == ffi::SETTING_SOURCES_ANALOG_MODULE_EXTERNAL
    }

    fn select(module: ffi::setting_sources_analog_module_t) {
        set_setting!(source.analog_module = module);
        // SAFETY: LVGL's mutex is held.
        unsafe { ffi::Analog_Module_Power(true) };
    }

    pub fn borrow_bay() {
        if is_selected() && !IS_BORROWED.swap(true, Relaxed) {
            select(ffi::SETTING_SOURCES_ANALOG_MODULE_INTERNAL);
            NOTE.set(Some("Scanning on the Built-in module. The Expansion module is off while this runs."));
        }
    }

    pub fn give_bay_back() {
        if IS_BORROWED.swap(false, Relaxed) {
            select(ffi::SETTING_SOURCES_ANALOG_MODULE_EXTERNAL);
            show_usual_note();
        }
    }

    /// An analog result was selected. Also from an older scan, when nothing is
    /// borrowed any more.
    pub fn keep_bay() {
        let is_borrowed = IS_BORROWED.swap(false, Relaxed);
        if !is_borrowed && !is_selected() {
            return;
        }
        if !is_borrowed {
            select(ffi::SETTING_SOURCES_ANALOG_MODULE_INTERNAL);
        }
        save_setting!(source.analog_module = setting!(source.analog_module));
        show_usual_note();
    }

    pub fn show_usual_note() {
        NOTE.set(None);
    }

    /// What it means to select an analog result.
    pub fn warn() {
        let has_analog = RESULTS.lock().unwrap().iter().any(|found| matches!(found.channel, Channel::Analog(_)));
        if has_analog && (IS_BORROWED.load(Relaxed) || is_selected()) {
            NOTE.set(Some(concat!(
                "Scanned on the Built-in module. Choosing a channel switches to it ",
                "and leaves the Expansion module off until you re-select it in ",
                "Source. Back out and nothing changes."
            )));
        }
    }
}

/// Only the second goggles have both.
#[cfg(not(feature = "goggle2"))]
mod expansion {
    pub fn note() -> Option<&'static str> {
        None
    }
    #[cfg(not(feature = "goggle"))]
    pub fn borrow_bay() {}
    pub fn give_bay_back() {}
    #[cfg(not(feature = "goggle"))]
    pub fn keep_bay() {}
    pub fn show_usual_note() {}
    pub fn warn() {}
}

fn turn_analog_off() {
    #[cfg(not(feature = "goggle"))]
    if MODE.get().has_analog() {
        analog::power(false);
    }
}

fn set_source(source: ffi::source_t) {
    // SAFETY: a plain number.
    unsafe { (&raw mut ffi::g_source_info.source).write_volatile(source) };
}

/// Look for what the pilot has picked, and go to the results if there are any.
fn scan() {
    let set_scanning = |is_scanning| {
        // SAFETY: a plain flag, for the thread that reads the buttons.
        unsafe { (&raw mut ffi::g_scanning).write_volatile(is_scanning) };
    };
    set_scanning(true);
    let mode = MODE.get();
    if mode == Mode::HdZero {
        set_source(ffi::SOURCE_HDZERO);
    }
    RESULTS.lock().unwrap().clear();
    let mut results = match mode {
        Mode::HdZero => {
            let bandwidths = bandwidths();
            let mut results = Vec::new();
            let mut steps = Steps::start(scan_freq_table.len() * bandwidths.len());
            scan_hdzero(&mut results, &bandwidths, &mut steps);
            results
        }
        #[cfg(not(feature = "goggle"))]
        Mode::Analog => analog::scan(),
        #[cfg(not(feature = "goggle"))]
        Mode::Auto => analog::scan_both(),
    };
    results.sort_by_key(|found| (Reverse(found.strength), found.mhz));
    let first = results.first().map(|found| found.channel);
    info!("the scan found {}", results.len());
    *RESULTS.lock().unwrap() = results;
    list_results();
    PARTS.get().bar.show(false);
    if mode.has_hdzero() {
        prepare_receiver(first);
        IS_RECEIVER_READY.store(true, Relaxed);
    }
    set_scanning(false);

    if first.is_some() {
        RESULTS_MODE.set(mode);
        IS_IN_RESULTS.store(true, Relaxed);
        mark_button();
        show_parts();
        expansion::warn();
        show_results(true);
        return;
    }
    // SAFETY: a plain flag.
    if HAS_ONE_MODE && unsafe { (&raw const g_autoscan_exit).read_volatile() } {
        // There is nothing to pick here. The scan at the start stays, and tries again.
        app::leave_page();
    } else {
        turn_analog_off();
        expansion::give_bay_back();
        IS_IN_RESULTS.store(false, Relaxed);
        mark_button();
    }
    show_parts();
    show_state("Scanning Done. No Signals Found.");
}

/// A change of the bandwidth makes the picture black and then green for a moment. So
/// after a scan of both use the one of the first result, which the pilot is most
/// likely to select.
fn prepare_receiver(first: Option<Channel>) {
    if setting!(source.hdzero_bw) != ffi::SETTING_SOURCES_HDZERO_BW_BOTH {
        return;
    }
    let bandwidth = match first {
        Some(Channel::HdZero { bandwidth, .. }) => bandwidth,
        _ => ffi::SETTING_SOURCES_HDZERO_BW_WIDE as _,
    };
    // SAFETY: a plain number.
    unsafe { ffi::g_hdz_detected_bw = bandwidth };
    open_hdzero(bandwidth);
}

// --------------------------------------------------------------------- the page

/// Go back to the buttons. The results stay on the screen.
fn leave_results() {
    IS_IN_RESULTS.store(false, Relaxed);
    show_results(false);
    mark_button();
    show_state("Scan Ready");
}

fn enter() {
    IS_FOCUSED.store(true, Relaxed);
    // SAFETY: a plain flag.
    let is_start = unsafe { !(&raw const g_autoscan_exit).read_volatile() };
    if is_start {
        // The scan at the start opens the page again and again until it finds something.
        scan();
        if has_results() {
            // SAFETY: as above.
            unsafe { (&raw mut g_autoscan_exit).write_volatile(true) };
        }
    } else if HAS_ONE_MODE && !has_results() {
        scan();
    } else {
        SELECTED_BUTTON.store(MODE.get() as usize, Relaxed);
        IS_IN_RESULTS.store(false, Relaxed);
        show_parts();
        mark_button();
        show_state("Scan Ready");
    }
}

fn back() -> bool {
    if !IS_IN_RESULTS.load(Relaxed) {
        return false;
    }
    turn_analog_off();
    expansion::give_bay_back();
    expansion::show_usual_note();
    leave_results();
    true
}

fn leave() {
    if IS_IN_RESULTS.load(Relaxed) {
        turn_analog_off();
    }
    expansion::give_bay_back();
    expansion::show_usual_note();
    IS_RECEIVER_READY.store(false, Relaxed);
    IS_FOCUSED.store(false, Relaxed);
    leave_results();
    // SAFETY: LVGL's mutex is held.
    unsafe { ffi::HDZero_Close() };
}

/// The menu was opened again after the pilot has selected a result. Unlike `leave`,
/// this must not touch the receivers, which show the video.
fn reopened() {
    IS_FOCUSED.store(false, Relaxed);
    IS_RECEIVER_READY.store(false, Relaxed);
    leave_results();
    show_state("Scanning ready");
    app::draw();
}

/// The dial goes down the list with `DIAL_KEY_UP`.
fn next(key: u8, current: usize, last: usize) -> usize {
    match u32::from(key) {
        ffi::DIAL_KEY_UP => (current + 1).min(last),
        ffi::DIAL_KEY_DOWN => current.saturating_sub(1),
        _ => current,
    }
}

fn turn(key: u8) {
    let count = RESULTS.lock().unwrap().len();
    if IS_IN_RESULTS.load(Relaxed) {
        let current = SELECTED_RESULT.load(Relaxed);
        let new = next(key, current, count.saturating_sub(1));
        if new != current {
            SELECTED_RESULT.store(new, Relaxed);
            show_results(true);
        }
        return;
    }
    let current = SELECTED_BUTTON.load(Relaxed);
    let new = next(key, current, if count > 0 { LAST_SCAN } else { LAST_SCAN - 1 });
    if new != current {
        SELECTED_BUTTON.store(new, Relaxed);
        if let Some((mode, _)) = MODES.get(new) {
            MODE.set(*mode);
        }
        mark_button();
    }
}

fn click(_: usize) {
    if IS_IN_RESULTS.load(Relaxed) {
        let selected = RESULTS.lock().unwrap().get(SELECTED_RESULT.load(Relaxed)).copied();
        if let Some(found) = selected {
            show(found.channel);
        }
    } else if SELECTED_BUTTON.load(Relaxed) != LAST_SCAN {
        save_setting!(source.scan_mode_initial = MODE.get() as u8);
        scan();
    } else if has_results() {
        MODE.set(RESULTS_MODE.get());
        list_results();
        IS_IN_RESULTS.store(true, Relaxed);
        mark_button();
        show_parts();
        expansion::warn();
        show_results(true);
    }
}

/// Leave the menu for the video of this channel.
fn show(channel: Channel) {
    #[cfg(not(feature = "goggle"))]
    {
        let is_auto = MODE.get() == Mode::Auto;
        if setting!(source.auto_protocol_detect) != is_auto {
            save_setting!(source.auto_protocol_detect = is_auto);
        }
        // With both kinds, the app switches between the two modules by itself.
        if matches!(channel, Channel::Analog(_)) && !is_auto {
            expansion::keep_bay();
        } else {
            expansion::give_bay_back();
        }
    }
    let is_ready = IS_RECEIVER_READY.swap(false, Relaxed);
    match channel {
        Channel::HdZero { band, channel, bandwidth } => {
            if !is_ready {
                // It takes a while. Only a change to HDZero hides the bar again.
                // SAFETY: a plain number.
                unsafe { (&raw mut ffi::progress_bar.start).write_volatile(1) };
            }
            app::go_to(ffi::APP_STATE_VIDEO);
            save_setting!(source.hdzero_band = band.into());
            // SAFETY: a plain number.
            unsafe { ffi::g_hdz_detected_bw = bandwidth };
            save_setting!(scan.channel = i32::from(channel) + 1);
            // SAFETY: LVGL's mutex is held.
            unsafe { ffi::app_switch_to_hdzero(true) };
            set_source(ffi::SOURCE_HDZERO);
        }
        Channel::Analog(channel) => {
            app::go_to(ffi::APP_STATE_VIDEO);
            save_setting!(source.analog_channel = channel + 1);
            // SAFETY: as above.
            unsafe { ffi::app_switch_to_analog(false) };
            set_source(ffi::SOURCE_AV_MODULE);
        }
    }
    let audio = setting!(record.audio_source);
    // SAFETY: any thread may call them.
    unsafe {
        ffi::dvr_select_audio_source(audio as _);
        ffi::dvr_enable_line_out(true);
    }
}

// ----------------------------------------------------------- the scan at the start

/// Which mode it uses. Modes that these goggles do not have change nothing.
#[no_mangle]
extern "C" fn page_scannow_set_boot_scan_mode(number: c_int) {
    if let Some((mode, _)) = usize::try_from(number).ok().and_then(|number| MODES.get(number)) {
        MODE.set(*mode);
        SELECTED_BUTTON.store(number as _, Relaxed);
    }
}

/// The pilot wants to do something else. LVGL's mutex is held.
#[no_mangle]
extern "C" fn autoscan_exit() {
    // SAFETY: a plain flag.
    unsafe {
        if (&raw const g_autoscan_exit).read_volatile() {
            return;
        }
        (&raw mut g_autoscan_exit).write_volatile(true);
    }
    info!("the pilot ends the scan at the start");
    app::leave_page();
}

/// The first is the channel for `app_switch_to_hdzero(false)`, which nobody uses any
/// more. The scan of today saves the channel itself.
#[no_mangle]
static valid_channel_tb: Shared<[c_int; ffi::BASE_CH_NUM as usize]> = Shared::new([0; ffi::BASE_CH_NUM as usize]);
#[no_mangle]
static user_select_index: Shared<c_int> = Shared::new(0);

#[test]
fn one_result_for_each_frequency() {
    let hdzero =
        |mhz, bandwidth, strength| Found { mhz, channel: Channel::HdZero { band: 0, channel: 1, bandwidth }, strength };
    let analog = |mhz, strength| Found { mhz, channel: Channel::Analog(3), strength };
    let mut results = Vec::new();
    for found in [
        analog(5658, 90),
        analog(5695, 10),
        analog(5695, 20),
        analog(5695, 15),
        hdzero(5658, 0, 5), // Rather than analog.
        hdzero(5658, 1, 7),
        hdzero(5658, 0, 7), // Not stronger.
        analog(5658, 99),
    ] {
        add_result(&mut results, found);
    }
    let all: Vec<_> = results.iter().map(|found| (found.mhz, found.channel, found.strength)).collect();
    assert_eq!(all.len(), 2);
    assert!(all[0] == (5658, Channel::HdZero { band: 0, channel: 1, bandwidth: 1 }, 7));
    assert!(all[1] == (5695, Channel::Analog(3), 20));
}
