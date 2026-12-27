//! Writes to the app's log. That is still C (`lib/log`), so both halves of the
//! app share one file and one order.

use std::fmt::Arguments;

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
    use std::ffi::{c_char, c_int, CString};
    extern "C" {
        fn log_printf(
            file: *const c_char,
            func: *const c_char,
            line: c_int,
            level: c_int,
            fmt: *const c_char,
            ...
        ) -> c_int;
    }
    let text = |text: String| CString::new(text.replace('\0', "")).unwrap_or_default();
    let module = module.rsplit("::").next().unwrap_or(module);
    let (file, module, message) = (text(file.into()), text(module.into()), text(message.to_string()));
    // SAFETY: all are C strings, and the format takes exactly one.
    unsafe {
        log_printf(file.as_ptr(), module.as_ptr(), line as c_int, level as c_int, c"%s".as_ptr(), message.as_ptr())
    };
}

#[cfg(test)]
pub fn write(level: Level, file: &str, _module: &str, line: u32, message: Arguments) {
    println!("{} {file}:{line} {message}", level as i32);
}
