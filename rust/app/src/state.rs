//! What the whole app knows about itself. See `src/core/common.hh`.

use std::ffi::c_int;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

use crate::shared::Shared;

/// The last key that was pressed, `DIAL_KEY_*` or `RIGHT_KEY_*`.
#[no_mangle]
pub static g_key: AtomicI32 = AtomicI32::new(0);
/// 0: starting, 1: ready, -1: a key was pressed while starting.
#[no_mangle]
static g_init_done: AtomicI32 = AtomicI32::new(0);
/// 0: started without a card, 1: with a card, -1: dealt with.
#[no_mangle]
static g_bootup_sdcard_state: AtomicI32 = AtomicI32::new(0);
/// Every LVGL call needs this.
#[no_mangle]
static lvgl_mutex: Shared<libc::pthread_mutex_t> = Shared::new(libc::PTHREAD_MUTEX_INITIALIZER);

/// Which boards the goggles have. The voltage converter tells them apart.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(i32)]
pub enum Revision {
    Unknown,
    First,
    Second,
}

static REVISION: AtomicI32 = AtomicI32::new(Revision::Unknown as i32);

pub fn revision() -> Revision {
    match REVISION.load(Relaxed) {
        0 => Revision::Unknown,
        1 => Revision::First,
        _ => Revision::Second,
    }
}

/// It never goes back to an earlier one.
pub fn set_revision(revision: Revision) {
    REVISION.fetch_max(revision as i32, Relaxed);
}

#[no_mangle]
extern "C" fn getHwRevision() -> c_int {
    REVISION.load(Relaxed)
}
