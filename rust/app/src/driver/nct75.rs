//! The three temperature sensors.

use std::ffi::c_int;
use std::sync::Once;

use super::number_in;
use crate::ffi::sys_temperature_t;
use crate::log::info;
use crate::shared::Shared;
use crate::state::{revision, Revision};

/// The last readings.
#[no_mangle]
static g_temperature: Shared<sys_temperature_t> =
    Shared::new(sys_temperature_t { top: 0, left: 0, right: 0, is_rescuing: 0, is_overheat: 0 });

/// `sensor` is one of `NCT_*`. -1 if it cannot be read.
#[no_mangle]
extern "C" fn nct_read_temperature(sensor: u32) -> c_int {
    // On the first revision, the voltage converter is device 0.
    let device = match revision() {
        Revision::Unknown => return -1,
        Revision::First => sensor + 1,
        Revision::Second => sensor,
    };
    number_in(&format!("/sys/bus/iio/devices/iio:device{device}/in_voltage0_raw")).unwrap_or_else(|| {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| info!("cannot read temperature sensor {sensor} [0=right, 1=top, 2=left]"));
        -1
    })
}
