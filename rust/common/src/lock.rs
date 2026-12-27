//! Small files under a lock, shared with the C app.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;

/// Replace the text of a file that others read under a lock. `None` if someone
/// else holds the lock now.
pub fn write_locked(path: &str, text: &str) -> io::Result<Option<File>> {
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

/// Make sure that this program runs only once. Keep the file: closing it, or any
/// other handle to it, gives up the lock.
pub fn only_one(path: &str) -> io::Result<Option<File>> {
    write_locked(path, &std::process::id().to_string())
}

#[test]
fn a_locked_file_is_left_alone() {
    let path = std::env::temp_dir().join(format!("status-{}", std::process::id()));
    let path = path.to_str().unwrap();
    drop(write_locked(path, "longer text").unwrap().unwrap());
    drop(write_locked(path, "7").unwrap().unwrap());
    assert_eq!(std::fs::read(path).unwrap(), b"7\0");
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
    assert_eq!(std::fs::read(path).unwrap(), b"7\0");
    drop(child.stdin.take());
    child.wait().unwrap();
    assert!(write_locked(path, "8").unwrap().is_some());
    std::fs::remove_file(path).unwrap();
}
