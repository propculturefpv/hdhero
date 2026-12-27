//! The mutex that everyone holds who calls LVGL or switches the video source.

use crate::ffi;

pub struct Lock(());

impl Lock {
    pub fn new() -> Self {
        // SAFETY: it lives as long as the app.
        unsafe { libc::pthread_mutex_lock(&raw mut ffi::lvgl_mutex) };
        Self(())
    }

    /// None once `give_up` says so, for a thread that the holder may wait for.
    pub fn unless(give_up: impl Fn() -> bool) -> Option<Self> {
        while !give_up() {
            // SAFETY: plain numbers, and the mutex lives as long as the app.
            let result = unsafe {
                let mut until = std::mem::zeroed();
                libc::clock_gettime(libc::CLOCK_REALTIME, &mut until);
                until.tv_nsec += 100_000_000;
                if until.tv_nsec >= 1_000_000_000 {
                    until.tv_nsec -= 1_000_000_000;
                    until.tv_sec += 1;
                }
                libc::pthread_mutex_timedlock(&raw mut ffi::lvgl_mutex, &until)
            };
            if result == 0 {
                return Some(Self(()));
            }
        }
        None
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: this thread has locked it.
        unsafe { libc::pthread_mutex_unlock(&raw mut ffi::lvgl_mutex) };
    }
}
