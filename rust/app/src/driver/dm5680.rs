//! The two DM5680, the HDZero receivers. Each has a serial port. They also drive
//! the side fans, the right button, and the power and reset lines of other chips.
//!
//! To a receiver: `AA 55 length command data...`. From it: `CC 33 length command
//! data...`. The length counts the command and the data.

use std::ffi::c_int;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::uart;
use crate::ffi::{self, rx_status_t};
use crate::log::{error, info};
use crate::shared::Shared;
use crate::state::g_key;

/// Which receiver a command goes to.
#[derive(Clone, Copy)]
pub enum Side {
    Right = 0,
    Left = 1,
}

/// What the receivers reported last.
#[no_mangle]
static rx_status: Shared<[rx_status_t; 2]> = Shared::new(
    [rx_status_t {
        rx_ver: 0,
        rx_valid: 0,
        rx_rssi: [0; 2],
        rx_DLQ: 0,
        rx_Stat: 0,
        rx_vtx_type: 0,
        rx_vtx_ver: 0,
        rx_vtx_stat: 0,
        rx_rbtn: 0,
        rx_regval: 0,
    }; 2],
);

/// Counts up while no OSD data arrives. The OSD code hides an old picture.
#[no_mangle]
static g_osd_update_cnt: AtomicI32 = AtomicI32::new(0);

struct Ports {
    right: c_int,
    left: c_int,
}

/// Also keeps commands from mixing.
static PORTS: Mutex<Option<Ports>> = Mutex::new(None);

#[no_mangle]
extern "C" fn uart_init() -> c_int {
    let mut ports = PORTS.lock().unwrap();
    if ports.is_none() {
        let (right, left) = (uart::uart_open(1), uart::uart_open(2));
        *ports = Some(Ports { right, left });
        #[cfg(feature = "emulator")]
        // SAFETY: starts the fake receivers, which need the ports to be open.
        unsafe {
            dm5680_emu_start();
        }
        // For what they send, the receivers are numbered the other way around.
        std::thread::spawn(move || listen(left, 0));
        std::thread::spawn(move || listen(right, 1));
    }
    0
}

#[cfg(feature = "emulator")]
extern "C" {
    fn dm5680_emu_start();
}

fn send(side: Side, command: &[u8]) {
    let ports = PORTS.lock().unwrap();
    if let Some(ports) = &*ports {
        let fd = match side {
            Side::Right => ports.right,
            Side::Left => ports.left,
        };
        uart::write_each(fd, &[&[0xaa, 0x55, command.len() as u8], command].concat());
    }
}

fn send_both(command: &[u8]) {
    send(Side::Right, command);
    send(Side::Left, command);
}

pub fn set_fan(side: Side, speed: u8) {
    send(side, &[0x02, speed]);
}

/// 0 holds the chip in reset, 1 lets it run.
pub fn reset_hdmi_out(run: u8) {
    send(Side::Right, &[0x05, run]);
}

pub fn reset_hdmi_in(run: u8) {
    send(Side::Left, &[0x05, run]);
}

#[cfg(feature = "goggle2")]
pub fn internal_analog_power(on: bool) {
    send(Side::Left, &[0x07, (!on).into()]);
}

#[no_mangle]
pub extern "C" fn DM5680_req_ver() {
    send_both(&[0x01]);
}

/// The DM6302 radios: 0 holds them in reset, 1 lets them run.
pub fn reset_radio(run: u8) {
    send_both(&[0x04, run]);
}

/// The part of the receivers that turns the signal into a picture.
pub fn run_baseband(run: u8) {
    send_both(&[0x10, run]);
}

/// The module in the bay.
pub fn analog_module_power(on: bool) {
    send(Side::Left, &[0x06, on.into()]);
}

#[no_mangle]
extern "C" fn DM5680_ResetRF(run: u8) {
    reset_radio(run);
}

#[no_mangle]
extern "C" fn DM5680_ResetHDMI_TX(run: u8) {
    reset_hdmi_out(run);
}

#[no_mangle]
extern "C" fn DM5680_ResetHDMI_RX(run: u8) {
    reset_hdmi_in(run);
}

/// Not 1 for on: this turns the module off.
#[no_mangle]
extern "C" fn DM5680_ExternalAnalog_Power(off: u8) {
    analog_module_power(off == 0);
}

