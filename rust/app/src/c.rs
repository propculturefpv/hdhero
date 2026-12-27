//! Values that come from C.

use std::ffi::{c_char, c_int, CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// # Safety
/// `text` must point to a C string that lives as long as the result is used.
pub unsafe fn bytes<'a>(text: *const c_char) -> &'a [u8] {
    // SAFETY: promised by the caller.
    unsafe { CStr::from_ptr(text) }.to_bytes()
}

pub fn os(path: &CStr) -> &Path {
    OsStr::from_bytes(path.to_bytes()).as_ref()
}

/// # Safety
/// `text` must point to a C string.
pub unsafe fn path(text: *const c_char) -> PathBuf {
    // SAFETY: promised by the caller.
    OsStr::from_bytes(unsafe { bytes(text) }).into()
}

/// Like `snprintf`: cuts what does not fit, and gives the length it wanted.
///
/// # Safety
/// `buffer` must have room for `size` bytes.
pub unsafe fn put(buffer: *mut c_char, size: c_int, text: &str) -> c_int {
    if let Some(room) = usize::try_from(size).ok().and_then(|size| size.checked_sub(1)) {
        let length = text.len().min(room);
        // SAFETY: promised by the caller, and `text` is not longer.
        unsafe {
            std::ptr::copy_nonoverlapping(text.as_ptr().cast(), buffer, length);
            *buffer.add(length) = 0;
        }
    }
    text.len() as c_int
}
