//! Sleep: the screens and receivers are off, and the fans turn slowly.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

use crate::driver::{beep, fans, hardware, rtc6715, screen};
use crate::ffi::{self, app_state_t, g_setting};
use crate::log::info;
use crate::util::time_ms;

#[no_mangle]
pub static isSleeping: AtomicBool = AtomicBool::new(false);

struct Before {
    state: app_state_t,
    auto_mode: bool,
    speeds: ffi::fan_speed_t,
}

static BEFORE: Mutex<Option<Before>> = Mutex::new(None);
static REMINDER: Mutex<Reminder> = Mutex::new(Reminder { last_ms: 0 });

/// True if a recording has to end first. Then `go_on` runs after that.
fn waits_for_recorder(go_on: unsafe extern "C" fn(usize)) -> bool {
    // SAFETY: the function may run at any time on the main thread, as this does.
    unsafe { ffi::dvr_defer_transition(Some(go_on), 0) }
}

unsafe extern "C" fn go_to_sleep_after_recording(_: usize) {
    go_sleep();
}

#[no_mangle]
extern "C" fn go_sleep() {
    if waits_for_recorder(go_to_sleep_after_recording) {
        return;
    }
    info!("Going to sleep");
    #[cfg(not(feature = "goggle"))]
    crate::spectrum::spectrum_stop();
    // SAFETY: the main thread owns the app's state and the settings.
    let before = unsafe {
        let state = ffi::g_app_state;
        ffi::app_state_push(ffi::APP_STATE_SLEEP);
        ffi::dvr_update_vi_conf(if cfg!(feature = "boxpro") { ffi::VR_720P60 } else { ffi::VR_1080P30 });
        Before { state, auto_mode: g_setting.fans.auto_mode, speeds: fans::speeds() }
    };
    screen::hold(ffi::SCREEN_INHIBIT_SLEEP, true);
    hardware::HDZero_Close();
    if cfg!(feature = "goggle2") {
        hardware::Analog_Module_Power(false);
    } else if crate::state::revision() == crate::state::Revision::Second {
        crate::driver::dm5680::analog_module_power(false);
    }
    rtc6715::power_off();

    let (top, side) = (ffi::MIN_FAN_TOP as u8, ffi::MIN_FAN_SIDE as u8);
    // SAFETY: as above.
    unsafe {
        g_setting.fans.top_speed = top;
        (g_setting.fans.left_speed, g_setting.fans.right_speed) = (side, side);
        g_setting.fans.auto_mode = false;
    }
    fans::fans_top_setspeed(top);
    fans::fans_left_setspeed(side);
    fans::fans_right_setspeed(side);
    *BEFORE.lock().unwrap() = Some(before);
    isSleeping.store(true, Relaxed);
    REMINDER.lock().unwrap().last_ms = time_ms();
}

unsafe extern "C" fn wake_up_after_recording(_: usize) {
    wake_up();
}

#[no_mangle]
extern "C" fn wake_up() {
    if waits_for_recorder(wake_up_after_recording) {
        return;
    }
    let Some(Before { state, auto_mode, speeds }) = BEFORE.lock().unwrap().take() else { return };
    info!("Waking up");
    isSleeping.store(false, Relaxed);
    screen::hold(ffi::SCREEN_INHIBIT_SLEEP, false);
    if cfg!(not(feature = "goggle2")) {
        hardware::Analog_Module_Power(true);
    }
    // SAFETY: as above. The menu code takes no lock.
    unsafe {
        g_setting.fans.top_speed = speeds.top;
        (g_setting.fans.left_speed, g_setting.fans.right_speed) = (speeds.left, speeds.right);
        g_setting.fans.auto_mode = auto_mode;
        fans::fans_right_setspeed(speeds.right);
        fans::fans_left_setspeed(speeds.left);
        fans::fans_top_setspeed(speeds.top);

        ffi::app_state_push(state);
        // Video comes back by way of the menu. Until then the module stays off, or
        // Auto would turn it on, off and on again.
        if cfg!(feature = "goggle2") && state != ffi::APP_STATE_VIDEO {
            hardware::Analog_Module_Power(false);
        }
        if state == ffi::APP_STATE_SUBMENU {
            ffi::submenu_exit();
        } else if state == ffi::APP_STATE_VIDEO {
            ffi::app_switch_to_menu(); // Its progress bar is needed.
            ffi::app_state_push(state); // That was the main menu's.
            ffi::app_exit_menu();
        }
    }
}

/// Goggles that sleep beep now and then, so that they are not left on.
struct Reminder {
    last_ms: u32,
}

impl Reminder {
    fn is_due(&mut self, now_ms: u32) -> bool {
        let due = now_ms.wrapping_sub(self.last_ms) >= ffi::SLEEP_BEEP_INTERVAL_MS;
        if due {
            self.last_ms = now_ms;
        }
        due
    }
}

/// The main loop calls this in every pass, at whatever pace that is.
#[no_mangle]
extern "C" fn sleep_reminder() {
    if isSleeping.load(Relaxed) && REMINDER.lock().unwrap().is_due(time_ms()) {
        beep::beep_dur(ffi::BEEP_VERY_SHORT as i32);
    }
}

#[test]
fn beeps_by_the_clock_and_not_by_the_loop() {
    let beeps = |pass_ms: u32, sleep_ms: u32| {
        // The clock may wrap around meanwhile.
        let start = u32::MAX - 30_000;
        let mut reminder = Reminder { last_ms: start };
        let passes = (1..=sleep_ms / pass_ms).map(|pass| start.wrapping_add(pass * pass_ms));
        passes.filter(|&now| reminder.is_due(now)).count()
    };
    // A second more than a minute: each beep can be one pass late.
    assert_eq!([5, 8, 16, 33].map(|pass| beeps(pass, 61_000)), [3; 4]);
    assert_eq!(beeps(5, ffi::SLEEP_BEEP_INTERVAL_MS - 5), 0);
    assert_eq!(beeps(5, ffi::SLEEP_BEEP_INTERVAL_MS), 1);
}
