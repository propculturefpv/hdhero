//! The battery: how many cells it has, and when to warn.

use super::app::{self, save_setting, set_setting, setting};
use super::menu::Page;
use super::status_bar;
use super::widgets::{self, Choice, Rows, Slider};
use crate::ffi::{self, g_battery};
use crate::language::tr;
use crate::log::info;
use crate::lvgl::Object;
use crate::shared::Shared;

const BATTERY_ROW: usize = 0;
const CELL_MODE_ROW: usize = 1;
const CELL_COUNT_ROW: usize = 2;
const WARNING_VOLTAGE_ROW: usize = 3;
const CALIBRATION_ROW: usize = 4;
const DISPLAY_MODE_ROW: usize = 5;
const WARNING_TYPE_ROW: usize = 6;
const GRADUAL_ROW: usize = 7;
/// Only with `can_switch_analog`. If not, it is the last row, which goes back.
const ANALOG_ROW: usize = 8;

pub static PAGE: Page = Page { fact: status_bar::voltage, leave, turn, click, ..Page::new("Power", &ROWS, create) };
static ROWS: Rows = Rows::new(ANALOG_ROW as i32 + 1);

/// In millivolts.
const CELL_VOLTAGE: (i32, i32) = (2800, 4200);
const CALIBRATION: (i32, i32) = (-2500, 2500);
const VOLTAGE_STEP: i32 = 10;
const CELL_COUNT: (i32, i32) = (ffi::CELL_MIN_COUNT as i32, ffi::CELL_MAX_COUNT as i32);

static FOUND_CELLS: Shared<Object> = Shared::new(Object::NONE);
static CELL_MODE: Choice = Choice::new();
static CELLS: Slider = Slider::new();
static WARNING_VOLTAGE: Slider = Slider::new();
static CALIBRATION_OFFSET: Slider = Slider::new();
/// The voltage of the battery, or of a cell.
static DISPLAY_MODE: Choice = Choice::new();
static WARNING_TYPE: Choice = Choice::new();
static GRADUAL_VOLTAGE: Slider = Slider::new();
static ANALOG_POWER: Choice = Choice::new();

/// The row that the dial changes.
static ACTIVE: Shared<Option<usize>> = Shared::new(None);

/// The first goggles cannot turn off the module for analog video.
fn can_switch_analog() -> bool {
    // SAFETY: only reads a number.
    !cfg!(feature = "boxpro") && unsafe { ffi::getHwRevision() } >= ffi::HW_REV_2
}

fn volts(millivolts: i32) -> String {
    format!("{:.2}", f64::from(millivolts) / 1000.0)
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Power"));
    let count = ANALOG_ROW + 1 + usize::from(can_switch_analog());
    ROWS.set_count(count);
    ROWS.create(content, count, 0);
    ROWS.allow(BATTERY_ROW, false);

    FOUND_CELLS.set(ROWS.text_with_value(BATTERY_ROW, tr("Battery"), "-S"));
    CELL_MODE.create(&ROWS, tr("Cell Mode"), &[tr("Auto"), tr("Manual")], CELL_MODE_ROW);
    CELLS.create(&ROWS, tr("Cell Count"), CELL_COUNT.1, 0, CELL_COUNT_ROW);
    WARNING_VOLTAGE.create(&ROWS, tr("Warning Cell Voltage"), CELL_VOLTAGE.1, 0, WARNING_VOLTAGE_ROW);
    CALIBRATION_OFFSET.create(&ROWS, tr("Voltage Calibration"), 0, 0, CALIBRATION_ROW);
    DISPLAY_MODE.create(&ROWS, tr("Display Mode"), &[tr("Total"), tr("Cell Avg.")], DISPLAY_MODE_ROW);
    let types = [tr("Beep"), tr("Visual"), tr("Both"), tr("Gradual")];
    WARNING_TYPE.create(&ROWS, tr("Warning Type"), &types, WARNING_TYPE_ROW);
    GRADUAL_VOLTAGE.create(&ROWS, tr("Gradual Start Voltage"), CELL_VOLTAGE.1, 0, GRADUAL_ROW);
    if can_switch_analog() {
        ANALOG_POWER.create(&ROWS, tr("AnalogRX Power"), &[tr("On"), tr("Auto")], ANALOG_ROW);
        ANALOG_POWER.select(setting!(power.power_ana).into());
    }
    ROWS.back(count - 1);

    CELLS.set_range(CELL_COUNT.0, CELL_COUNT.1);
    WARNING_VOLTAGE.set_range(CELL_VOLTAGE.0, CELL_VOLTAGE.1);
    GRADUAL_VOLTAGE.set_range(CELL_VOLTAGE.0, CELL_VOLTAGE.1);
    CALIBRATION_OFFSET.set_range(CALIBRATION.0, CALIBRATION.1);

    CELL_MODE.select(setting!(power.cell_count_mode) as _);
    show_voltage(&WARNING_VOLTAGE, setting!(power.voltage));
    show_voltage(&GRADUAL_VOLTAGE, setting!(power.warning_voltage_gradual));
    DISPLAY_MODE.select(setting!(power.osd_display_mode) as _);
    WARNING_TYPE.select(setting!(power.warning_type) as _);
    update_cells();
    update_calibration();
    update_gradual();
    page
}

