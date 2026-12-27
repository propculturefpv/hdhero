use std::ffi::c_int;

use crate::ffi;
use crate::util::write_text;

pub const BEEP: u32 = ffi::GPIO_BEEP;
pub const TP2825_RESET: u32 = ffi::GPIO_TP2825_RSTB;

/// All outputs in the order they are set up, with the level each starts at.
const OUTPUTS: &[(u32, bool)] = &[
    (BEEP, false),
    (ffi::GPIO_HDZ_TX_RESET, false),
    (ffi::GPIO_HDZ_RX_RESET, true),
    (ffi::GPIO_FPGA_RESET, false),
    (TP2825_RESET, false),
    #[cfg(feature = "boxpro")]
    (ffi::GPIO_TP2825_PDN, false),
    #[cfg(feature = "boxpro")]
    (ffi::GPIO_RTC6715_ON, false),
    (ffi::GPIO_ESP32_EN, false),
    (ffi::GPIO_ESP32_BOOT0, false),
];

fn open(port: u32) {
    if write_text("/sys/class/gpio/export".as_ref(), port.to_string().as_bytes()) {
        write_text(format!("/sys/class/gpio/gpio{port}/direction").as_ref(), b"out");
    }
}

pub fn set(port: u32, high: bool) {
    write_text(format!("/sys/class/gpio/gpio{port}/value").as_ref(), if high { b"1" } else { b"0" });
}

#[no_mangle]
extern "C" fn gpio_init() {
    for &(port, high) in OUTPUTS {
        open(port);
        set(port, high);
    }
}

#[no_mangle]
extern "C" fn gpio_open(port: c_int) {
    open(port as u32);
}

#[no_mangle]
extern "C" fn gpio_set(port: c_int, high: bool) {
    set(port as u32, high);
}

/// The level of an input. None if it cannot be read.
#[cfg(all(feature = "boxpro", not(feature = "emulator")))]
pub fn read(port: u32) -> Option<bool> {
    write_text("/sys/class/gpio/export".as_ref(), port.to_string().as_bytes());
    write_text(format!("/sys/class/gpio/gpio{port}/direction").as_ref(), b"in");
    super::sleep_us(100_000);
    let value = std::fs::read_to_string(format!("/sys/class/gpio/gpio{port}/value"));
    value.ok().map(|value| crate::util::leading_number(&value) != 0)
}
