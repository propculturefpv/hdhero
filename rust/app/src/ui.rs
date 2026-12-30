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
mod fans;
mod focus_chart;
mod head_tracker;
mod image_overlay;
pub mod image_settings;
mod input;
mod keyboard;
pub mod look;
pub mod menu;
mod notice;
pub mod osd;
mod osd_positions;
mod playback;
mod power;
mod question;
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
pub mod widgets;
mod wifi;
