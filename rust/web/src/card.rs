//! The folder with the clips, and whether it may be used now.

use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Free,
    /// Nothing may make the recorder wait for the card.
    Recording,
    /// The card is about to be formatted or repaired. That fails while a file is open.
    Busy,
}

pub struct Card {
    pub folder: PathBuf,
    state: PathBuf,
}

impl Card {
    pub fn new(folder: PathBuf, state: PathBuf) -> Self {
        Self { folder, state }
    }

    pub fn is_there(&self) -> bool {
        self.folder.is_dir()
    }

    pub fn now(&self) -> Use {
        // `recorder/src/status.rs` writes it: 1 while it records.
        let status = std::fs::read(self.state.join("record.dat")).unwrap_or_default();
        if status.first() == Some(&b'1') {
            Use::Recording
        } else if self.state.join("card_busy").exists() {
            Use::Busy
        } else {
            Use::Free
        }
    }

    /// The name of the clip that is being written.
    pub fn current(&self) -> Option<String> {
        let path = std::fs::read(self.state.join("now_recording")).ok()?;
        let path = String::from_utf8_lossy(&path);
        let path = path.split(['\0', '\r', '\n']).next()?;
        Some(Path::new(path).file_name()?.to_str()?.to_owned())
    }

    /// Free and all megabytes.
    pub fn space(&self) -> Option<(u64, u64)> {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(self.folder.as_os_str().as_bytes()).ok()?;
        // SAFETY: zeros are valid, and both pointers are valid during the call.
        let info = unsafe {
            let mut info: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(path.as_ptr(), &mut info) == 0).then_some(info)?
        };
        // Their types differ between systems.
        #[allow(clippy::unnecessary_cast)]
        let megabytes = |blocks: u64| (blocks * info.f_frsize as u64) >> 20;
        #[allow(clippy::unnecessary_cast)]
        Some((megabytes(info.f_bavail as u64), megabytes(info.f_blocks as u64)))
    }
}

/// Looks again and again while a long answer goes out.
pub struct Watch<'a> {
    card: &'a Card,
    looked: Instant,
}

const LOOK_AGAIN: Duration = Duration::from_millis(250);

impl<'a> Watch<'a> {
    pub fn new(card: &'a Card) -> Self {
        Self { card, looked: Instant::now() }
    }

    /// An error as soon as the card is needed for something else.
    pub fn check(&mut self) -> Result<()> {
        if self.looked.elapsed() < LOOK_AGAIN {
            return Ok(());
        }
        self.looked = Instant::now();
        match self.card.now() {
            Use::Free => Ok(()),
            _ => Err(Error::new(ErrorKind::ConnectionAborted, "the card is needed")),
        }
    }
}
