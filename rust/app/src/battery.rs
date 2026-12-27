//! The voltage of the battery, and when to warn.

use std::ffi::{c_char, c_int, CStr};
use std::ptr::null;
use std::sync::Mutex;

use crate::driver::read_voltage;
use crate::ffi::{self, battery_warn_level_t, g_setting, setting_power_t, sys_battery_t};
use crate::shared::Shared;
use crate::util::time_s;

#[no_mangle]
static g_battery: Shared<sys_battery_t> = Shared::new(sys_battery_t { type_: 0, voltage: 0, offset: 0 });

/// A full high-voltage cell. A standard cell charges to 4.20 V.
const FULL_CELL_MV: i32 = 4350;
/// This far below the warning voltage a cell is critical, for the kinds of
/// warning that have only one level of their own.
const CRITICAL_DROP_MV: i32 = 200;
/// A pack this far above the warning voltage is a new one.
const NEW_PACK_MV: i32 = 200;
const CRITICAL_SILENCE_S: u32 = 60;
const NOTICE_S: u32 = 5;

fn settings() -> setting_power_t {
    // SAFETY: plain numbers that the C side changes.
    unsafe { g_setting.power }
}

/// The fewest cells that put the pack at or below a full cell each.
#[no_mangle]
extern "C" fn battery_cells_for_millivolts(mv: c_int) -> c_int {
    let cells = mv.max(0).saturating_add(FULL_CELL_MV - 1) / FULL_CELL_MV;
    cells.clamp(ffi::CELL_MIN_COUNT as c_int, ffi::CELL_MAX_COUNT as c_int)
}

#[no_mangle]
extern "C" fn battery_init() {
    let cells = if settings().cell_count_mode == ffi::SETTING_POWER_CELL_COUNT_MODE_MANUAL {
        settings().cell_count
    } else {
        let cells = battery_cells_for_millivolts(read_voltage());
        // SAFETY: as above.
        unsafe { g_setting.power.cell_count = cells };
        cells
    };
    g_battery.update(|battery| battery.type_ = cells);
}

#[no_mangle]
extern "C" fn battery_update() {
    let voltage = read_voltage();
    g_battery.update(|battery| battery.voltage = voltage);
}

#[no_mangle]
pub extern "C" fn battery_get_millivolts(per_cell: bool) -> c_int {
    let battery = g_battery.get();
    let total = battery.voltage + battery.offset;
    if per_cell && battery.type_ > 0 {
        total / battery.type_
    } else {
        total
    }
}

#[no_mangle]
extern "C" fn battery_is_low() -> bool {
    g_battery.get().type_ == 0 || battery_get_millivolts(true) <= settings().voltage
}

/// How bad it is, for the gradual warning. It begins at a voltage of its own,
/// and has three equal steps down to the warning voltage.
#[no_mangle]
extern "C" fn battery_warn_level() -> battery_warn_level_t {
    let (cell, bottom, top) = (battery_get_millivolts(true), settings().voltage, settings().warning_voltage_gradual);
    let step = (top - bottom) / 3;
    if g_battery.get().type_ == 0 || cell <= bottom {
        ffi::BATTERY_WARN_CRITICAL
    } else if cell > top {
        ffi::BATTERY_WARN_NONE
    } else if cell <= bottom + step {
        ffi::BATTERY_WARN_RAPID
    } else if cell <= bottom + 2 * step {
        ffi::BATTERY_WARN_SLOW
    } else {
        ffi::BATTERY_WARN_SUBTLE
    }
}

/// The level that deserves a sound and an icon.
fn alert_level() -> battery_warn_level_t {
    if settings().warning_type == ffi::SETTING_POWER_WARNING_TYPE_GRADUAL {
        // The first step only changes a color.
        return match battery_warn_level() {
            ffi::BATTERY_WARN_SUBTLE => ffi::BATTERY_WARN_NONE,
            level => level,
        };
    }
    if !battery_is_low() {
        ffi::BATTERY_WARN_NONE
    } else if g_battery.get().type_ == 0 || battery_get_millivolts(true) <= settings().voltage - CRITICAL_DROP_MV {
        ffi::BATTERY_WARN_CRITICAL
    } else {
        ffi::BATTERY_WARN_SLOW
    }
}

/// What the pilot has silenced. The times are from `time_s`.
struct Silenced {
    low: bool,
    critical_at: Option<u32>,
    /// The last time, and whether it was critical then.
    last: Option<(u32, bool)>,
}

static SILENCED: Mutex<Silenced> = Mutex::new(Silenced { low: false, critical_at: None, last: None });

impl Silenced {
    fn is_alert(&mut self, level: battery_warn_level_t) -> bool {
        match level {
            ffi::BATTERY_WARN_NONE => {
                let gradual = settings().warning_type == ffi::SETTING_POWER_WARNING_TYPE_GRADUAL;
                let top = settings().voltage.max(if gradual { settings().warning_voltage_gradual } else { 0 });
                if battery_get_millivolts(true) >= top + NEW_PACK_MV {
                    (self.low, self.critical_at) = (false, None);
                }
                false
            }
            ffi::BATTERY_WARN_CRITICAL => {
                self.critical_at.is_none_or(|at| time_s().wrapping_sub(at) >= CRITICAL_SILENCE_S)
            }
            _ => !self.low,
        }
    }
}

#[no_mangle]
extern "C" fn battery_alert_active() -> bool {
    SILENCED.lock().unwrap().is_alert(alert_level())
}

#[no_mangle]
extern "C" fn battery_alert_ack() -> bool {
    let (mut silenced, level) = (SILENCED.lock().unwrap(), alert_level());
    let alert = silenced.is_alert(level);
    if alert {
        let critical = level == ffi::BATTERY_WARN_CRITICAL;
        if critical {
            silenced.critical_at = Some(time_s());
        }
        silenced.low = true;
        silenced.last = Some((time_s(), critical));
    }
    alert
}

#[no_mangle]
extern "C" fn battery_alert_notice() -> *const c_char {
    let notice: &CStr = match SILENCED.lock().unwrap().last {
        Some((at, critical)) if time_s().wrapping_sub(at) < NOTICE_S => {
            if critical {
                c"Battery CRITICAL. Warning silenced for one minute."
            } else {
                c"Battery low. Silenced until it is critical."
            }
        }
        _ => return null(),
    };
    notice.as_ptr()
}

/// The buffer needs room for 32 bytes.
#[no_mangle]
unsafe extern "C" fn battery_get_voltage_str(buffer: *mut c_char) {
    let per_cell = settings().osd_display_mode == ffi::SETTING_POWER_OSD_DISPLAY_MODE_CELL;
    let (mv, unit) = (battery_get_millivolts(per_cell), if per_cell { "V/C" } else { "V" });
    let text = format!("{}S {}.{:02}{unit}", g_battery.get().type_, mv / 1000, mv % 1000 / 10);
    // SAFETY: the caller passes such a buffer.
    unsafe { crate::c::put(buffer, 32, &text) };
}
