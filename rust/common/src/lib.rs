//! What the HD Hero programs share. The C app still speaks the same message
//! layouts and file formats (`lib/log`, `lib/minIni`). The emulator also runs on
//! macOS, which has no recorder and no live stream.

pub mod clip_files;
#[cfg(unix)]
pub mod control;
#[cfg(target_os = "linux")]
pub mod gogglemsg;
pub mod ini;
pub mod lock;
pub mod log;
#[cfg(unix)]
pub mod network;
#[cfg(target_os = "linux")]
pub mod record_conf;
#[cfg(target_os = "linux")]
pub mod share;
#[cfg(target_os = "linux")]
mod sysv;
#[cfg(target_os = "macos")]
#[path = "no_sysv.rs"]
mod sysv;
pub mod time;
pub mod trace;
