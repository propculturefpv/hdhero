//! Turning the screen on and off. Any part of the app can hold it dark for a
//! reason of its own, and drawing goes on meanwhile.

use std::sync::Mutex;

use crate::ffi;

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
            // SAFETY: the table of functions never changes after the start.
            if let Some(display) = unsafe { ffi::screen.display_raw } {
                // SAFETY: only one caller at a time, we hold the lock.
                unsafe { display(on) };
                self.shown = Some(on);
            }
        }
    }
}

#[no_mangle]
extern "C" fn screen_display_request(on: bool) {
    let mut control = CONTROL.lock().unwrap();
    control.requested = on;
    control.ready = true;
    control.apply();
}

#[no_mangle]
extern "C" fn screen_set_inhibited(reasons: u32, held: bool) {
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
