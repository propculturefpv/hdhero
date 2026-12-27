//! The DVR process, `record`. The app (`src/core/dvr.c`) tells it what to do.
//!
//! `clips` to `status` are plain logic with tests that run
//! anywhere. The others drive the goggles' closed media libraries.
#![cfg_attr(not(target_arch = "arm"), allow(dead_code))]

mod clips;
mod conf;
mod daily_log;
mod disk;
mod health;
mod probe;
mod share;
mod sps;
mod status;

#[cfg(target_arch = "arm")]
mod app;
#[cfg(target_arch = "arm")]
mod audio;
#[cfg(target_arch = "arm")]
mod mpp;
#[cfg(target_arch = "arm")]
mod mux;
#[cfg(target_arch = "arm")]
mod recorder;
#[cfg(target_arch = "arm")]
mod snapshot;
#[cfg(target_arch = "arm")]
mod venc;

#[cfg(target_arch = "arm")]
fn main() -> std::process::ExitCode {
    app::main()
}

#[cfg(not(target_arch = "arm"))]
fn main() {
    eprintln!("record only runs on the goggles");
    std::process::exit(1);
}
