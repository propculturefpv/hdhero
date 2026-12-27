//! The part of the app, `HDZGOGGLE`, that is Rust already.
//!
//! The C side calls the `extern "C"` functions at the end of each module. Their
//! declarations are in the header of the same name under `src/`. Such a function
//! goes away once its last C caller is Rust.

mod c;
mod log;
mod paths;
mod util;
