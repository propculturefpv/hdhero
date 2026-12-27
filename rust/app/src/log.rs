//! Writes to the app's log, for both halves of the app. C comes through
//! `log_printf` in `lib/log`, which only does what Rust cannot: a function that
//! takes any number of arguments.

use std::ffi::{c_char, c_int, CStr};
use std::fmt::Arguments;

use hdhero_common::log;

#[derive(Clone, Copy)]
#[repr(i32)]
pub enum Level {
    Debug = -2,
    Info = 0,
    Warn = 1,
    Error = 2,
}

macro_rules! debug { ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Debug, file!(), module_path!(), line!(), format_args!($($arg)*)) } }
macro_rules! info { ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Info, file!(), module_path!(), line!(), format_args!($($arg)*)) } }
macro_rules! warning { ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Warn, file!(), module_path!(), line!(), format_args!($($arg)*)) } }
macro_rules! error { ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Error, file!(), module_path!(), line!(), format_args!($($arg)*)) } }
pub(crate) use {debug, error, info, warning};

#[cfg(not(test))]
pub fn write(level: Level, file: &str, module: &str, line: u32, message: Arguments) {
    use std::ffi::CString;
    let text = |text: String| CString::new(text.replace('\0', "")).unwrap_or_default();
    let module = module.rsplit("::").next().unwrap_or(module);
    let (file, module, message) = (text(file.into()), text(module.into()), text(message.to_string()));
    // Through `ffi`, as the C tests listen there.
    // SAFETY: all are C strings.
    unsafe {
        crate::ffi::log_line(file.as_ptr(), module.as_ptr(), line as c_int, level as c_int, message.as_ptr());
    }
}

#[cfg(test)]
pub fn write(level: Level, file: &str, _module: &str, line: u32, message: Arguments) {
    println!("{} {file}:{line} {message}", level as i32);
}

/// # Safety
/// All must be C strings.
#[no_mangle]
unsafe extern "C" fn log_line(
    file: *const c_char,
    function: *const c_char,
    line: c_int,
    level: c_int,
    message: *const c_char,
) {
    // SAFETY: promised by the caller.
    let [file, function, message] = [file, function, message].map(|text| unsafe { CStr::from_ptr(text) });
    let (file, function) = (file.to_string_lossy(), function.to_string_lossy());
    let file = file.rsplit('/').next().unwrap_or(&file);
    let level = match level {
        -2 => "DEBUG",
        -1 => "VERBOSE",
        0 => "INFO",
        1 => "WARN",
        2 => "ERROR",
        _ => "FATAL",
    };
    log::keep_for_file();
    log::write_line(level, format_args!("{file}:{function}:{line}"), message.to_bytes());
}

#[no_mangle]
extern "C" fn log_file_opened() -> bool {
    log::has_file()
}

/// # Safety
/// `path` must be a C string.
#[no_mangle]
unsafe extern "C" fn log_file_open(path: *const c_char) -> bool {
    // SAFETY: promised by the caller.
    log::open_file(&unsafe { crate::c::path(path) })
}

#[no_mangle]
extern "C" fn log_file_close() {
    log::close_file();
}
