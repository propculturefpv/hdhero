//! What the app reads: `/tmp/record.dat` with a number, and
//! `/tmp/now_recording` with the name of the clip.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;

use hdhero_common::error;

pub const LOCK: &str = "/tmp/record.pid";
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

/// Replace the text of a file that others read under a lock. `None` if someone
/// else holds the lock now.
fn write_locked(path: &str, text: &str) -> io::Result<Option<File>> {
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o644).open(path)?;
    // SAFETY: zeros are valid, and mean the whole file from its start.
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as _;
    lock.l_whence = libc::SEEK_SET as _;
    // SAFETY: the descriptor is open and the pointer valid.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &lock) } < 0 {
        let error = io::Error::last_os_error();
        return match error.raw_os_error() {
            Some(libc::EACCES | libc::EAGAIN) => Ok(None),
            _ => Err(error),
        };
    }
    file.set_len(0)?;
    file.write_all(text.as_bytes())?;
    file.write_all(&[0])?; // The app reads it as a C string.
    Ok(Some(file))
}

/// Make sure that only one recorder runs. Keep the file: closing it, or any
/// other handle to it, gives up the lock.
pub fn only_one() -> io::Result<Option<File>> {
    write_locked(LOCK, &std::process::id().to_string())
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

#[test]
fn a_locked_file_is_left_alone() {
    let path = std::env::temp_dir().join(format!("status-{}", std::process::id()));
    let path = path.to_str().unwrap();
    drop(write_locked(path, "longer text").unwrap().unwrap());
    drop(write_locked(path, "7").unwrap().unwrap());
    assert_eq!(fs::read(path).unwrap(), b"7\0");
    // Locks belong to a process, so another one has to hold it.
    let script = format!("import fcntl,sys\nf=open({path:?},'r+')\nfcntl.lockf(f,fcntl.LOCK_EX)\nprint('held',flush=True)\nsys.stdin.read()");
    let mut child = std::process::Command::new("python3")
        .args(["-c", &script])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    io::Read::read_exact(child.stdout.as_mut().unwrap(), &mut [0; 5]).unwrap();
    assert!(write_locked(path, "8").unwrap().is_none());
    assert_eq!(fs::read(path).unwrap(), b"7\0");
    drop(child.stdin.take());
    child.wait().unwrap();
    assert!(write_locked(path, "8").unwrap().is_some());
    fs::remove_file(path).unwrap();
}
