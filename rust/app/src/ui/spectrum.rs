//! How strong the analog receiver's signal is on each frequency.

use std::ffi::{c_int, CStr};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::app::setting;
use super::look;
use super::menu::Page;
use super::widgets::{self, Choice, Rows};
use crate::ffi::{self, spectrum_t};
use crate::language::tr;
use crate::lvgl::{rgb, Cells, Grid, Object, CENTER, INDICATOR, LAST, START, STRETCH};
use crate::settings;
use crate::shared::Shared;
use crate::util::time_ms;

const CHART_ROW: usize = 0;
const READOUT_ROW: usize = 1;
const RANGE_ROW: usize = 2;
const STEP_ROW: usize = 3;
const PEAK_ROW: usize = 4;
const RESET_ROW: usize = 5;
const BACK_ROW: usize = 6;

pub static PAGE: Page = Page { enter, leave, update, click, ..Page::new("Spectrum", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 106, 106, 106, LAST], rows: &[220, 30, 40, 40, 40, 40, 40, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 160, 160, 160, LAST], rows: &[340, 44, 60, 60, 60, 60, 60, LAST] }
};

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
const CHART_TOP: i16 = 1000;
const POINTS: usize = ffi::SPECTRUM_MAX_BINS as _;

/// What pilots use, everything, or around the current channel.
static RANGE: Choice = Choice::new();
static STEP: Choice = Choice::new();
static PEAK_HOLD: Choice = Choice::new();
static CHART: Shared<Object> = Shared::new(Object::NONE);
static READOUT: Shared<Object> = Shared::new(Object::NONE);
/// LVGL draws these as they are.
static SIGNAL: Shared<[i16; POINTS]> = Shared::new([0; POINTS]);
static PEAKS: Shared<[i16; POINTS]> = Shared::new([0; POINTS]);
static LAST_DRAWN: AtomicU32 = AtomicU32::new(0);

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Spectrum"));
    let content = widgets::content(section, &GRID, &ROWS);
    ROWS.set_current(RANGE_ROW);
    ROWS.allow(CHART_ROW, false);
    ROWS.allow(READOUT_ROW, false);
    CHART.set(create_chart(content));

    let readout = content.label();
    readout.allow_colors(true);
    readout.set_text("");
    readout.set_font(look::note_font());
    readout.align_text(ffi::LV_TEXT_ALIGN_LEFT);
    readout.set_text_color(look::TEXT);
    readout.place((START, CENTER), Cells(1, 5), Cells(READOUT_ROW as _, 1));
    READOUT.set(readout);

    RANGE.create(content, tr("Range"), &[tr("5.8G"), tr("Wide"), tr("Zoom")], RANGE_ROW as _);
    STEP.create(content, tr("Step"), &["2M", "4M", "8M"], STEP_ROW as _);
    PEAK_HOLD.create(content, tr("Peak Hold"), &[tr("On"), tr("Off")], PEAK_ROW as _);
    widgets::label(content, tr("Reset Peaks"), 1, RESET_ROW as _, 3);
    widgets::back(content, BACK_ROW);

    let saved = |key: &CStr, default| settings::read_number(c"spectrum", key, default);
    let one_of_three = |key: &CStr| Some(saved(key, 0) as i32).filter(|option| (0..3).contains(option)).unwrap_or(0);
    RANGE.select(one_of_three(c"range"));
    STEP.select(one_of_three(c"step"));
    PEAK_HOLD.select(i32::from(saved(c"peak_hold", 1) == 0));
    page
}

/// Two lines over a grid.
fn create_chart(content: Object) -> Object {
    let chart = content.chart();
    chart.set_chart(CHART_TOP, 5, 9);
    chart.set_point_size(0, INDICATOR);
    chart.set_background(rgb(0x10, 0x10, 0x10));
    chart.set_border_color(rgb(0x50, 0x50, 0x50));
    chart.set_line_color(rgb(0x40, 0x40, 0x40));
    chart.place((STRETCH, STRETCH), Cells(1, 5), Cells(CHART_ROW as _, 1));
    chart.add_line(rgb(0x90, 0x90, 0x90), &PEAKS);
    chart.add_line(look::ACCENT, &SIGNAL);
    chart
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
    SIGNAL.set([0; POINTS]);
    PEAKS.set([0; POINTS]);
    CHART.get().set_point_count(snapshot().bin_count.max(1));
    CHART.get().redraw_chart();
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
    let bins = &spectrum.bins[..usize::from(spectrum.bin_count)];
    if bins.is_empty() {
        return;
    }
    let (low, high) = scale(spectrum);
    let height = |mv: u16| {
        let part = i32::from(mv.clamp(low, high) - low) * i32::from(CHART_TOP) / i32::from(high - low);
        part as i16
    };
    let is_held = holds_peaks();
    SIGNAL.update(|points| {
        for (point, bin) in points.iter_mut().zip(bins) {
            *point = height(bin.rssi_mv);
        }
    });
    PEAKS.update(|points| {
        for (point, bin) in points.iter_mut().zip(bins) {
            *point = if is_held { height(bin.peak_mv) } else { 0 };
        }
    });
    CHART.get().redraw_chart();
    READOUT.get().set_text(&readout(spectrum));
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

/// The strongest signal, and what the sweep is like.
fn readout(spectrum: &spectrum_t) -> String {
    let is_held = holds_peaks();
    let mut strongest = (0, 0);
    for bin in &spectrum.bins[..usize::from(spectrum.bin_count)] {
        let mv = if is_held { bin.peak_mv } else { bin.rssi_mv };
        if mv > strongest.0 {
            strongest = (mv, bin.freq_mhz);
        }
    }
    let (mv, mhz) = strongest;
    if mv == 0 {
        return format!("{}...", tr("Sweeping"));
    }
    let &spectrum_t { start_mhz, stop_mhz, step_mhz, bin_count, sweep_ms, fast_adc, .. } = spectrum;
    format!(
        "#FFB000 {}: {mhz} MHz{}#   {}.{:02} V   |   {start_mhz}-{stop_mhz} MHz, {step_mhz} MHz {}, {bin_count} {}   |   {sweep_ms} ms/{}{}",
        tr("Peak"),
        channel_name(mhz),
        mv / 1000,
        mv % 1000 / 10,
        tr("step"),
        tr("bins"),
        tr("sweep"),
        if fast_adc { "" } else { " (slow ADC)" },
    )
}

/// Like " F2", or nothing if no channel is near.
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
    let name = CStr::from_bytes_until_nul(&name).unwrap_or_default().to_string_lossy();
    if name.is_empty() {
        String::new()
    } else {
        format!(" {name}")
    }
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
