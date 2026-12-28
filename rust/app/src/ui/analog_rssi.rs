//! Measures which voltages of the analog receiver mean no signal and full signal.

use super::app::save_setting;
use super::look;
use super::menu::Page;
use super::widgets::{self, Rows};
use crate::ffi::{self, rtc6715};
use crate::language::tr;
use crate::log::info;
use crate::lvgl::{Grid, Object, LAST};
use crate::shared::Shared;

const LEAST_ROW: usize = 0;
const MOST_ROW: usize = 1;
const BACK_ROW: usize = 2;

pub static PAGE: Page = Page { enter, leave, turn, click, ..Page::new("Analog RSSI", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 106, 106, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 26, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 160, 160, 160, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST] }
};

/// For the least and the most.
static LABELS: Shared<[Object; 2]> = Shared::new([Object::NONE; 2]);

fn texts() -> [&'static str; 2] {
    [tr("Calibrate RSSI Min"), tr("Calibrate RSSI Max")]
}

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Analog RSSI"));
    let content = widgets::content(section, &GRID, &ROWS);
    let [least, most] = texts();
    LABELS.set([
        widgets::label(content, least, 1, LEAST_ROW as _, 3),
        widgets::label(content, most, 1, MOST_ROW as _, 3),
    ]);
    widgets::back(content, BACK_ROW);
    let note = format!(
        "{}:\n    -{}\n    -{}\n{}:\n    -{}\n    -{}\n    -{}",
        tr("Before calibrating RSSI min"),
        tr("Remove the Goggle antenna"),
        tr("Turn off all VTX"),
        tr("Before calibrating RSSI max"),
        tr("Remove the Goggle antenna"),
        tr("Turn on the analog VTX to R1 25mw"),
        tr("Place the VTX 2 meters away from the Goggle"),
    );
    widgets::note(content, &note, 7);
    page
}

fn enter() {
    /// R1
    const CHANNEL: i32 = 33;
    // SAFETY: the driver has set the functions, and LVGL's mutex is held.
    unsafe {
        rtc6715.init.map(|init| init(true, false));
        rtc6715.set_ch.map(|set_channel| set_channel(CHANNEL));
    }
}

fn leave() {
    // SAFETY: as above.
    unsafe { rtc6715.init.map(|init| init(false, false)) };
}

/// The average of a few measurements, in millivolts. The value that `rtc6715`
/// has is old: another thread updates it only during video.
fn measure() -> u16 {
    let sum: i32 = (0..8)
        .map(|_| {
            // SAFETY: LVGL's mutex is held.
            let millivolts = unsafe { ffi::rtc6715_get_rssi() }.max(0);
            // SAFETY: as above.
            unsafe { rtc6715.rssi = millivolts as _ };
            millivolts
        })
        .sum();
    (sum / 8) as u16
}

fn turn(_: u8) {
    for (label, text) in LABELS.get().into_iter().zip(texts()) {
        label.set_text(text);
    }
}

fn click(row: usize) {
    match row {
        LEAST_ROW => save_setting!(analog_rssi.calib_min = measure()),
        MOST_ROW => save_setting!(analog_rssi.calib_max = measure()),
        _ => return,
    }
    info!("calibrated {}", ["calib_min", "calib_max"][row]);
    LABELS.get()[row].set_text(&format!("{} #FFFF00 {}#", texts()[row], tr("Complete")));
}
