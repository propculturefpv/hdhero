//! The part of the app, `HDZGOGGLE`, that is Rust already.
//!
//! The C side calls the `extern "C"` functions at the end of each module. Their
//! declarations are in the header of the same name under `src/`. Such a function
//! goes away once its last C caller is Rust.

mod battery;
mod c;
mod driver;
mod dvr;
mod elrs;
#[cfg(feature = "emulator")]
mod emulator;
mod esp_port;
/// Generated from the C headers by `bindings.sh`, with the names they have there.
/// `libc` announces that `time_t` will grow to 64 bits. The goggles' does not.
#[allow(
    clippy::all,
    dead_code,
    deprecated,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unused_imports
)]
mod ffi;
mod head_tracker;
mod input;
mod language;
mod log;
mod lvgl;
mod osd;
mod osd_packets;
mod paths;
mod player;
mod scan;
mod self_test;
mod settings;
mod shared;
mod sleep;
mod sources;
#[cfg(not(feature = "goggle"))]
mod spectrum;
mod start;
mod startup_screen;
mod state;
mod telemetry;
mod ui;
mod util;
mod watch;
