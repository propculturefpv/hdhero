//! System V message queues: small typed wrappers around msgsnd and msgrcv.

use std::io::{Error, Result};
use std::mem::{size_of, MaybeUninit};

/// A message as the kernel wants it: a C `long` type, then plain data.
///
/// # Safety
/// The struct must be `repr(C)`, start with a `c_long`, have no padding, and be
/// valid for every bit pattern.
pub unsafe trait Message: Copy {
    const PAYLOAD: usize = size_of::<Self>() - size_of::<libc::c_long>();
}

/// For `receive`: cut a message that is too long, instead of leaving it there.
pub const TRUNCATE: libc::c_int = libc::MSG_NOERROR;

pub fn open(key: libc::key_t, flags: libc::c_int) -> Result<libc::c_int> {
    // SAFETY: no pointers.
    match unsafe { libc::msgget(key, flags) } {
        -1 => Err(Error::last_os_error()),
        queue => Ok(queue),
    }
}

pub fn send<M: Message>(queue: libc::c_int, message: &M) -> Result<()> {
    // SAFETY: Message promises the layout, and PAYLOAD stays inside it.
    let result = unsafe { libc::msgsnd(queue, (message as *const M).cast(), M::PAYLOAD, libc::IPC_NOWAIT) };
    if result == -1 {
        Err(Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Take one message of this type without waiting. Also says how long it was.
pub fn receive<M: Message>(queue: libc::c_int, kind: libc::c_long, flags: libc::c_int) -> Result<(M, usize)> {
    let mut message = MaybeUninit::<M>::zeroed();
    // SAFETY: the buffer holds the type and PAYLOAD bytes.
    let n = unsafe { libc::msgrcv(queue, message.as_mut_ptr().cast(), M::PAYLOAD, kind, libc::IPC_NOWAIT | flags) };
    if n < 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: zeroed first, and valid for every bit pattern.
    Ok((unsafe { message.assume_init() }, n as usize))
}

pub fn remove(queue: libc::c_int) -> Result<()> {
    // SAFETY: IPC_RMID ignores the pointer.
    match unsafe { libc::msgctl(queue, libc::IPC_RMID, std::ptr::null_mut()) } {
        -1 => Err(Error::last_os_error()),
        _ => Ok(()),
    }
}

/// Owner and permission bits.
pub fn owner(queue: libc::c_int) -> Result<(libc::uid_t, u32)> {
    let mut info = MaybeUninit::<libc::msqid_ds>::zeroed();
    // SAFETY: the pointer is valid for the kernel to fill in.
    if unsafe { libc::msgctl(queue, libc::IPC_STAT, info.as_mut_ptr()) } == -1 {
        return Err(Error::last_os_error());
    }
    // SAFETY: filled in by the kernel.
    let info = unsafe { info.assume_init() };
    Ok((info.msg_perm.uid, info.msg_perm.mode as u32 & 0o777))
}
