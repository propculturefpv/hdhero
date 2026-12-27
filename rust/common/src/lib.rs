//! What the HD Hero programs share. The message layouts and file formats here
//! are also spoken by the C app (`lib/log`, `src/record/appmsg.h` before this).

pub mod control;
pub mod gogglemsg;
pub mod ini;
pub mod log;
mod sysv;
pub mod time;
pub mod trace;