fn show_voltage(slider: &Slider, millivolts: i32) {
    slider.set(millivolts);
    slider.set_text(&format!("{} V", volts(millivolts)));
}

/// Count the cells again, or take what the pilot says.
fn update_cells() {
    // SAFETY: LVGL's mutex is held.
    let count = unsafe {
        ffi::battery_init();
        g_battery.type_
    };
    info!("cell_count:{count}");
    app::Save::save(count, c"power", c"cell_count");
    FOUND_CELLS.get().set_text(&format!("{count}S"));
    CELLS.set(count);
    ROWS.enable(CELL_COUNT_ROW, CELL_MODE.selected() != 0);
}

fn update_calibration() {
    let offset = setting!(power.calibration_offset);
    // SAFETY: a plain number.
    unsafe { g_battery.offset = offset };
    save_setting!(power.calibration_offset as c"calibration_offset_mv" = offset);
    CALIBRATION_OFFSET.set(offset);
    CALIBRATION_OFFSET.set_text(&format!("{} V", volts(offset)));
}

/// The start voltage matters only for a warning that grows.
fn update_gradual() {
    let is_gradual = WARNING_TYPE.selected() == ffi::SETTING_POWER_WARNING_TYPE_GRADUAL as i32;
    ROWS.enable(GRADUAL_ROW, is_gradual);
}

fn slider(row: usize) -> Option<&'static Slider> {
    match row {
        CELL_COUNT_ROW => Some(&CELLS),
        WARNING_VOLTAGE_ROW => Some(&WARNING_VOLTAGE),
        CALIBRATION_ROW => Some(&CALIBRATION_OFFSET),
        GRADUAL_ROW => Some(&GRADUAL_VOLTAGE),
        _ => None,
    }
}

fn leave() {
    if let Some(slider) = ACTIVE.get().and_then(slider) {
        slider.set_active(false);
        app::select_row();
    }
    ACTIVE.set(None);
}

fn turn(key: u8) {
    let Some(row) = ACTIVE.get().filter(|_| app::step(key) != 0) else { return };
    let Some(slider) = slider(row) else { return };
    let ((least, most), size) = match row {
        CELL_COUNT_ROW => (CELL_COUNT, 1),
        CALIBRATION_ROW => (CALIBRATION, VOLTAGE_STEP),
        _ => (CELL_VOLTAGE, VOLTAGE_STEP),
    };
    let value = (slider.value() + app::step(key) * size).clamp(least, most);
    match row {
        CELL_COUNT_ROW => {
            set_setting!(power.cell_count = value);
            update_cells();
        }
        CALIBRATION_ROW => {
            set_setting!(power.calibration_offset = value);
            update_calibration();
        }
        WARNING_VOLTAGE_ROW => {
            show_voltage(slider, value);
            save_setting!(power.voltage as c"voltage_mv" = value);
        }
        _ => {
            show_voltage(slider, value);
            save_setting!(power.warning_voltage_gradual as c"voltage_gradual_mv" = value);
        }
    }
}

fn click(row: usize) {
    if ACTIVE.get().is_some() {
        leave();
        return;
    }
    match row {
        CELL_MODE_ROW => {
            save_setting!(power.cell_count_mode = CELL_MODE.select_next() as _);
            update_cells();
        }
        CELL_COUNT_ROW if setting!(power.cell_count_mode) == ffi::SETTING_POWER_CELL_COUNT_MODE_AUTO => {}
        GRADUAL_ROW if setting!(power.warning_type) != ffi::SETTING_POWER_WARNING_TYPE_GRADUAL => {}
        DISPLAY_MODE_ROW => save_setting!(power.osd_display_mode = DISPLAY_MODE.select_next() as _),
        WARNING_TYPE_ROW => {
            save_setting!(power.warning_type = WARNING_TYPE.select_next() as _);
            update_gradual();
        }
        ANALOG_ROW if can_switch_analog() => {
            let is_auto = ANALOG_POWER.select_next() != 0;
            set_setting!(power.power_ana = is_auto);
            app::Save::save(i32::from(is_auto), c"power", c"power_ana_rx");
            // SAFETY: LVGL's mutex is held.
            unsafe { ffi::Analog_Module_Power(true) };
        }
        _ => {
            if let Some(slider) = slider(row) {
                app::change_value();
                slider.set_active(true);
                ACTIVE.set(Some(row));
            }
        }
    }
}
