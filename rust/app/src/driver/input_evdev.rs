//! The dial and its button, as Linux reports them. The right button comes from a
//! receiver instead, see `dm5680`. The emulator uses the keyboard.

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;
use std::time::SystemTime;

use crate::ffi::{self, btn_value, g_setting, scroll_sim_mode_pending, scroll_sim_mode_repeat};
use crate::log::{error, info};
use crate::state::g_key;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const SYN_REPORT: u16 = 0;
const REL_Y: u16 = 1;
const EVIOCSCLOCKID: u32 = 0x4004_45a0;

/// While the button is down, Linux repeats its report. This many make a long
/// press.
const LONG_PRESS: u32 = 10;
/// Longer than this does nothing, if the button is also the dial.
const TOO_LONG: u32 = 50;

static DEVICES: Mutex<Vec<File>> = Mutex::new(Vec::new());

#[no_mangle]
extern "C" fn input_backend_init() {
    let mut devices = DEVICES.lock().unwrap();
    for n in 0..4 {
        let path = format!("/dev/input/event{n}");
        let Ok(device) = File::open(&path) else { continue };
        // So that setting the clock does not change the time of events.
        let clock = libc::CLOCK_MONOTONIC;
        // SAFETY: the pointer is valid, and the size is part of the request.
        if unsafe { libc::ioctl(device.as_raw_fd(), EVIOCSCLOCKID as _, &raw const clock) } != 0 {
            info!("{path} cannot use another clock");
        }
        info!("opened {path}");
        devices.push(device);
    }
    // SAFETY: called once, at the start.
    unsafe { ffi::app_state_push(ffi::APP_STATE_MAINMENU) };
}

#[derive(Default, PartialEq)]
enum Last {
    #[default]
    Nothing,
    Turn,
    Button,
}

#[derive(Default)]
struct Dial {
    last: Last,
    direction: i32,
    /// How many reports the button has been down.
    held: u32,
    /// The dial bounces. Ignore a report before `next_step`, and a movement
    /// before `next_turn` with the report that follows it. Microseconds.
    next_step: i64,
    next_turn: i64,
    ignore_step: bool,
    wall_clock: Option<SystemTime>,
}

fn pressed(key: u32, act: unsafe extern "C" fn()) {
    // SAFETY: this is the thread they expect.
    unsafe { act() };
    g_key.store(key as i32, Relaxed);
}

impl Dial {
    /// Some kernels cannot use another clock for events. When the time is set
    /// back there, the dial would be ignored until it catches up.
    fn check_clock(&mut self) {
        let now = SystemTime::now();
        if self.wall_clock.is_some_and(|before| now < before) {
            (self.next_step, self.next_turn, self.ignore_step) = (0, 0, false);
        }
        self.wall_clock = Some(now);
    }

    fn handle(&mut self, event: &libc::input_event) {
        let time = i64::from(event.time.tv_sec) * 1_000_000 + i64::from(event.time.tv_usec);
        match (event.type_, event.code) {
            (EV_SYN, SYN_REPORT) => match self.last {
                Last::Turn => self.turned(time),
                Last::Button => self.button(),
                Last::Nothing => {}
            },
            (EV_KEY, _) => {
                // SAFETY: a plain number.
                unsafe { btn_value = event.value };
                self.last = Last::Button;
            }
            (EV_REL, code) => {
                self.ignore_step = time <= self.next_turn;
                if !self.ignore_step && code == REL_Y {
                    if self.direction != event.value {
                        self.next_turn = time + 20_000;
                        self.direction = event.value;
                    }
                    self.last = Last::Turn;
                }
            }
            _ => {}
        }
    }

    fn turned(&mut self, time: i64) {
        // SAFETY: a plain number.
        if unsafe { g_setting.ease.no_dial } != 0 || self.ignore_step || time <= self.next_step {
            return;
        }
        self.next_step = time + 10_000;
        match self.direction {
            1 => pressed(ffi::DIAL_KEY_UP, ffi::roller_up),
            -1 => pressed(ffi::DIAL_KEY_DOWN, ffi::roller_down),
            _ => {}
        }
    }

    fn button(&mut self) {
        // The right button can put this one in the place of a broken dial.
        // SAFETY: plain numbers, shared with the code for the right button.
        unsafe {
            let no_dial = g_setting.ease.no_dial != 0;
            if btn_value != 0 {
                if no_dial {
                    match scroll_sim_mode_repeat as u32 {
                        ffi::SCROLL_REPEAT_DOWN => ffi::roller_down(),
                        ffi::SCROLL_REPEAT_UP => ffi::roller_up(),
                        _ => {}
                    }
                } else if self.held == LONG_PRESS {
                    pressed(ffi::DIAL_KEY_PRESS, ffi::btn_press);
                }
                self.held = if scroll_sim_mode_pending { 0 } else { self.held + 1 };
                return;
            }
            if scroll_sim_mode_pending {
                scroll_sim_mode_pending = false;
            } else if scroll_sim_mode_repeat as u32 == ffi::SCROLL_REPEAT_NONE {
                if self.held < LONG_PRESS {
                    pressed(ffi::DIAL_KEY_CLICK, ffi::btn_click);
                } else if no_dial && self.held < TOO_LONG {
                    pressed(ffi::DIAL_KEY_PRESS, ffi::btn_press);
                }
            }
            self.held = 0;
        }
    }
}

fn read(device: libc::c_int) -> io::Result<libc::input_event> {
    // SAFETY: zeros are a valid event, and the pointer has room for one.
    unsafe {
        let mut event: libc::input_event = std::mem::zeroed();
        let size = size_of_val(&event);
        match libc::read(device, (&raw mut event).cast(), size) {
            n if n == size as isize => Ok(event),
            ..0 => Err(io::Error::last_os_error()),
            _ => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

/// Runs for as long as the app does.
#[no_mangle]
extern "C" fn input_backend_thread(_: *mut c_void) -> *mut c_void {
    let devices = std::mem::take(&mut *DEVICES.lock().unwrap());
    let mut waits: Vec<_> = devices
        .iter()
        .map(|device| libc::pollfd { fd: device.as_raw_fd(), events: libc::POLLIN, revents: 0 })
        .collect();
    let mut dial = Dial::default();
    loop {
        // SAFETY: a valid list of this length.
        match unsafe { libc::poll(waits.as_mut_ptr(), waits.len() as _, ffi::DIAL_SENSITIVTY_TIMEOUT_MS as _) } {
            0 => {
                // SAFETY: a plain number.
                if unsafe { scroll_sim_mode_repeat } as u32 != ffi::SCROLL_REPEAT_NONE {
                    super::beep::beep_dur(ffi::BEEP_SHORT as _);
                }
            }
            1.. => {
                for wait in waits.iter_mut().filter(|wait| wait.revents != 0) {
                    match read(wait.fd) {
                        Ok(event) => {
                            dial.check_clock();
                            dial.handle(&event);
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(e) => {
                            error!("input device: {e}");
                            wait.fd = -1; // Do not ask it again.
                        }
                    }
                }
            }
            _ => super::sleep_us(10_000),
        }
    }
}
