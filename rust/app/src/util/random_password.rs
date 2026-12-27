//! Passwords that are easy to read off a screen and type on a phone.

use std::ffi::c_char;
use std::fs::File;
use std::io::{self, Read};

/// 32 characters, so every random byte maps evenly. No i, l, o or 0.
const ALPHABET: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz123456789";

fn random_text(length: usize) -> io::Result<Vec<u8>> {
    let mut text = vec![0; length];
    File::open("/dev/urandom")?.read_exact(&mut text)?;
    text.iter_mut().for_each(|c| *c = ALPHABET[usize::from(*c % 32)]);
    Ok(text)
}

/// False, with `buffer` untouched, if there is no source of random numbers.
#[no_mangle]
unsafe extern "C" fn random_password(buffer: *mut c_char, size: usize) -> bool {
    if !(2..=65).contains(&size) {
        return false;
    }
    let Ok(text) = random_text(size - 1) else { return false };
    // SAFETY: the caller passes a buffer of `size` bytes.
    unsafe {
        buffer.copy_from_nonoverlapping(text.as_ptr().cast(), text.len());
        *buffer.add(text.len()) = 0;
    }
    true
}

#[test]
fn passwords_differ_and_can_be_typed() {
    let (a, b) = (random_text(64).unwrap(), random_text(64).unwrap());
    assert!(a != b && a.len() == 64 && a.iter().all(|c| ALPHABET.contains(c)));
}
