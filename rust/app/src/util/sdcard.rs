use std::ffi::{c_int, OsStr};
use std::fs::{metadata, File};
use std::io;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

use crate::paths;

const BLOCK_DEVICE: &str = "/dev/mmcblk0";

/// In MB, as of the last `sdcard_update_free_size`.
static FREE: AtomicI32 = AtomicI32::new(0);

#[no_mangle]
extern "C" fn sdcard_mounted() -> bool {
    mounted()
}

#[no_mangle]
extern "C" fn sdcard_inserted() -> bool {
    metadata(BLOCK_DEVICE).is_ok()
}

#[no_mangle]
extern "C" fn sdcard_update_free_size() {
    FREE.store(free_mb().unwrap_or(0), Relaxed);
}

#[no_mangle]
extern "C" fn sdcard_is_full() -> bool {
    sdcard_free_size() < 103
}

#[no_mangle]
extern "C" fn sdcard_free_size() -> c_int {
    FREE.load(Relaxed)
}

/// Whether the card needs a check. A card that cannot be read or is not FAT
/// counts as one that does.
#[no_mangle]
extern "C" fn sdcard_filesystem_dirty() -> bool {
    // The emulator has a folder in place of a card, which cannot be damaged.
    !cfg!(feature = "emulator") && dirty().unwrap_or(true)
}

/// A card is mounted if its folder is on another device than the one above.
fn mounted() -> bool {
    let card = metadata(OsStr::from_bytes(paths::extsd().to_bytes()));
    matches!((card, metadata("/mnt")), (Ok(card), Ok(parent)) if card.dev() != parent.dev())
}

fn free_mb() -> Option<i32> {
    let mut info = MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: both pointers are valid, and the call fills in the struct.
    let info = unsafe {
        if libc::statfs(paths::extsd().as_ptr(), info.as_mut_ptr()) != 0 {
            return None;
        }
        info.assume_init()
    };
    #[allow(clippy::unnecessary_cast)] // The types differ between systems.
    let bytes = info.f_bsize as u64 * info.f_bavail as u64;
    i32::try_from(bytes >> 20).ok()
}

fn dirty() -> Option<bool> {
    let card = File::open(format!("{BLOCK_DEVICE}p1")).or_else(|_| File::open(BLOCK_DEVICE)).ok()?;
    marked_dirty(&card).ok().flatten()
}

/// FAT16 and FAT32 keep a "was shut down cleanly" flag in the second entry of
/// the table. `None` if this is not such a volume.
fn marked_dirty(volume: &File) -> io::Result<Option<bool>> {
    let mut boot = [0; 512];
    volume.read_exact_at(&mut boot, 0)?;
    let word = |at: usize| u16::from_le_bytes([boot[at], boot[at + 1]]);
    let (sector_size, reserved_sectors, fat16_size) = (word(11), word(14), word(22));
    if sector_size < 512 || reserved_sectors == 0 {
        return Ok(None);
    }
    let mut entries = [0; 8];
    volume.read_exact_at(&mut entries, u64::from(reserved_sectors) * u64::from(sector_size))?;
    let clean = if fat16_size == 0 { entries[7] & 0x08 } else { entries[3] & 0x80 };
    Ok(Some(clean == 0))
}

#[test]
fn reads_the_clean_flag() {
    let path = std::env::temp_dir().join(format!("fat-{}", std::process::id()));
    let volume = File::options().read(true).write(true).create_new(true).open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let check = |fat16_size: u8, entries: [u8; 8]| {
        let mut image = vec![0; 32 * 512 + 8];
        image[12] = 2; // 512 bytes per sector
        image[14] = 32;
        image[22] = fat16_size;
        image[32 * 512..].copy_from_slice(&entries);
        volume.write_all_at(&image, 0).unwrap();
        marked_dirty(&volume).unwrap()
    };
    assert_eq!(check(0, [0xf8, 0xff, 0xff, 0x0f, 0xff, 0xff, 0xff, 0x0f]), Some(false));
    assert_eq!(check(0, [0xf8, 0xff, 0xff, 0x0f, 0xff, 0xff, 0xff, 0x07]), Some(true));
    assert_eq!(check(9, [0xf8, 0xff, 0xff, 0xff, 0, 0, 0, 0]), Some(false));
    assert_eq!(check(9, [0xf8, 0xff, 0xff, 0x7f, 0xff, 0xff, 0xff, 0xff]), Some(true));
    volume.write_all_at(&[0; 512], 0).unwrap();
    assert_eq!(marked_dirty(&volume).unwrap(), None);
    volume.set_len(100).unwrap();
    assert!(marked_dirty(&volume).is_err());
}
