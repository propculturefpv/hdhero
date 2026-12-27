//! Timers. They do not notice when the pilot or a backpack sets the clock.

use std::sync::OnceLock;

use hdhero_common::time::monotonic_ms;

/// Milliseconds since the first call.
#[no_mangle]
pub extern "C" fn time_ms() -> u32 {
    static START: OnceLock<u64> = OnceLock::new();
    let now = monotonic_ms();
    now.saturating_sub(*START.get_or_init(|| now)) as u32
}

/// Seconds since boot. Never 0, so that 0 can mean "not set".
#[no_mangle]
pub extern "C" fn time_s() -> u32 {
    (monotonic_ms() / 1000 + 1) as u32
}
