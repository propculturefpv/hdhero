//! The menu.
//!
//! LVGL's mutex is held by whoever calls into these modules, unless a function
//! says that any thread may call it.

#[cfg(not(feature = "goggle"))]
mod analog_rssi;
mod app;
mod exports;
mod fans;
mod focus_chart;
mod head_tracker;
pub mod image_settings;
mod input;
#[allow(dead_code)] // Until the last page is Rust.
pub mod look;
#[allow(dead_code)] // As above.
pub mod menu;
mod notice;
pub mod osd;
mod power;
mod record;
mod sleep;
mod startup_scan;
pub mod style;
#[allow(dead_code)] // As above.
pub mod widgets;
