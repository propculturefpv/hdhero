//! `sysv` for macOS: no recorder runs there, so there never is a queue.

use std::io::{Error, Result};

/// # Safety
/// As in `sysv`.
pub unsafe trait Message: Copy {
    const PAYLOAD: usize = size_of::<Self>() - size_of::<libc::c_long>();
}

pub const TRUNCATE: libc::c_int = 0;

fn missing<T>() -> Result<T> {
    Err(Error::from_raw_os_error(libc::ENOENT))
}

pub fn open(_: libc::key_t, _: libc::c_int) -> Result<libc::c_int> {
    missing()
}

pub fn send<M: Message>(_: libc::c_int, _: &M) -> Result<()> {
    missing()
}

pub fn receive<M: Message>(_: libc::c_int, _: libc::c_long, _: libc::c_int) -> Result<(M, usize)> {
    missing()
}

pub fn remove(_: libc::c_int) -> Result<()> {
    missing()
}

pub fn owner(_: libc::c_int) -> Result<(libc::uid_t, u32)> {
    missing()
}
