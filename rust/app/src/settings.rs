//! The settings of the app. `g_setting` is still C, in `src/core/settings.c`.

use std::ffi::{c_int, CStr};

use crate::ffi;

/// Save a number.
pub fn save(section: &CStr, key: &CStr, value: c_int) {
    // SAFETY: C strings. The library writes only to the file.
    unsafe { ffi::ini_putl(section.as_ptr(), key.as_ptr(), value.into(), ffi::SETTING_INI.as_ptr().cast()) };
}
