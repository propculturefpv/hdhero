//! The chips in the goggles.

pub mod beep;
pub mod dm5680;
pub mod dm6302;
pub mod esp32;
pub mod fans;
#[cfg(not(feature = "emulator"))]
mod fbtools;
pub mod gpadc;
pub mod gpio;
pub mod hardware;
pub mod i2c;
#[cfg(not(feature = "emulator"))]
mod input_evdev;
mod it66021;
mod it66121;
mod mcp3021;
mod nct75;
pub mod rtc;
pub mod rtc6715;
pub mod screen;
pub mod tp2825;
pub mod uart;

use std::time::Duration;

pub use mcp3021::read_voltage;

pub fn sleep_us(us: u64) {
    std::thread::sleep(Duration::from_micros(us));
}

/// The number at the start of a small file, 0 if it holds something else.
fn number_in(path: &str) -> Option<i32> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(crate::util::leading_number(&text))
}
