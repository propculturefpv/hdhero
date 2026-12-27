//! Diagnostic log on standard output.
//!
//! A slow or full console must never hold up a recording: callers only copy
//! into a bounded buffer, and a worker thread writes it out once a second.

use std::fmt::Arguments;
use std::io::Write;
use std::sync::{Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CAPACITY: usize = 64 * 1024;

struct Buffer {
    text: Vec<u8>,
    dropped: usize,
}

static BUFFER: Mutex<Buffer> = Mutex::new(Buffer { text: Vec::new(), dropped: 0 });
static WORKER: Once = Once::new();

#[derive(Clone, Copy)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

#[macro_export]
macro_rules! debug { ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Debug, file!(), line!(), format_args!($($arg)*)) } }
#[macro_export]
macro_rules! info { ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Info, file!(), line!(), format_args!($($arg)*)) } }
#[macro_export]
macro_rules! warning { ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Warn, file!(), line!(), format_args!($($arg)*)) } }
#[macro_export]
macro_rules! error { ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Error, file!(), line!(), format_args!($($arg)*)) } }

pub fn write(level: Level, file: &str, line: u32, message: Arguments) {
    WORKER.call_once(|| {
        let _ = std::thread::Builder::new().name("log".into()).spawn(|| loop {
            flush();
            std::thread::sleep(Duration::from_secs(1));
        });
    });
    let name = match level {
        Level::Debug => "DEBUG",
        Level::Info => "INFO",
        Level::Warn => "WARN",
        Level::Error => "ERROR",
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let file = file.rsplit('/').next().unwrap_or(file);
    let text = format!(
        "{}.{:03} [{name}][{file}:{line}] {message}\r\n",
        utc(now.as_secs() as libc::time_t),
        now.subsec_millis()
    );
    let mut buffer = BUFFER.lock().unwrap();
    if buffer.text.len() + text.len() > CAPACITY {
        buffer.dropped += buffer.text.len();
        buffer.text.clear();
    }
    buffer.text.extend_from_slice(text.as_bytes());
}

/// Write out what is waiting. Also call this before the process ends.
pub fn flush() {
    let (text, dropped) = {
        let mut buffer = BUFFER.lock().unwrap();
        (std::mem::take(&mut buffer.text), std::mem::take(&mut buffer.dropped))
    };
    let mut out = std::io::stdout().lock();
    if dropped > 0 {
        let _ = writeln!(out, "[logger] dropped {dropped} bytes (buffer full)");
    }
    let _ = out.write_all(&text);
    let _ = out.flush();
}

fn utc(seconds: libc::time_t) -> String {
    let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: both pointers are valid; a failed call leaves zeros behind.
    let tm = unsafe {
        libc::gmtime_r(&seconds, tm.as_mut_ptr());
        tm.assume_init()
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}
