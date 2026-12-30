//! Measures which voltages of the analog receiver mean no signal and full signal.

use super::app::{save_setting, setting};
use super::menu::Page;
use super::widgets::{self, Rows};
use crate::ffi::{self, rtc6715};
use crate::language::tr;
use crate::log::info;
use crate::lvgl::Object;
use crate::shared::Shared;

const LEAST_ROW: usize = 0;
const MOST_ROW: usize = 1;
const BACK_ROW: usize = 2;

pub static PAGE: Page = Page { enter, leave, turn, click, ..Page::new("Analog RSSI", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

/// The voltages for the least and the most.
static VALUES: Shared<[Object; 2]> = Shared::new([Object::NONE; 2]);

fn saved() -> [String; 2] {
    [setting!(analog_rssi.calib_min), setting!(analog_rssi.calib_max)].map(|millivolts| format!("{millivolts} mV"))
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Analog RSSI"));
    let note = format!(
        "{}:\n    {}.\n    {}.\n{}:\n    {}.\n    {}.\n    {}.",
        tr("Before calibrating RSSI min"),
        tr("Remove the Goggle antenna"),
        tr("Turn off all VTX"),
        tr("Before calibrating RSSI max"),
        tr("Remove the Goggle antenna"),
        tr("Turn on the analog VTX to R1 25mw"),
        tr("Place the VTX 2 meters away from the Goggle"),
    );
    let rest = widgets::space(widgets::note(content, &note));
    ROWS.create(content, BACK_ROW + 1, rest);
    let [least, most] = saved();
    VALUES.set([
        ROWS.text_with_value(LEAST_ROW, tr("Calibrate RSSI Min"), &least),
        ROWS.text_with_value(MOST_ROW, tr("Calibrate RSSI Max"), &most),
    ]);
    ROWS.back(BACK_ROW);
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
    for (label, value) in VALUES.get().into_iter().zip(saved()) {
        label.set_text(&value);
    }
}

fn click(row: usize) {
    match row {
        LEAST_ROW => save_setting!(analog_rssi.calib_min = measure()),
        MOST_ROW => save_setting!(analog_rssi.calib_max = measure()),
        _ => return,
    }
    info!("calibrated {}", ["calib_min", "calib_max"][row]);
    VALUES.get()[row].set_text(&format!("{}, {}", saved()[row], tr("Complete")));
}
