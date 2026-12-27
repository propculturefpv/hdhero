//! Values that come from C.

use std::ffi::{c_char, CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// # Safety
/// `text` must point to a C string that lives as long as the result is used.
pub unsafe fn bytes<'a>(text: *const c_char) -> &'a [u8] {
    // SAFETY: promised by the caller.
    unsafe { CStr::from_ptr(text) }.to_bytes()
}

/// # Safety
/// `text` must point to a C string.
pub unsafe fn path(text: *const c_char) -> PathBuf {
    // SAFETY: promised by the caller.
    OsStr::from_bytes(unsafe { bytes(text) }).into()
}
