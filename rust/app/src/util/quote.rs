//! Text for a shell command line.

use std::ffi::{c_char, c_int};

use crate::c;

/// The text as one shell argument that means exactly itself.
pub fn quote(text: &[u8]) -> Vec<u8> {
    let mut quoted = vec![b'\''];
    for &c in text {
        match c {
            // End the quotes, add an escaped quote, and go on.
            b'\'' => quoted.extend(br"'\''"),
            c => quoted.push(c),
        }
    }
    quoted.push(b'\'');
    quoted
}

#[no_mangle]
unsafe extern "C" fn str_write_shell_arg(stream: *mut libc::FILE, text: *const c_char) -> c_int {
    if stream.is_null() || text.is_null() {
        return -1;
    }
    // SAFETY: the caller passes an open stream and a C string.
    unsafe {
        let quoted = quote(c::bytes(text));
        let written = libc::fwrite(quoted.as_ptr().cast(), 1, quoted.len(), stream);
        if written == quoted.len() {
            0
        } else {
            -1
        }
    }
}