#[no_mangle]
extern "C" fn DM5680_SetBB(run: u8) {
    run_baseband(run);
}

#[no_mangle]
extern "C" fn DM5680_req_vldflg() {
    send_both(&[0x11]);
}

#[no_mangle]
extern "C" fn DM5680_req_rssi() {
    send_both(&[0x12]);
}

#[no_mangle]
pub extern "C" fn DM5680_SetFPS(mode: u8) {
    send_both(&[0x17, mode]);
}

#[no_mangle]
extern "C" fn DM5680_WriteReg(page: u8, register: u8, value: u8) {
    send_both(&[0x18, page, register, value]);
}

/// The firmware versions, 0 without an answer: first what comes from UART 2,
/// then from UART 1.
pub fn ask_versions(wait_us: u64) -> [u8; 2] {
    rx_status.update(|both| both.iter_mut().for_each(|receiver| receiver.rx_ver = 0));
    DM5680_req_ver();
    super::sleep_us(wait_us);
    rx_status.get().map(|receiver| receiver.rx_ver)
}

/// Whether one of the receivers has a picture.
pub fn has_video() -> bool {
    rx_status.get().iter().any(|receiver| receiver.rx_valid != 0)
}

#[cfg(test)]
pub fn set_valid(side: usize, valid: bool) {
    rx_status.update(|both| both[side].rx_valid = valid.into());
}

/// The answer arrives in `rx_status`.
#[no_mangle]
extern "C" fn DM5680_ReadReg(page: u8, register: u8) {
    send_both(&[0x19, page, register]);
}

/// 0: 27 MHz, 1: 17 MHz
#[no_mangle]
pub extern "C" fn DM5680_SetBR(narrow: u8) {
    send_both(&[0x1a, narrow]);
}

#[no_mangle]
pub extern "C" fn DM5680_clear_vldflg() {
    rx_status.update(|both| both.iter_mut().for_each(|receiver| receiver.rx_valid = 0));
}

/// Puts packets together from bytes that arrive in any portions.
#[derive(Default)]
struct Packets {
    /// The length byte and what follows it.
    bytes: Vec<u8>,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    First,
    Second,
    Length,
    Data,
}

impl Packets {
    /// The command and data of a packet that this byte completes.
    fn add(&mut self, byte: u8) -> Option<&[u8]> {
        match self.state {
            State::First if byte == 0xcc => self.state = State::Second,
            State::First => {}
            State::Second => self.state = if byte == 0x33 { State::Length } else { State::First },
            State::Length => {
                self.bytes.clear();
                self.bytes.push(byte);
                self.state = if byte == 0 { State::First } else { State::Data };
            }
            State::Data => {
                self.bytes.push(byte);
                if self.bytes.len() > usize::from(self.bytes[0]) {
                    self.state = State::First;
                    return Some(&self.bytes[1..]);
                }
            }
        }
        None
    }
}

/// The lowest of the last ten.
#[derive(Clone, Copy, Default)]
struct Lowest([u8; 10]);

impl Lowest {
    fn add(&mut self, value: u8) -> u8 {
        self.0.rotate_left(1);
        self.0[9] = value;
        *self.0.iter().min().unwrap()
    }
}

/// What is behind one port: `side` 0 on the left, 1 on the right.
struct Receiver {
    side: usize,
    rssi: [Lowest; 2],
    /// The right button was clicked once. A second click before this time makes
    /// it a double click.
    click_until: Option<Instant>,
}

impl Receiver {
    fn update(&self, change: impl FnOnce(&mut rx_status_t)) {
        // The two threads write different halves, and C reads both.
        static WRITING: Mutex<()> = Mutex::new(());
        let _writing = WRITING.lock().unwrap();
        rx_status.update(|both| change(&mut both[self.side]));
    }

