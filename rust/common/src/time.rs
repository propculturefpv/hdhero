//! Clocks, and the local time that file names and log lines use.

use std::mem::MaybeUninit;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
}

impl LocalTime {
    pub fn now() -> Self {
        Self::at(now())
    }

    pub fn at(seconds: libc::time_t) -> Self {
        let mut tm = MaybeUninit::<libc::tm>::zeroed();
        // SAFETY: both pointers are valid; a failed call leaves zeros behind.
        let tm = unsafe {
            libc::localtime_r(&seconds, tm.as_mut_ptr());
            tm.assume_init()
        };
        Self {
            year: tm.tm_year + 1900,
            month: tm.tm_mon + 1,
            day: tm.tm_mday,
            hour: tm.tm_hour,
            minute: tm.tm_min,
            second: tm.tm_sec,
        }
    }

    /// `2026-01-31`
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `2026-01-31 23:59:59`
    pub fn stamp(&self) -> String {
        format!("{} {:02}:{:02}:{:02}", self.date(), self.hour, self.minute, self.second)
    }
}

/// Seconds since 1970, as the C library counts them.
pub fn now() -> libc::time_t {
    // SAFETY: a null pointer asks for the return value only.
    unsafe { libc::time(std::ptr::null_mut()) }
}

/// Milliseconds since boot. Wraps after 49 days, so only subtract
/// (`wrapping_sub`), never compare.
pub fn tick_ms() -> u32 {
    let mut ts = MaybeUninit::<libc::timespec>::zeroed();
    // SAFETY: the pointer is valid, and CLOCK_MONOTONIC cannot fail.
    let ts = unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, ts.as_mut_ptr());
        ts.assume_init()
    };
    (ts.tv_sec as u32).wrapping_mul(1000).wrapping_add(ts.tv_nsec as u32 / 1_000_000)
}
