//! The menu.
//!
//! LVGL's mutex is held by whoever calls into these modules, unless a function
//! says that any thread may call it.

#[cfg(not(feature = "goggle"))]
mod analog_rssi;
mod app;
mod audio;
mod clip_player;
mod clock;
mod display;
mod elrs;
mod exports;
mod fans;
mod focus_chart;
mod head_tracker;
mod image_overlay;
pub mod image_settings;
mod input;
mod keyboard;
#[allow(dead_code)] // Until the last page is Rust.
pub mod look;
#[allow(dead_code)] // As above.
pub mod menu;
mod notice;
pub mod osd;
mod osd_positions;
mod playback;
mod power;
mod record;
mod scan_now;
mod sleep;
mod source;
#[cfg(not(feature = "goggle"))]
mod spectrum;
mod startup_scan;
mod status_bar;
mod storage;
pub mod style;
mod version;
#[allow(dead_code)] // As above.
pub mod widgets;
