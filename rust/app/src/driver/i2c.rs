//! The three I2C buses.
//!
//! The emulator has none. There, reads give 0 and writes fail, as they do on
//! goggles where a bus is missing.

use std::ffi::c_int;
use std::fs::File;
use std::io;
use std::sync::Mutex;

#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;

use crate::log::error;

/// A chip on a bus.
#[derive(Clone, Copy)]
pub struct Chip {
    pub port: usize,
    pub address: u8,
}

pub const FPGA: Chip = Chip { port: 2, address: 0x64 };
/// The FPGA of the first goggles that sits between the main one and the OLEDs.
#[cfg(not(feature = "boxpro"))]
pub const AL_FPGA: Chip = Chip { port: 2, address: 0x65 };
pub const TP2825: Chip = Chip { port: 2, address: if cfg!(feature = "boxpro") { 0x45 } else { 0x44 } };
pub const IT66121: Chip = Chip { port: 1, address: 0x4c };
pub const IT66021: Chip = Chip { port: 3, address: 0x49 };
/// The part of the IT66021 that has its own address.
pub const IT66021_RING: Chip = Chip { port: 3, address: 0x70 };
/// The memory that a video source reads to learn what the goggles can show.
pub const IT66021_EDID: Chip = Chip { port: 3, address: 0x54 };

const NAMES: [&str; 4] = ["N/A", "Right", "Main", "Left"];

struct Bus {
    open: Option<File>,
    reported: bool,
}

/// Also makes sure that only one transfer at a time runs on a bus. They do not wait
/// for each other: at the start, much is sent on all three.
static BUSES: [Mutex<Bus>; 4] = [const { Mutex::new(Bus { open: None, reported: false }) }; 4];

#[repr(C)]
struct Message {
    address: u16,
    flags: u16,
    length: u16,
    data: *mut u8,
}

#[cfg(target_os = "linux")]
#[repr(C)]
struct Transfer {
    messages: *mut Message,
    count: u32,
}

#[cfg(target_os = "linux")]
fn transfer(bus: &File, messages: &mut [Message]) -> io::Result<c_int> {
    const I2C_RDWR: u32 = 0x0707;
    let mut transfer = Transfer { messages: messages.as_mut_ptr(), count: messages.len() as u32 };
    // SAFETY: every message points to a buffer of its length, which the callers
    // below keep alive.
    match unsafe { libc::ioctl(bus.as_raw_fd(), I2C_RDWR as _, &raw mut transfer) } {
        ..0 => Err(io::Error::last_os_error()),
        done => Ok(done),
    }
}

#[cfg(not(target_os = "linux"))]
fn transfer(_bus: &File, messages: &mut [Message]) -> io::Result<c_int> {
    let _ = messages.iter().map(|m| (m.address, m.flags, m.length, m.data)).count();
    Err(io::ErrorKind::Unsupported.into())
}

/// `None` if there is no such bus.
fn on_bus<T>(port: usize, act: impl FnOnce(&File) -> T) -> Option<T> {
    let Some(bus) = BUSES.get(port) else {
        error!("there is no I2C bus {port}");
        return None;
    };
    let mut bus = bus.lock().unwrap();
    if let Some(open) = &bus.open {
        return Some(act(open));
    }
    if !std::mem::replace(&mut bus.reported, true) {
        error!("I2C bus {port} ({}) is not available", NAMES[port]);
    }
    None
}

impl Chip {
    pub fn read(self, register: u8) -> u8 {
        let mut value = [0];
        match self.read_all(register, &mut value) {
            Some(Ok(_)) => value[0],
            _ => 0,
        }
    }

    fn read_all(self, mut register: u8, data: &mut [u8]) -> Option<io::Result<c_int>> {
        const READ: u16 = 1;
        let address = self.address.into();
        on_bus(self.port, |bus| {
            transfer(
                bus,
                &mut [
                    Message { address, flags: 0, length: 1, data: &raw mut register },
                    Message { address, flags: READ, length: data.len() as u16, data: data.as_mut_ptr() },
                ],
            )
        })
    }

    pub fn write(self, register: u8, value: u8) {
        self.write_all(register, &[value]);
    }

    fn write_all(self, register: u8, data: &[u8]) -> Option<io::Result<c_int>> {
        let mut bytes = Vec::with_capacity(data.len() + 1);
        bytes.push(register);
        bytes.extend_from_slice(data);
        let length = bytes.len() as u16;
        on_bus(self.port, |bus| {
            transfer(bus, &mut [Message { address: self.address.into(), flags: 0, length, data: bytes.as_mut_ptr() }])
        })
    }

    /// Write one register after the other.
    pub fn program(self, registers: &[(u8, u8)]) {
        for &(register, value) in registers {
            self.write(register, value);
        }
    }

    /// Change only the bits in `mask`.
    pub fn change(self, register: u8, mask: u8, value: u8) {
        self.write(register, (self.read(register) & !mask) | (value & mask));
    }
}

fn chip(port: c_int, address: u8) -> Chip {
    Chip { port: usize::try_from(port).unwrap_or(usize::MAX), address }
}

#[no_mangle]
extern "C" fn iic_init() {
    if cfg!(not(feature = "emulator")) {
        for (port, bus) in BUSES.iter().enumerate().skip(1) {
            bus.lock().unwrap().open = File::open(format!("/dev/i2c-{port}"))
                .inspect_err(|e| error!("/dev/i2c-{port} ({}): {e}", NAMES[port]))
                .ok();
        }
    }
}

#[no_mangle]
extern "C" fn i2c_read(port: c_int, address: u8, register: u8) -> u8 {
    chip(port, address).read(register)
}

/// -1 if there is no such bus, 0 if the chip does not answer.
#[no_mangle]
extern "C" fn i2c_write(port: c_int, address: u8, register: u8, value: u8) -> c_int {
    chip(port, address).write_all(register, &[value]).map_or(-1, |done| done.unwrap_or(0))
}

#[no_mangle]
unsafe extern "C" fn i2c_read_n(port: c_int, address: u8, register: u8, data: *mut u8, length: u16) -> i8 {
    // SAFETY: the caller passes a buffer of this length.
    let data = unsafe { std::slice::from_raw_parts_mut(data, length.into()) };
    chip(port, address).read_all(register, data).map_or(-1, |_| 0)
}

#[no_mangle]
unsafe extern "C" fn i2c_write_n(port: c_int, address: u8, register: u8, data: *const u8, length: u16) -> i8 {
    // SAFETY: the caller passes a buffer of this length.
    let data = unsafe { std::slice::from_raw_parts(data, length.into()) };
    chip(port, address).write_all(register, data).map_or(-1, |_| 0)
}
