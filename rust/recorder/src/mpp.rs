//! Small helpers around the closed media libraries ("MPP").

use hdhero_common::{debug, error};

/// What a library call returned when it did not return 0.
pub type Code = i32;

/// "No channel" and "no device".
pub const NONE: i32 = -1;

pub fn check(what: &str, code: Code) -> Result<(), Code> {
    if code == 0 {
        return Ok(());
    }
    error!("{what} failed: {code:x}");
    Err(code)
}

/// Channels have fixed numbers and may be in use, so try them in order.
pub fn first_free(what: &str, count: i32, create: impl Fn(i32) -> Code) -> Result<i32, Code> {
    let mut last = NONE;
    for channel in 0..count {
        last = create(channel);
        if last == 0 {
            debug!("{what} channel {channel} created");
            return Ok(channel);
        }
    }
    error!("no free {what} channel: {last:x}");
    Err(last)
}
