//! The LCD of the BoxPro. It hangs on the FPGA.

use std::sync::Mutex;

use crate::driver::i2c::FPGA;
use crate::driver::sleep_us;
use crate::log::info;

/// The boot loader leaves it on.
static ON: Mutex<bool> = Mutex::new(true);

const POWER: u8 = 0x8b;

pub fn start_up() {}

pub fn set_pattern(_pattern: u8) {}

pub fn set_brightness(level: u8) {
    FPGA.write(0x89, (19 + u32::from(level) * 80 / 12) as u8);
}

pub fn show(on: bool) {
    let mut was_on = ON.lock().unwrap();
    if on != *was_on {
        *was_on = on;
        if on {
            power_up();
        } else {
            power_down();
        }
        info!("LCD: {}", if on { "on" } else { "off" });
    }
}

fn power_up() {
    sleep_us(10_000);
    FPGA.write(POWER, 0x82); // The supplies, one by one.
    sleep_us(4500);
    FPGA.write(POWER, 0xc2);
    sleep_us(1000);
    FPGA.write(POWER, 0xc6);
    sleep_us(100_000);
    set_up();
    sleep_us(20_000);
    FPGA.write(POWER, 0xce); // The timing.
    sleep_us(50_000);
    FPGA.write(0xab, 0x80);
    sleep_us(50_000);
    FPGA.write(0xab, 0x80);
    FPGA.write(POWER, 0xde); // The light.
    sleep_us(40_000);
    FPGA.write(POWER, 0xfe); // The picture.
}

fn power_down() {
    sleep_us(10_000);
    FPGA.write(POWER, 0xce);
    sleep_us(40_000);
    FPGA.write(POWER, 0xc6);
    sleep_us(100_000);
    FPGA.write(POWER, 0x81);
}

/// Turn the picture around: rows from bottom to top, columns from right to left.
fn set_up() {
    #[rustfmt::skip]
    const LEFT: [u8; 22] = [
        0x13, 0x13, 0x13, 0x13, 0x12, 0x13, 0x0d, 0x13, 0x09, 0x0b, 0x05,
        0x07, 0x03, 0x01, 0x13, 0x13, 0x13, 0x13, 0x13, 0x13, 0x13, 0x13,
    ];
    #[rustfmt::skip]
    const RIGHT: [u8; 22] = [
        0x13, 0x13, 0x13, 0x13, 0x12, 0x13, 0x0c, 0x13, 0x08, 0x0a, 0x04,
        0x06, 0x02, 0x00, 0x13, 0x13, 0x13, 0x13, 0x13, 0x13, 0x13, 0x13,
    ];
    write(0, 0x4d, 0xaa);
    for (register, values) in [(0x52, LEFT), (0x59, RIGHT)] {
        for (index, value) in (0..).zip(values) {
            write(index, register, value);
        }
    }
    write(0, 0x5c, 0x24);
    write(0, 0x32, 0x12);
}

fn write(index: u8, register: u8, value: u8) {
    const SELECT: u8 = 0x2f;
    for (register, value) in [(SELECT, index), (register, value)] {
        FPGA.program(&[(0xaa, register << 1), (0xa9, value), (0xa8, 0x01)]);
    }
}
