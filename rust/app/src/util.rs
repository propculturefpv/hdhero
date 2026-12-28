//! Small helpers. The C side sees them through the headers in `src/util`.

pub mod clip_files;
mod filesystem;
pub mod math;
mod quote;
mod random_password;
mod sdcard;
mod system;
mod time;
mod update_monitor;
mod wav_info;

pub use filesystem::{same_content, write_text};
pub use quote::quote;
pub use random_password::{random_bytes, random_password};
pub use system::execute;
#[cfg(not(feature = "goggle"))]
pub use system::shell;
pub use time::{time_ms, time_s};
pub use update_monitor::{still_incomplete, Progress, UpdateResult};
pub use wav_info::wav_duration_ms;

/// The whole number that a text starts with, like C's `atoi`: 0 if there is none.
pub fn leading_number(text: &str) -> i32 {
    let text = text.trim_ascii_start();
    let sign = text.starts_with(['-', '+']) as usize;
    let digits = text[sign..].bytes().take_while(u8::is_ascii_digit).count();
    text[..sign + digits].parse().unwrap_or(0)
}

#[test]
fn numbers_like_atoi() {
    let texts = ["12", " 7\n", "-3x", "+4", "x1", "", "-", "99999999999"];
    assert_eq!(texts.map(leading_number), [12, 7, -3, 4, 0, 0, 0, 0]);
}
