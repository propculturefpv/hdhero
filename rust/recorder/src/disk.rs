//! The SD card: is it there, is it mounted, how much room is left.

use std::ffi::CString;
use std::fs;
use std::mem::MaybeUninit;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use hdhero_common::{error, time::tick_ms};

use crate::daily_log;

const FAT: u64 = 0x4d44;
const LOG_EVERY_MS: u32 = 30_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Space {
    fat: bool,
    total_mb: u32,
    free_mb: u32,
}

fn space(path: &str) -> Space {
    let Ok(path) = CString::new(path) else { return Space::default() };
    let mut info = MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: both pointers are valid.
    if unsafe { libc::statfs(path.as_ptr(), info.as_mut_ptr()) } != 0 {
        return Space::default();
    }
    // SAFETY: statfs succeeded.
    let info = unsafe { info.assume_init() };
    #[allow(clippy::unnecessary_cast)] // The types differ between systems.
    let megabytes = |blocks: u64| (blocks * info.f_bsize as u64 >> 20) as u32;
    #[allow(clippy::unnecessary_cast)]
    Space {
        fat: info.f_type as u64 == FAT,
        total_mb: megabytes(info.f_blocks as u64),
        free_mb: megabytes(info.f_bavail as u64),
    }
}

pub fn free_mb(path: &str) -> u32 {
    space(path).free_mb
}

/// Make the folder for clips if it is missing.
pub fn ensure_folder(path: &str) -> bool {
    let path = Path::new(path);
    if path.is_dir() {
        return true;
    }
    if fs::create_dir_all(path).is_err() {
        return false;
    }
    // FAT has no such modes and may refuse. That is fine.
    for folder in [Some(path), path.parent()].into_iter().flatten() {
        let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o777));
    }
    path.is_dir()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub inserted: bool,
    pub mounted: bool,
    pub full: bool,
}

#[derive(Default)]
struct Seen {
    checked: bool,
    changed: bool,
    inserted: bool,
    space: Space,
    logged_at: u32,
}

/// Looks at the card twice a second from its own thread, because asking about a
/// failing card can take long.
pub struct Watch {
    seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    pub fn start(path: &str) -> Self {
        let (seen, stop) = (Arc::new(Mutex::new(Seen::default())), Arc::new(AtomicBool::new(false)));
        let (path, seen_too, stop_too) = (path.to_owned(), seen.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            while !stop_too.load(Relaxed) {
                let (inserted, space) = (fs::File::open("/dev/mmcblk0").is_ok(), space(&path));
                note(&mut seen_too.lock().unwrap(), inserted, space, tick_ms());
                for _ in 0..5 {
                    if !stop_too.load(Relaxed) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
        Self { seen, stop, thread: Some(thread) }
    }

    /// Bring `status` up to date. True if something changed.
    pub fn update(&self, full_mb: u32, status: &mut Status) -> bool {
        update(&mut self.seen.lock().unwrap(), full_mb, status)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn note(seen: &mut Seen, inserted: bool, space: Space, now: u32) {
    let changed = !seen.checked
        || seen.inserted != inserted
        || (seen.space.fat, seen.space.total_mb) != (space.fat, space.total_mb);
    let level = || {
        error!("sdcard: {}/{} (MB)", space.free_mb, space.total_mb);
        daily_log::write(!space.fat, format_args!("sdcard: {}/{} (MB)", space.free_mb, space.total_mb));
    };
    if changed {
        let (plugged, mounted) =
            (if inserted { "plugged" } else { "unplugged" }, if space.fat { "mounted" } else { "unmounted" });
        error!("sdcard: {plugged}, {mounted}");
        daily_log::write(!inserted, format_args!("sdcard: {plugged}"));
        daily_log::write(!space.fat, format_args!("sdcard: {mounted}"));
        level();
    } else if seen.space.free_mb != space.free_mb && now.wrapping_sub(seen.logged_at) >= LOG_EVERY_MS {
        level();
    }
    if changed || seen.space.free_mb != space.free_mb && now.wrapping_sub(seen.logged_at) >= LOG_EVERY_MS {
        seen.logged_at = now;
    }
    seen.changed |= changed;
    (seen.checked, seen.inserted, seen.space) = (true, inserted, space);
}

fn update(seen: &mut Seen, full_mb: u32, status: &mut Status) -> bool {
    let full = seen.space.free_mb < full_mb;
    let changed = std::mem::take(&mut seen.changed) || status.full != full;
    *status = Status { inserted: seen.inserted, mounted: seen.space.fat, full };
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: Space = Space { fat: true, total_mb: 1000, free_mb: 100 };

    #[test]
    fn each_change_is_reported_once() {
        let (mut seen, mut status) = (Seen::default(), Status::default());
        note(&mut seen, true, CARD, 0);
        assert!(update(&mut seen, 50, &mut status));
        assert_eq!(status, Status { inserted: true, mounted: true, full: false });
        note(&mut seen, true, Space { free_mb: 60, ..CARD }, 500);
        assert!(!update(&mut seen, 50, &mut status)); // Less room is not news...
        note(&mut seen, true, Space { free_mb: 49, ..CARD }, 1000);
        assert!(update(&mut seen, 50, &mut status) && status.full); // ...until the card is full.
        assert!(!update(&mut seen, 50, &mut status));
        note(&mut seen, false, Space::default(), 1500);
        assert!(update(&mut seen, 50, &mut status) && !status.mounted && !status.inserted);
    }

    #[test]
    fn folders_are_made_when_missing() {
        let root = std::env::temp_dir().join(format!("disk-{}", std::process::id()));
        let path = format!("{}/DCIM/100HDZRO/", root.display());
        assert!(ensure_folder(&path) && ensure_folder(&path) && Path::new(&path).is_dir());
        fs::remove_dir_all(&root).unwrap();
        fs::write(&root, "in the way").unwrap();
        assert!(!ensure_folder(&path));
        fs::remove_file(&root).unwrap();
        assert!(free_mb("/") > 0 && free_mb("/no such place") == 0);
    }
}
