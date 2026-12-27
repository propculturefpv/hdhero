//! What the app reads: `/tmp/record.dat` with a number, and
//! `/tmp/now_recording` with the name of the clip.

use std::fs;

use hdhero_common::error;
use hdhero_common::lock::write_locked;

const STATUS: &str = "/tmp/record.dat";
const CLIP: &str = "/tmp/now_recording";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Status {
    Idle = 0,
    Recording = 1,
    NoDisk = 3,
    NoFolder = 4,
    DiskFull = 5,
    NoFrames = 6,
    FileError = 7,
}

/// The status, and whether the app can see it yet.
pub struct Board {
    status: Option<Status>,
    published: bool,
}

impl Board {
    pub fn new() -> Self {
        Self { status: None, published: true }
    }

    pub fn status(&self) -> Option<Status> {
        self.status
    }

    pub fn set(&mut self, status: Status) {
        if self.status != Some(status) {
            self.status = Some(status);
            self.publish();
        }
    }

    /// Try again if the app was just reading the file.
    pub fn retry(&mut self) {
        if !self.published {
            self.publish();
        }
    }

    fn publish(&mut self) {
        let Some(status) = self.status else { return };
        self.published = match write_locked(STATUS, &(status as u8).to_string()) {
            Ok(file) => file.is_some(),
            Err(e) => {
                error!("{STATUS}: {e}");
                false
            }
        };
    }
}

/// Tell the app which file is being written. Renamed into place, so a reader
/// never sees half a name.
pub fn publish_clip(path: &str) {
    let new = format!("{CLIP}.new");
    if let Err(e) = fs::write(&new, path).and_then(|()| fs::rename(&new, CLIP)) {
        error!("{CLIP}: {e}");
    }
}

pub fn clear_clip() {
    let _ = fs::remove_file(CLIP);
}
