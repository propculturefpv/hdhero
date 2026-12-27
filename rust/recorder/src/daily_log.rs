//! Short log of card events in `/mnt/app/log`, one file for each day.

use std::fmt::Arguments;
use std::fs::{self, OpenOptions};
use std::io::Write;

use hdhero_common::time::LocalTime;

const FOLDER: &str = "/mnt/app/log";

pub fn write(warn: bool, message: Arguments) {
    let now = LocalTime::now();
    let line = format!("[{}] [{}] {message}\n", if warn { "WARN" } else { "INFO" }, now.stamp());
    let _ = fs::create_dir(FOLDER);
    let file = OpenOptions::new().append(true).create(true).open(format!("{FOLDER}/{}.log", now.date()));
    if let Err(error) = file.and_then(|mut file| file.write_all(line.as_bytes())) {
        hdhero_common::warning!("daily log: {error}");
    }
}
