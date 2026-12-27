//! Diagnostic log on standard output, and for the app also in a file.
//!
//! A slow or full console or card must never hold up a recording or a menu:
//! callers only copy into bounded buffers, and a worker thread writes them out
//! once a second.

use std::fmt::Arguments;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Buffer {
    text: Vec<u8>,
    capacity: usize,
    dropped: usize,
}

impl Buffer {
    const fn new(capacity: usize) -> Self {
        Self { text: Vec::new(), capacity, dropped: 0 }
    }

    /// If it is full, what is in there goes, as the newest lines matter most.
    fn add(&mut self, line: &[u8]) {
        if self.text.len() + line.len() > self.capacity {
            self.dropped += self.text.len();
            self.text.clear();
        }
        self.text.extend_from_slice(line);
    }

    fn take(&mut self) -> Vec<u8> {
        let text = std::mem::take(&mut self.text);
        match std::mem::take(&mut self.dropped) {
            0 => text,
            n => [format!("[logger] dropped {n} bytes (buffer full or write failed)\n").as_bytes(), &text].concat(),
        }
    }
}

static CONSOLE: Mutex<Buffer> = Mutex::new(Buffer::new(64 * 1024));
/// What the file still has to get. Kept from the start, as the card comes later.
static FOR_FILE: Mutex<Buffer> = Mutex::new(Buffer::new(1024 * 1024));
/// Never lock a buffer for longer than a copy, and so never while writing.
static FILE: Mutex<Option<File>> = Mutex::new(None);
static HAS_FILE: AtomicBool = AtomicBool::new(false);
static KEEPS_FILE: AtomicBool = AtomicBool::new(false);
static WORKER: OnceLock<bool> = OnceLock::new();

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
    let name = match level {
        Level::Debug => "DEBUG",
        Level::Info => "INFO",
        Level::Warn => "WARN",
        Level::Error => "ERROR",
    };
    let file = file.rsplit('/').next().unwrap_or(file);
    write_line(name, format_args!("{file}:{line}"), message.to_string().as_bytes());
}

pub fn write_line(level: &str, place: Arguments, message: &[u8]) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let head = format!("{}.{:03} [{level}][{place}] ", utc(now.as_secs() as i64), now.subsec_millis());
    let line = [head.as_bytes(), message, b"\r\n"].concat();
    if !has_worker() {
        put(&mut std::io::stdout(), &line);
        return;
    }
    if KEEPS_FILE.load(Relaxed) {
        FOR_FILE.lock().unwrap().add(&line);
    }
    CONSOLE.lock().unwrap().add(&line);
}

fn has_worker() -> bool {
    *WORKER.get_or_init(|| {
        let worker = || loop {
            flush();
            std::thread::sleep(Duration::from_secs(1));
        };
        std::thread::Builder::new().name("log".into()).spawn(worker).is_ok()
    })
}

/// Also keep all lines from now on for `open_file`.
pub fn keep_for_file() {
    KEEPS_FILE.store(true, Relaxed);
}

/// Add to this file, and no longer to the one before.
pub fn open_file(path: &Path) -> bool {
    // A program started by the app does not get the file, as Rust closes it there.
    // Otherwise the card would stay busy.
    let Some(file) = has_worker().then(|| File::options().append(true).create(true).open(path).ok()).flatten() else {
        return false;
    };
    let mut current = FILE.lock().unwrap();
    *current = Some(file);
    HAS_FILE.store(true, Relaxed);
    true
}

/// What was not written yet waits for the next file.
pub fn close_file() {
    let mut current = FILE.lock().unwrap();
    *current = None;
    HAS_FILE.store(false, Relaxed);
}

/// Never waits for the card.
pub fn has_file() -> bool {
    HAS_FILE.load(Relaxed)
}

/// Write out what is waiting. Also call this before the process ends.
pub fn flush() {
    write_out(&CONSOLE, &mut std::io::stdout());
    if let Some(file) = &mut *FILE.lock().unwrap() {
        write_out(&FOR_FILE, file);
    }
}

fn write_out(buffer: &Mutex<Buffer>, out: &mut impl Write) {
    let text = buffer.lock().unwrap().take();
    let lost = put(out, &text);
    if lost > 0 {
        buffer.lock().unwrap().dropped += lost;
    }
}

/// How many bytes could not be written.
fn put(out: &mut impl Write, mut text: &[u8]) -> usize {
    while !text.is_empty() {
        match out.write(text) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Ok(0) | Err(_) => break,
            Ok(n) => text = &text[n..],
        }
    }
    let _ = out.flush();
    text.len()
}

fn utc(seconds: i64) -> String {
    let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: both pointers are valid; a failed call leaves zeros behind.
    let tm = unsafe {
        libc::gmtime_r(&(seconds as _), tm.as_mut_ptr());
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
