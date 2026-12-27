//! What the HD Hero programs share. The C app still speaks the same message
//! layouts and file formats (`lib/log`, `lib/minIni`).

pub mod control;
pub mod gogglemsg;
pub mod ini;
pub mod lock;
pub mod log;
pub mod record_conf;
pub mod share;
mod sysv;
pub mod time;
pub mod trace;
