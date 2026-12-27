use std::ffi::c_int;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::OnceLock;
use std::time::Duration;

use super::gpio;

/// No room in it: a beep that is asked for during another one is dropped.
static BEEPS: OnceLock<SyncSender<Duration>> = OnceLock::new();

#[no_mangle]
extern "C" fn beep_init() {
    let (sender, beeps) = sync_channel(0);
    if BEEPS.set(sender).is_ok() {
        std::thread::spawn(move || {
            for duration in beeps {
                gpio::set(gpio::BEEP, true);
                std::thread::sleep(duration);
                gpio::set(gpio::BEEP, false);
            }
        });
    }
}

#[no_mangle]
pub extern "C" fn beep_dur(ms: c_int) {
    if let (Some(beeps), 1..) = (BEEPS.get(), ms) {
        let _ = beeps.try_send(Duration::from_millis(ms as u64));
    }
}
