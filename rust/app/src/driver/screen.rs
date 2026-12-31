//! The screens. Any part of the app can hold them dark for a reason of its own,
//! and drawing goes on meanwhile.

#[cfg(feature = "boxpro")]
mod lcd;
#[cfg(not(feature = "boxpro"))]
mod oled;

use std::sync::Mutex;

use crate::ffi;
use crate::shared::Shared;

#[cfg(feature = "boxpro")]
use lcd as panel;
#[cfg(not(feature = "boxpro"))]
use oled as panel;

#[cfg(not(feature = "boxpro"))]
pub use oled::{forget_timing, set_timing, Timing};

struct Control {
    requested: bool,
    /// One bit for each reason to stay dark, `SCREEN_INHIBIT_*`.
    held_by: u32,
    /// The panel is not set up before the first request. A hold that comes
    /// earlier is only remembered.
    ready: bool,
    shown: Option<bool>,
}

static CONTROL: Mutex<Control> = Mutex::new(Control { requested: true, held_by: 0, ready: false, shown: None });

impl Control {
    fn wanted(&self) -> bool {
        self.requested && self.held_by == 0
    }

    fn apply(&mut self) {
        let on = self.wanted();
        if self.ready && self.shown != Some(on) {
            panel::show(on);
            self.shown = Some(on);
            if on {
                // The log tells how long the pilot waits for a picture.
                static FIRST: std::sync::Once = std::sync::Once::new();
                FIRST.call_once(|| {
                    let ms = hdhero_common::time::monotonic_ms();
                    crate::log::info!("start: the screens are on, {ms} ms after the kernel");
                });
            }
        }
    }
}

/// Ask for the screens to be on or off.
pub fn show(on: bool) {
    let mut control = CONTROL.lock().unwrap();
    control.requested = on;
    control.ready = true;
    control.apply();
}

/// Keep the screens dark, or stop doing so, for these reasons.
pub fn hold(reasons: u32, held: bool) {
    if reasons != 0 {
        let mut control = CONTROL.lock().unwrap();
        if held {
            control.held_by |= reasons;
        } else {
            control.held_by &= !reasons;
        }
        control.apply();
    }
}

#[no_mangle]
extern "C" fn screen_set_inhibited(reasons: u32, held: bool) {
    hold(reasons, held);
}

/// Whether all these reasons hold the screen dark.
#[no_mangle]
extern "C" fn screen_inhibit_active(reasons: u32) -> bool {
    reasons != 0 && CONTROL.lock().unwrap().held_by & reasons == reasons
}

#[no_mangle]
extern "C" fn screen_effective_on() -> bool {
    let control = CONTROL.lock().unwrap();
    if control.ready {
        control.shown.unwrap_or(false)
    } else {
        control.wanted()
    }
}

/// From 0 to 12.
pub fn set_brightness(level: u8) {
    panel::set_brightness(level);
}

/// Set the panels up, and leave them dark and without a test picture until a source
/// turns them on.
#[cfg(feature = "goggle2")]
pub fn start_dark() {
    oled::start_up();
    show(false);
    oled::choose_pattern(0);
}

unsafe extern "C" fn start_up() {
    panel::start_up();
}

unsafe extern "C" fn display(on: bool) {
    show(on);
}

unsafe extern "C" fn brightness(level: u8) {
    set_brightness(level);
}

/// A test picture instead of the video. 0: color bars, 1: grid, 2: black,
/// 3: white, 4: start screen.
unsafe extern "C" fn pattern(enable: bool, picture: u8, speed: u8) {
    panel::set_pattern(u8::from(enable) | (picture & 7) << 1 | speed << 4);
}

/// For the C side.
#[no_mangle]
static screen: Shared<ffi::screen_t> = Shared::new(ffi::screen_t {
    start_up: Some(start_up),
    display: Some(display),
    brightness: Some(brightness),
    pattern: Some(pattern),
});
