//! How strong the analog receiver's signal is on each frequency.

use std::ffi::{c_int, CStr};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

use super::app::setting;
use super::look::{self, px};
use super::menu::Page;
use super::widgets::{self, Choice, Rows};
use crate::ffi::{self, spectrum_t};
use crate::language::tr;
use crate::log::info;
use crate::lvgl::paint::Painter;
use crate::lvgl::{rgb, text_width, Object, CHOSEN};
use crate::settings;
use crate::shared::Shared;
use crate::spectrum::detect::{self, Bin, Detector, Report, State};
use crate::util::time_ms;

const RANGE_ROW: usize = 0;
const STEP_ROW: usize = 1;
const PEAK_ROW: usize = 2;
const RESET_ROW: usize = 3;
const BACK_ROW: usize = 4;

pub static PAGE: Page = Page { enter, leave, update, click, ..Page::new("Spectrum", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

const LEAST_MHZ: u16 = ffi::RTC6715_FREQ_MIN_MHZ as _;
const MOST_MHZ: u16 = ffi::RTC6715_FREQ_MAX_MHZ as _;
/// Around the current channel.
const ZOOM_MHZ: u16 = 40;
/// Multiples of what the receiver can do.
const STEPS_MHZ: [u16; 3] = [2, 4, 8];
/// The sweep has its own thread. This is only how often we draw.
const REDRAW_MS: u32 = 150;
/// The chart never shows less than this from bottom to top, or the noise of the
/// receiver would fill all of it.
const LEAST_SPAN_MV: u16 = 200;

const CHART: (i32, i32) = (look::WIDTH, px(440));
/// The lowest and the highest that a line gets in it, from its top.
const LINES: (i32, i32) = (px(424), px(130));
const TILES_Y: i32 = px(494);
const CONTROLS_Y: i32 = px(680);
const CONTROLS_HEIGHT: i32 = px(116);

const GRID: ffi::lv_color_t = rgb(0x2e, 0x2e, 0x2e);
const MARK: ffi::lv_color_t = rgb(0x56, 0x56, 0x56);
const PEAKS: ffi::lv_color_t = rgb(0x9a, 0x9a, 0x9a);
const MOST_TILES: usize = 24;

/// What pilots use, everything, or around the current channel.
static RANGE: Choice = Choice::new();
static STEP: Choice = Choice::new();
static PEAK_HOLD: Choice = Choice::new();
static CHART_AREA: Shared<Object> = Shared::new(Object::NONE);
static READOUT: Shared<[Object; 3]> = Shared::new([Object::NONE; 3]);
/// The tile of each channel, by frequency. Not all are always there.
static TILES: Shared<[Tile; MOST_TILES]> = Shared::new([Tile { tile: Object::NONE, state: Object::NONE }; MOST_TILES]);
/// The last sweep, for whatever draws it.
static SWEEP: Mutex<Option<spectrum_t>> = Mutex::new(None);
static DETECTOR: Mutex<Detector> = Mutex::new(Detector::new());
static LAST_DRAWN: AtomicU32 = AtomicU32::new(0);
static LAST_LOGGED: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
struct Tile {
    tile: Object,
    state: Object,
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Spectrum"));

    // Each has a width of its own, so that nothing jumps.
    let readout = |right: i32, width, y, font, color| {
        let label = widgets::text(page, "", font, color);
        label.set_width(width);
        label.align_text(ffi::LV_TEXT_ALIGN_RIGHT);
        label.set_position(look::MARGIN + look::WIDTH - right - width, y);
        label
    };
    let volts = readout(0, px(150), look::FACT_Y, look::list_bold(), look::WHITE);
    let mhz = readout(px(166), px(240), look::FACT_Y, look::list_bold(), look::WHITE);
    let channel = readout(px(430), px(110), look::TITLE_Y, look::title(), look::WHITE);
    readout(px(560), px(260), look::FACT_Y + px(6), look::row(), look::LIGHT).set_text(tr("Strongest"));
    READOUT.set([channel, mhz, volts]);

    let chart = content.area();
    chart.set_size(CHART.0, CHART.1 + px(46));
    chart.on_paint(paint_chart);
    CHART_AREA.set(chart);

    let widths = [150, 135, 110, 75, 55];
    let room = look::WIDTH - (widths.len() as i32 - 1) * look::GAP;
    let mut x = 0;
    for (row, part) in widths.into_iter().enumerate() {
        let is_last = row == BACK_ROW;
        let width = if is_last { look::WIDTH - x } else { room * part / widths.iter().sum::<i32>() };
        ROWS.add(row, widgets::card(content, (x, CONTROLS_Y), (width, CONTROLS_HEIGHT)));
        x += width + look::GAP;
        if row >= RESET_ROW {
            let text = widgets::card_text(
                ROWS.card(row),
                tr(if is_last { "Back" } else { "Reset Peaks" }),
                look::row(),
                look::WHITE,
            );
            text.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
            text.set_width(width - px(16));
            text.align_text(ffi::LV_TEXT_ALIGN_CENTER);
            text.center(0, 0);
        }
    }
    RANGE.create_on_tile(&ROWS, tr("Range"), &[tr("5.8G"), tr("Wide"), tr("Zoom")], RANGE_ROW);
    STEP.create_on_tile(&ROWS, &format!("{}, MHz", tr("Step")), &["2", "4", "8"], STEP_ROW);
    PEAK_HOLD.create_on_tile(&ROWS, tr("Peak Hold"), &[tr("On"), tr("Off")], PEAK_ROW);

    let saved = |key: &CStr, default| settings::read_number(c"spectrum", key, default);
    let one_of_three = |key: &CStr| Some(saved(key, 0) as i32).filter(|option| (0..3).contains(option)).unwrap_or(0);
    RANGE.select(one_of_three(c"range"));
    STEP.select(one_of_three(c"step"));
    PEAK_HOLD.select(i32::from(saved(c"peak_hold", 1) == 0));
    page
}

/// From the left side of the chart.
fn x_of(mhz: u16, (from, to): (u16, u16)) -> i32 {
    (i32::from(mhz) - i32::from(from)) * CHART.0 / i32::from(to - from).max(1)
}

/// A tile for each channel in the range: under its place in the chart, as far as
/// they do not cover each other.
fn create_tiles(range: (u16, u16)) {
    let content = CHART_AREA.get().parent();
    for Tile { tile, .. } in TILES.get() {
        tile.delete();
    }
    let mut tiles = [Tile { tile: Object::NONE, state: Object::NONE }; MOST_TILES];
    let is_wide = RANGE.selected() == 1;
    let is_zoom = RANGE.selected() == 2;
    let detector = DETECTOR.lock().unwrap();
    let channels = detector.reports().iter().map(|report| report.channel).enumerate();
    let shown: Vec<_> = channels.filter(|(_, channel)| is_zoom || channel.is_main()).collect();

    let (width, height) = if is_wide { (px(208), px(80)) } else { (px(154), px(112)) };
    let mut places: Vec<_> = shown.iter().map(|(_, channel)| x_of(channel.mhz, range) - width / 2).collect();
    let gap = px(8);
    for i in 0..places.len() {
        places[i] = places[i].max(if i == 0 { 0 } else { places[i - 1] + width + gap });
    }
    for i in (0..places.len()).rev() {
        places[i] = places[i].min(if i + 1 == places.len() { CHART.0 - width } else { places[i + 1] - width - gap });
    }
    for ((index, channel), x) in shown.into_iter().zip(places) {
        // Two rows of eight: L above R.
        let at = match is_wide {
            true => (
                (i32::from(channel.number) - 1) * (look::WIDTH - width) / 7,
                if channel.band == 'L' { 0 } else { px(88) },
            ),
            false => (x, 0),
        };
        let tile = content.area();
        tile.set_position(at.0, TILES_Y + at.1);
        tile.set_size(width, height);
        tile.on_paint(paint_tile);
        let name = widgets::text(tile, &channel.name(), look::list_bold(), look::WHITE);
        let state = widgets::text(tile, "", look::small_bold(), look::WHITE);
        if is_wide {
            name.align(ffi::LV_ALIGN_LEFT_MID as _, px(14), 0);
            state.align(ffi::LV_ALIGN_RIGHT_MID as _, -px(14), 0);
        } else {
            name.center_top(px(10));
            state.center_top(px(62));
        }
        if let Some(place) = tiles.get_mut(index) {
            *place = Tile { tile, state };
        }
    }
    TILES.set(tiles);
}

/// A dashed border around a channel that had a signal.
fn paint_tile(tile: Object, painter: &Painter) {
    if tile.has_state(CHOSEN) {
        let (width, height, line) = (tile.width(), tile.height(), px(3));
        for y in [0, height - line] {
            painter.dashes((0, y), width, false, (line, px(9), px(5)), look::LIGHT);
        }
        for x in [0, width - line] {
            painter.dashes((x, 0), height, true, (line, px(9), px(5)), look::LIGHT);
        }
    }
}

fn show_tiles() {
    let detector = DETECTOR.lock().unwrap();
    for (Report { channel: _, state, .. }, Tile { tile, state: label }) in detector.reports().iter().zip(TILES.get()) {
        if !tile.exists() {
            continue;
        }
        let near;
        let (text, color, background) = match state {
            State::InUse => (tr("In use"), look::BLACK, look::WHITE),
            State::Near(other) => {
                near = format!("{} {}", tr("Near"), other.name());
                (near.as_str(), look::BLACK, look::WHITE)
            }
            State::Earlier => (tr("Earlier"), look::WHITE, look::BLACK),
            State::Clear => (tr("Clear"), look::WHITE, look::CARD),
        };
        if label.say(text) {
            tile.set_background(background);
            tile.set_background_opacity(255);
            tile.set_state(CHOSEN, *state == State::Earlier);
            for part in [tile.child(0), label] {
                part.set_text_color(color);
            }
        }
    }
}

fn holds_peaks() -> bool {
    PEAK_HOLD.selected() == 0
}

fn range() -> (u16, u16) {
    match RANGE.selected() {
        1 => (LEAST_MHZ, MOST_MHZ),
        2 => {
            let channel = c_int::from(setting!(source.analog_channel)) - 1;
            // SAFETY: only a number.
            let center = match unsafe { ffi::spectrum_channel_freq(channel) } {
                0 => 5800,
                mhz => mhz,
            };
            ((center - ZOOM_MHZ).max(LEAST_MHZ), (center + ZOOM_MHZ).min(MOST_MHZ))
        }
        _ => (5645, 5945),
    }
}

fn snapshot() -> spectrum_t {
    let mut spectrum = std::mem::MaybeUninit::uninit();
    // SAFETY: it fills all of it.
    unsafe {
        ffi::spectrum_get(spectrum.as_mut_ptr());
        spectrum.assume_init()
    }
}

fn restart() {
    let (from, to) = range();
    // SAFETY: only numbers.
    unsafe { ffi::spectrum_start(from, to, STEPS_MHZ[STEP.selected() as usize]) };
    *SWEEP.lock().unwrap() = Some(snapshot());
    DETECTOR.lock().unwrap().restart(from, to);
    create_tiles((from, to));
    show_tiles();
    show_strongest(None);
    CHART_AREA.get().repaint();
}

/// This is the receiver of the analog picture. What is behind the menu breaks up
/// meanwhile.
fn enter() {
    power(true);
    LAST_DRAWN.store(time_ms(), Relaxed);
    restart();
}

fn leave() {
    // SAFETY, here and below: LVGL's mutex is held.
    unsafe { ffi::spectrum_stop() };
    power(false);
    unsafe { ffi::scan_core_notify_analog_powered_off() };
}

fn power(on: bool) {
    // SAFETY: as above. The receiver never changes its functions.
    unsafe {
        if let Some(init) = (&raw const ffi::rtc6715.init).read() {
            init(on, false);
        }
    }
}

fn update(_: u32) {
    // SAFETY: only a flag.
    if !unsafe { ffi::spectrum_is_running() } {
        return;
    }
    let now = time_ms();
    if now.wrapping_sub(LAST_DRAWN.load(Relaxed)) >= REDRAW_MS {
        LAST_DRAWN.store(now, Relaxed);
        draw(&snapshot());
    }
}

fn draw(spectrum: &spectrum_t) {
    let bin = |bin: &ffi::spectrum_bin_t| Bin { mhz: bin.freq_mhz, now: bin.rssi_mv, most: bin.peak_mv };
    let bins: Vec<_> = spectrum.bins[..usize::from(spectrum.bin_count)].iter().map(bin).collect();
    let strongest = {
        let mut detector = DETECTOR.lock().unwrap();
        detector.update(&bins, spectrum.sweeps, holds_peaks());
        detector.strongest(&bins)
    };
    *SWEEP.lock().unwrap() = Some(*spectrum);
    show_tiles();
    show_strongest(strongest);
    CHART_AREA.get().repaint();
    log(spectrum);
}

fn show_strongest(strongest: Option<Bin>) {
    let [channel, mhz, volts] = READOUT.get();
    let Some(bin) = strongest else {
        channel.say("");
        mhz.say("");
        volts.say(tr("None"));
        return;
    };
    channel.say(&channel_name(bin.mhz));
    mhz.say(&format!("{} MHz", bin.mhz));
    volts.say(&format!("{}.{:02} V", bin.now / 1000, bin.now % 1000 / 10));
}

/// Once a second what is needed to choose the thresholds in `detect.rs`.
fn log(spectrum: &spectrum_t) {
    let now = time_ms();
    if !setting!(storage.logging) || now.wrapping_sub(LAST_LOGGED.load(Relaxed)) < 1000 {
        return;
    }
    LAST_LOGGED.store(now, Relaxed);
    let detector = DETECTOR.lock().unwrap();
    let text = |report: &Report| {
        let state = match report.state {
            State::Clear => "clear".to_owned(),
            State::Earlier => "earlier".to_owned(),
            State::Near(other) => format!("near {}", other.name()),
            State::InUse => "in use".to_owned(),
        };
        format!("{} {} {state}", report.channel.name(), report.level)
    };
    let channels: Vec<_> = detector.reports().iter().map(text).collect();
    let &spectrum_t { step_mhz, bin_count, sweep_ms, fast_adc, .. } = spectrum;
    let adc = if fast_adc { "fast" } else { "slow" };
    info!(
        "spectrum: {bin_count} bins of {step_mhz} MHz in {sweep_ms} ms, {adc} ADC, floor {} mV",
        detector.floor.unwrap_or(0)
    );
    info!("spectrum, mV: {}", channels.join(", "));
}

/// The grid, the marks of the channels, the signal and the peaks.
fn paint_chart(_: Object, painter: &Painter) {
    let sweep = SWEEP.lock().unwrap();
    let Some(spectrum) = sweep.as_ref() else { return };
    let range = range();
    painter.fill((0, 0), CHART, look::OFF_CARD, 255);
    for y in [120, 220, 320] {
        painter.fill((0, px(y)), (CHART.0, px(2)), GRID, 255);
    }
    let inside = |x: i32, width: i32| x.clamp(0, CHART.0 - width);
    let marked = detect::marked(range.0, range.1);
    for channel in &marked {
        let x = x_of(channel.mhz, range);
        if channel.is_main() {
            painter.fill((x - 1, px(46)), (px(3), CHART.1 - px(46)), MARK, 255);
        } else {
            painter.dashes((x, px(92)), CHART.1 - px(92), true, (px(2), px(4), px(8)), MARK);
        }
    }

    let bins = &spectrum.bins[..usize::from(spectrum.bin_count)];
    let (low, high) = scale(spectrum);
    let point = |mhz: u16, mv: u16| {
        let part = i32::from(mv.clamp(low, high) - low) * (LINES.0 - LINES.1) / i32::from(high - low);
        (x_of(mhz, range), LINES.0 - part)
    };
    let line = |level: fn(&ffi::spectrum_bin_t) -> u16| -> Vec<_> {
        let mut points: Vec<_> =
            bins.iter().filter(|bin| level(bin) > 0).map(|bin| point(bin.freq_mhz, level(bin))).collect();
        // The last bin can be a little before the end of the range.
        points.extend(points.last().map(|&(_, y)| (CHART.0 - 1, y)));
        points
    };
    if holds_peaks() {
        paint_dashed(painter, &line(|bin| bin.peak_mv));
    }
    let signal = line(|bin| bin.rssi_mv);
    for ends in signal.windows(2) {
        paint_under(painter, ends[0], ends[1]);
    }
    for ends in signal.windows(2) {
        painter.line(ends[0], ends[1], px(7), look::WHITE);
    }

    // Over the lines, so that they can always be read.
    for channel in &marked {
        let (font, color, y) = match channel.is_main() {
            true => (look::row_bold(), look::WHITE, px(4)),
            false => (look::small(), look::LIGHT, px(54)),
        };
        let name = channel.name();
        let width = text_width(&name, font);
        painter.text((inside(x_of(channel.mhz, range) - width / 2, width), y), &name, font, color);
    }
    let unit = CHART.0 - text_width("MHz", look::small());
    painter.text((unit, CHART.1 + px(8)), "MHz", look::small(), look::LIGHT);
    let every = [50, 100, 20][RANGE.selected() as usize];
    for mhz in (range.0.next_multiple_of(every)..=range.1).step_by(every.into()) {
        let text = mhz.to_string();
        let width = text_width(&text, look::small());
        let x = inside(x_of(mhz, range) - width / 2, width);
        if x + width + px(20) < unit {
            painter.text((x, CHART.1 + px(8)), &text, look::small(), look::LIGHT);
        }
    }
}

/// Light between a piece of the line and the bottom.
fn paint_under(painter: &Painter, from: (i32, i32), to: (i32, i32)) {
    const WIDTH: i32 = 3;
    for x in (from.0..to.0).step_by(WIDTH as usize) {
        let y = from.1 + (to.1 - from.1) * (x - from.0) / (to.0 - from.0);
        painter.fill((x, y), (WIDTH.min(to.0 - x), CHART.1 - y), look::WHITE, 51);
    }
}

/// LVGL can only dash lines that are not at an angle.
fn paint_dashed(painter: &Painter, points: &[(i32, i32)]) {
    const DASH: f32 = px(12) as f32;
    const PERIOD: f32 = DASH + px(9) as f32;
    // How long all of it is before these two points. The dashes go on around corners.
    let mut start = 0.0;
    for ends in points.windows(2) {
        let (from, to) = (ends[0], ends[1]);
        let (dx, dy) = ((to.0 - from.0) as f32, (to.1 - from.1) as f32);
        let length = dx.hypot(dy);
        let end = start + length;
        let at = |place: f32| {
            let part = ((place - start) / length).clamp(0.0, 1.0);
            (from.0 + (dx * part).round() as i32, from.1 + (dy * part).round() as i32)
        };
        if length > 0.0 {
            for dash in (start / PERIOD) as u32..=(end / PERIOD) as u32 {
                let (first, last) = (dash as f32 * PERIOD, dash as f32 * PERIOD + DASH);
                if last > start && first < end {
                    painter.line(at(first), at(last), px(4), PEAKS);
                }
            }
        }
        start = end;
    }
}

/// It always covers what was measured. If the receiver has been calibrated, it
/// also covers that range, so that sweeps can be compared.
fn scale(spectrum: &spectrum_t) -> (u16, u16) {
    let bins = &spectrum.bins[..usize::from(spectrum.bin_count)];
    let mut high = bins.iter().map(|bin| bin.peak_mv).max().unwrap_or(0);
    let mut low = bins.iter().map(|bin| bin.rssi_mv).filter(|&mv| mv != 0).min().unwrap_or(0xffff);
    if high == 0 {
        low = 0;
    }
    let (least, most) = (setting!(analog_rssi.calib_min), setting!(analog_rssi.calib_max));
    if i32::from(most) > i32::from(least) + 50 {
        low = low.min(least as _);
        high = high.max(most as _);
    }
    (low, high.max(low.saturating_add(LEAST_SPAN_MV)))
}

/// Like "F2", or nothing if no channel is near.
fn channel_name(mhz: u16) -> String {
    let mut name = [0u8; 4];
    // SAFETY: room for this many characters.
    unsafe {
        let channel = ffi::spectrum_nearest_channel(mhz);
        if channel < 0 {
            return String::new();
        }
        ffi::spectrum_channel_name(channel, name.as_mut_ptr().cast(), name.len() as _);
    }
    CStr::from_bytes_until_nul(&name).unwrap_or_default().to_string_lossy().into_owned()
}

fn click(row: usize) {
    match row {
        RANGE_ROW => {
            settings::save(c"spectrum", c"range", RANGE.select_next());
            restart();
        }
        STEP_ROW => {
            settings::save(c"spectrum", c"step", STEP.select_next());
            restart();
        }
        PEAK_ROW => {
            let is_held = PEAK_HOLD.select_next() == 0;
            settings::save(c"spectrum", c"peak_hold", is_held.into());
            if !is_held {
                reset_peaks();
            }
        }
        RESET_ROW => reset_peaks(),
        _ => {}
    }
}

fn reset_peaks() {
    // SAFETY: any thread may call it.
    unsafe { ffi::spectrum_reset_peaks() };
}
