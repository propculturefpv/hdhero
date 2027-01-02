//! For the tests in C. The functions are shared with the web page.

use std::ffi::c_char;

pub use hdhero_common::clip_files::{delete, rename};

use crate::c;

#[no_mangle]
unsafe extern "C" fn clip_files_delete(dir: *const c_char, name: *const c_char) -> bool {
    // SAFETY: the caller passes C strings.
    unsafe { delete(&c::path(dir), c::path(name).as_os_str()) }
}

#[no_mangle]
unsafe extern "C" fn clip_files_rename(dir: *const c_char, name: *const c_char, new_name: *const c_char) -> bool {
    // SAFETY: the caller passes C strings.
    unsafe { rename(&c::path(dir), c::path(name).as_os_str(), c::path(new_name).as_os_str()) }
}
