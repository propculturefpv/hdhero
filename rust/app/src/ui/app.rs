//! What the pages ask the rest of the app. All of it needs LVGL's mutex, which
//! whoever calls a page has.

use std::ffi::{c_char, c_int, CStr, CString};

use crate::ffi::{self, app_state_t};
use crate::settings;

macro_rules! functions {
    ($($(#[$about:meta])* $name:ident($($argument:ident: $type:ty),*) $(-> $result:ty)? => $function:ident;)*) => {$(
        $(#[$about])*
        pub fn $name($($argument: $type),*) $(-> $result)? {
            // SAFETY: the mutex is held, and there are no pointers.
            unsafe { ffi::$function($($argument),*) }
        }
    )*};
}

functions! {
    /// `APP_STATE_*`: decides what the dial and the buttons do.
    go_to(state: app_state_t) => app_state_push;
    /// Back to the list of pages.
    leave_page() => submenu_exit;
    /// Shift the picture a little from time to time, to spare the OLEDs.
    orbit(on: bool) => lvgl_screen_orbit;
    sleep() => go_sleep;
}

/// Draw what is on the screen now, before something that takes long.
pub fn draw() {
    // SAFETY: as above.
    unsafe { ffi::lv_timer_handler() };
}

/// Let the rest of the app draw while this waits for something. The caller has
/// LVGL's mutex, and has it again afterwards.
pub fn without_lock<T>(wait: impl FnOnce() -> T) -> T {
    // SAFETY: this thread holds it.
    unsafe { libc::pthread_mutex_unlock((&raw mut ffi::lvgl_mutex).cast()) };
    let result = wait();
    // SAFETY: as above, and now it does not.
    unsafe { libc::pthread_mutex_lock((&raw mut ffi::lvgl_mutex).cast()) };
    result
}

/// Run a shell command, and wait for it. The answer is not 0 if it failed.
pub fn execute(command: &str) -> c_int {
    CString::new(command).map_or(-1, |command| {
        extern "C" {
            fn system_exec(command: *const c_char) -> c_int;
        }
        // SAFETY: a C string. Any thread may call it.
        unsafe { system_exec(command.as_ptr()) }
    })
}

/// Run a script, and put what it prints into the log.
pub fn run_script(path: &CStr) {
    extern "C" {
        fn system_script(command: *const c_char) -> c_int;
    }
    // SAFETY: a C string. Any thread may call it.
    unsafe { system_script(path.as_ptr()) };
}

pub fn state() -> app_state_t {
    // SAFETY: a plain number.
    unsafe { (&raw const ffi::g_app_state).read_volatile() }
}

/// The dial changes the value of a row, instead of the row.
pub fn is_changing_value() -> bool {
    state() == ffi::APP_STATE_SUBMENU_ITEM_FOCUSED
}

pub fn change_value() {
    go_to(ffi::APP_STATE_SUBMENU_ITEM_FOCUSED);
}

pub fn select_row() {
    go_to(ffi::APP_STATE_SUBMENU);
}

/// `SOURCE_*`
pub fn source() -> ffi::source_t {
    // SAFETY: a plain number.
    unsafe { (&raw const ffi::g_source_info.source).read_volatile() }
}

/// Leave the menu for the picture of the source.
pub fn show_source() {
    let source = source();
    // SAFETY: the mutex is held.
    unsafe {
        match source {
            ffi::SOURCE_HDZERO => {
                (&raw mut ffi::progress_bar.start).write_volatile(1);
                ffi::HDZero_open(ffi::hdzero_effective_bw().into());
                ffi::app_switch_to_hdzero(true);
            }
            ffi::SOURCE_HDMI_IN => ffi::app_switch_to_hdmi_in(),
            _ => ffi::app_switch_to_analog(source == ffi::SOURCE_AV_IN),
        }
    }
}

/// 1 or -1: which way the dial changes a number.
pub fn step(key: u8) -> i32 {
    match u32::from(key) {
        ffi::DIAL_KEY_DOWN => 1,
        ffi::DIAL_KEY_UP => -1,
        _ => 0,
    }
}

/// What `save_setting!` can save.
pub trait Save {
    fn save(self, section: &CStr, key: &CStr);
}

impl Save for bool {
    fn save(self, section: &CStr, key: &CStr) {
        settings::save_bool(section, key, self);
    }
}

macro_rules! save_numbers {
    ($($type:ty)*) => {$(
        impl Save for $type {
            fn save(self, section: &CStr, key: &CStr) {
                settings::save(section, key, self as c_int);
            }
        }
    )*};
}

save_numbers!(u8 u16 u32 i32);

/// A name in the program as a C string.
pub const fn c_name(name: &'static str) -> &'static CStr {
    match CStr::from_bytes_with_nul(name.as_bytes()) {
        Ok(name) => name,
        Err(_) => c"",
    }
}

/// `setting!(section.name)`
macro_rules! setting {
    ($($part:tt)+) => {
        // SAFETY: a plain value. The other threads use it in the same way.
        unsafe { (&raw const $crate::ffi::g_setting.$($part)+).read_volatile() }
    };
}

/// `set_setting!(section.name = value)`, only until the goggles are turned off.
macro_rules! set_setting {
    ($section:ident.$name:ident = $value:expr) => {{
        let value = $value;
        // SAFETY: as above.
        unsafe { (&raw mut $crate::ffi::g_setting.$section.$name).write_volatile(value) }
    }};
}

/// `save_setting!(section.name = value)`, also on the goggles, where it can have
/// another name: `section.name as c"other_name" = value`.
macro_rules! save_setting {
    ($section:ident.$name:ident = $value:expr) => {
        save_setting!(@ $section.$name, $crate::ui::app::c_name(concat!(stringify!($name), "\0")), $value)
    };
    ($section:ident.$name:ident as $key:literal = $value:expr) => {
        save_setting!(@ $section.$name, $key, $value)
    };
    (@ $section:ident.$name:ident, $key:expr, $value:expr) => {{
        let value = $value;
        $crate::ui::app::set_setting!($section.$name = value);
        $crate::ui::app::Save::save(value, $crate::ui::app::c_name(concat!(stringify!($section), "\0")), $key);
    }};
}

pub(crate) use {save_setting, set_setting, setting};