    fn handle(&mut self, packet: &[u8]) {
        match *packet {
            [0x01, version, ..] => self.update(|s| s.rx_ver = version),
            [0x11, valid, ..] => self.update(|s| s.rx_valid = valid),
            [0x12, a, b, quality, status, sum, ..] => {
                if sum == a.wrapping_add(b).wrapping_add(quality).wrapping_add(status) {
                    let rssi = [self.rssi[0].add(a), self.rssi[1].add(b)];
                    self.update(|s| (s.rx_rssi, s.rx_DLQ, s.rx_Stat) = (rssi, quality, status));
                } else {
                    error!("receiver {}: wrong checksum for the signal strength", self.side);
                }
            }
            [0x14, kind, version, status, sum, ..] => {
                if sum == kind.wrapping_add(version).wrapping_add(status) {
                    self.update(|s| (s.rx_vtx_type, s.rx_vtx_ver, s.rx_vtx_stat) = (kind, version, status));
                } else {
                    error!("receiver {}: wrong checksum for the VTX", self.side);
                }
            }
            // Both send the OSD. One is enough.
            [0x15, ref osd @ ..] => {
                if self.side == 0 {
                    draw_osd(osd);
                    g_osd_update_cnt.store(0, Relaxed);
                }
            }
            [0x19, value, ..] => self.update(|s| s.rx_regval = value),
            [0x20, long, ..] => {
                if self.side == 1 {
                    self.button(long);
                }
            }
            [0x01 | 0x11 | 0x12 | 0x14 | 0x19 | 0x20, ..] => {
                error!("receiver {}: short packet {packet:02x?}", self.side);
            }
            _ => error!("receiver {}: unknown packet {packet:02x?}", self.side),
        }
    }

    fn button(&mut self, long: u8) {
        g_key.store(ffi::RIGHT_KEY_CLICK as i32 + i32::from(long & 1), Relaxed);
        info!("right button: {long}");
        if long != 0 {
            click(ffi::RIGHT_LONG_PRESS);
        } else if self.click_until.take().is_some() {
            click(ffi::RIGHT_DOUBLE_CLICK);
        } else {
            self.click_until = Some(Instant::now() + Duration::from_millis(250));
        }
    }
}

fn click(kind: ffi::right_button_t) {
    // SAFETY: any thread may call it.
    unsafe { ffi::rbtn_click(kind) };
}

fn draw_osd(data: &[u8]) {
    // SAFETY: only this thread calls these two. The data is only read, whatever
    // the declaration says.
    unsafe {
        if ffi::g_app_state == ffi::APP_STATE_VIDEO {
            ffi::recive_one_frame(data.as_ptr().cast_mut(), data.len() as u8);
            ffi::lqStatistics();
        }
    }
}

/// Runs for as long as the app does.
fn listen(fd: c_int, side: usize) {
    let mut receiver = Receiver { side, rssi: Default::default(), click_until: None };
    let mut packets = Packets::default();
    let mut bytes = [0; 128];
    loop {
        let timeout = receiver.click_until.map_or(-1, |until| {
            // Round up, or the last millisecond is spent asking again and again.
            until.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000) as c_int
        });
        let mut wait = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid entry.
        match unsafe { libc::poll(&mut wait, 1, timeout) } {
            0 => {
                receiver.click_until = None;
                click(ffi::RIGHT_CLICK);
            }
            1.. => {
                let n = uart::read(fd, &mut bytes).unwrap_or(0);
                if n == 0 {
                    // Ready, but nothing there: the port is gone.
                    super::sleep_us(100_000);
                }
                for &byte in &bytes[..n] {
                    if let Some(packet) = packets.add(byte) {
                        receiver.handle(packet);
                    }
                }
            }
            _ => {
                error!("receiver {side}: {}", std::io::Error::last_os_error());
                super::sleep_us(100_000);
            }
        }
    }
}

#[test]
fn packets_of_any_length() {
    let mut packets = Packets::default();
    let mut found = Vec::new();
    let mut stream = vec![0x33, 0xcc, 0x33, 0]; // An empty packet is no packet.
    stream.extend([0xcc, 0x33, 1, 0x11]);
    stream.extend([0xcc, 0x33, 255]);
    stream.extend([7; 255]);
    stream.extend([0xcc, 0x33, 2, 0x11, 1]);
    for byte in stream {
        found.extend(packets.add(byte).map(<[u8]>::to_vec));
    }
    assert_eq!(found, [vec![0x11], vec![7; 255], vec![0x11, 1]]);
}

#[test]
fn lowest_of_ten() {
    let mut lowest = Lowest([9; 10]);
    assert_eq!(lowest.add(3), 3);
    assert_eq!((0..9).map(|_| lowest.add(8)).last(), Some(3));
    assert_eq!(lowest.add(8), 8);
}
