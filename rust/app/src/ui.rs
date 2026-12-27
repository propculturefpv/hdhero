//! The menu.
//!
//! LVGL's mutex is held by whoever calls into these modules, unless a function
//! says that any thread may call it.

mod exports;
#[allow(dead_code)] // Until the last page is Rust.
pub mod look;
#[allow(dead_code)] // As above.
pub mod menu;
pub mod style;
#[allow(dead_code)] // As above.
pub mod widgets;
