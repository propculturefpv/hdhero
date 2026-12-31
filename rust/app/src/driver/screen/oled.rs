//! The two OLED panels of the goggles, one for each eye. An FPGA passes on what
//! is written to its registers: the AL FPGA on the first goggles, the main one
//! on the Goggles 2.

use std::sync::Mutex;

use crate::driver::i2c::Chip;
use crate::driver::sleep_us;
use crate::log::info;

#[cfg(feature = "goggle")]
use crate::driver::i2c::AL_FPGA;
#[cfg(feature = "goggle2")]
use crate::driver::i2c::FPGA;

#[cfg(feature = "goggle")]
mod at {
    use super::{Chip, AL_FPGA};
    pub const BRIDGE: Chip = AL_FPGA;
    /// The first of the registers that lead to the panels.
    pub const PANEL: u8 = 0xa0;
    pub const ENABLE: u8 = 0x10;
    pub const POWER: u8 = 0x13;
    pub const PATTERN: u8 = 0x15;
}
#[cfg(feature = "goggle2")]
mod at {
    use super::{Chip, FPGA};
    pub const BRIDGE: Chip = FPGA;
    pub const PANEL: u8 = 0xa8;
    pub const ENABLE: u8 = 0xa0;
    pub const POWER: u8 = 0xa3;
    pub const PATTERN: u8 = 0xa4;
}
use at::*;

#[derive(Clone, Copy)]
enum Panels {
    Left = 0,
    Right = 1,
    Both = 2,
}

/// The bridge has one set of registers, so one transfer at a time.
static TRANSFER: Mutex<()> = Mutex::new(());

fn write(panels: Panels, register: u16, value: u16) {
    let _transfer = TRANSFER.lock().unwrap();
    let ([a, b], [c, d]) = (register.to_le_bytes(), value.to_le_bytes());
    BRIDGE.program(&[(PANEL + 1, a), (PANEL + 2, b), (PANEL + 3, c), (PANEL + 4, d), (PANEL, (panels as u8) << 4 | 1)]);
    sleep_us(250);
}

fn read(panel: Panels, register: u16) -> u16 {
    let _transfer = TRANSFER.lock().unwrap();
    let [a, b] = register.to_le_bytes();
    BRIDGE.program(&[(PANEL + 1, a), (PANEL + 2, b), (PANEL, (panel as u8) << 4 | 2)]);
    sleep_us(500);
    let high = BRIDGE.read(PANEL + 6);
    let value = u16::from_be_bytes([high, BRIDGE.read(PANEL + 5)]);
    sleep_us(250);
    value
}

/// Until here the panels keep gray neutral only while they are cold, and drift
/// to green or brown within seconds. Mode 10 with all three factory values 32
/// higher stays neutral. It takes effect the next time the panels go on, so this
/// has to run before the first picture.
pub fn start_up() {
    #[cfg(feature = "goggle")]
    if BRIDGE.read(0x00) & 1 == 0 {
        crate::log::error!("OLED: the AL FPGA has not set up the panels yet");
    }
    BRIDGE.write(ENABLE, 0x01);
    sleep_us(1000);
    write(Panels::Both, 0xf000, 0x00aa);
    write(Panels::Both, 0xf001, 0x0012);
    compensate_heat();
}

const STOCK_MODE: u16 = 5;

/// `values` are registers 0xd002 to 0xd004.
fn use_better_mode(panel: Panels, values: [u16; 3]) {
    write(panel, 0xd000, 10);
    write(panel, 0xd001, 10);
    for (register, value) in (0xd002..).zip(values) {
        write(panel, register, value.wrapping_add(32));
    }
}

/// The panels have values of their own. Leave one alone that is in another mode.
#[cfg(feature = "goggle")]
fn compensate_heat() {
    for panel in [Panels::Left, Panels::Right] {
        let mode = read(panel, 0xd000);
        if mode == STOCK_MODE {
            let values = [0xd002, 0xd003, 0xd004].map(|register| read(panel, register));
            use_better_mode(panel, values);
        }
        info!("OLED {}: heat mode was {mode}", panel as u8);
    }
}

