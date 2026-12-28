//! Passwords that are easy to read off a screen and type on a phone.

use std::ffi::c_char;
use std::fs::File;
use std::io::{self, Read};

/// 32 characters, so every random byte maps evenly. No i, l, o or 0.
const ALPHABET: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz123456789";

pub fn random_bytes(bytes: &mut [u8]) -> io::Result<()> {
    File::open("/dev/urandom")?.read_exact(bytes)
}

fn random_text(length: usize) -> io::Result<Vec<u8>> {
    let mut text = vec![0; length];
    random_bytes(&mut text)?;
    text.iter_mut().for_each(|c| *c = ALPHABET[usize::from(*c % 32)]);
    Ok(text)
}

/// Fills the buffer with a C string. False, with `buffer` untouched, if there is no
/// source of random numbers.
pub fn random_password(buffer: &mut [c_char]) -> bool {
    let Some(last) = buffer.len().checked_sub(1) else { return false };
    let Ok(text) = random_text(last) else { return false };
    buffer.iter_mut().zip(text.into_iter().chain([0])).for_each(|(to, from)| *to = from as c_char);
    true
}

#[test]
fn passwords_differ_and_can_be_typed() {
    let (a, b) = (random_text(64).unwrap(), random_text(64).unwrap());
    assert!(a != b && a.len() == 64 && a.iter().all(|c| ALPHABET.contains(c)));
}
