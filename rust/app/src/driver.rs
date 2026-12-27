//! The chips in the goggles.

mod beep;
mod dm5680;
mod dm6302;
mod esp32;
mod fans;
#[cfg(not(feature = "emulator"))]
mod fbtools;
mod gpadc;
mod gpio;
mod hardware;
mod i2c;
#[cfg(not(feature = "emulator"))]
mod input_evdev;
mod it66021;
mod it66121;
mod mcp3021;
mod nct75;
mod rtc;
mod rtc6715;
mod screen;
mod tp2825;
mod uart;

use std::time::Duration;

fn sleep_us(us: u64) {
    std::thread::sleep(Duration::from_micros(us));
}

/// The number at the start of a small file, 0 if it holds something else.
fn number_in(path: &str) -> Option<i32> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(crate::util::leading_number(&text))
}