#[cfg(feature = "goggle2")]
fn compensate_heat() {
    let read_both = |when| {
        [Panels::Left, Panels::Right].map(|panel| {
            let values = [0xd000, 0xd001, 0xd002, 0xd003, 0xd004].map(|register| read(panel, register));
            info!("OLED {}: heat values {when}: {values:x?}", panel as u8);
            (panel, values)
        })
    };
    for (panel, [mode, _, a, b, c]) in read_both("before") {
        if mode == STOCK_MODE {
            use_better_mode(panel, [a, b, c]);
        }
    }
    read_both("now");
}

pub fn show(on: bool) {
    BRIDGE.write(POWER, 0x83);
    if on {
        sleep_us(1000);
        write(Panels::Both, 0x8000, 0x0001);
        sleep_us(5000);
        write(Panels::Both, 0x2900, 0x0000);
        sleep_us(20_000);
        write(Panels::Both, 0x5300, 0x0029);
        write(Panels::Both, 0x5100, 0x00ff);
        write(Panels::Both, 0x5101, 0x0001);
        write(Panels::Both, 0x0300, 0x0000);
        sleep_us(1000);
        BRIDGE.write(POWER, 0x03);
    } else {
        write(Panels::Both, 0x2800, 0x0000);
        sleep_us(20_000);
        BRIDGE.write(POWER, 0x80);
    }
    info!("OLED: {}", if on { "on" } else { "off" });
}

pub fn set_pattern(pattern: u8) {
    super::show(false);
    choose_pattern(pattern);
    super::show(true);
}

/// Only while the panels are off.
pub fn choose_pattern(pattern: u8) {
    BRIDGE.write(PATTERN, pattern);
}

/// From 0 to 12.
pub fn set_brightness(level: u8) {
    let value: u16 = match level {
        1..=12 => 0xb0 + 0x30 * u16::from(level),
        0 => 0x20,
        _ => 0,
    };
    write(Panels::Both, 0xf000, 0x00aa);
    write(Panels::Both, 0xf001, 0x0011);
    for color in (0xc200..0xc208).step_by(2) {
        write(Panels::Both, color, value >> 8);
        write(Panels::Both, color + 1, value & 0xff);
    }
}

/// How the picture arrives at the panels.
#[derive(Clone, Copy, PartialEq)]
pub enum Timing {
    Lines1080,
    Lines720,
    /// At 60 frames per second, on the first goggles.
    #[cfg(feature = "goggle")]
    Lines1080Fast,
}

/// What the panels are set to. The boot loader leaves them at 1080 lines.
static CURRENT: Mutex<Option<Timing>> = Mutex::new(Some(Timing::Lines1080));

pub fn set_timing(timing: Timing) {
    let mut current = CURRENT.lock().unwrap();
    if *current == Some(timing) {
        return;
    }
    *current = Some(timing);
    #[cfg(feature = "goggle")]
    {
        BRIDGE.write(0x33, 0x04);
        if timing == Timing::Lines1080Fast {
            BRIDGE.write(0x16, 0x00);
        }
    }
    let (rate, scale) = match timing {
        Timing::Lines1080 => (0xe0, 0),
        Timing::Lines720 => (0x40, 2),
        #[cfg(feature = "goggle")]
        Timing::Lines1080Fast => (0x68, 1),
    };
    write(Panels::Both, 0x8001, rate);
    write(Panels::Both, 0x6900, scale);
}

/// The next `set_timing` writes to the panels even if nothing seems to change.
/// They may be in another state, as when an app before this one was killed. And
/// 720 lines at 50 and at 60 frames are one timing here, but the panels have to
/// lock on again after a change between them.
pub fn forget_timing() {
    *CURRENT.lock().unwrap() = None;
}

#[no_mangle]
extern "C" fn screen_vtmg_invalidate() {
    forget_timing();
}
