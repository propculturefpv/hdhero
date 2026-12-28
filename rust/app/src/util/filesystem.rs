use std::ffi::{c_char, c_long};
use std::fs;
use std::io::Write;
use std::path::Path;

use crate::c;

/// Whether both files can be read and hold the same bytes. Two empty files do
/// not count: this checks what was written to a chip.
pub fn same_content(a: &Path, b: &Path) -> bool {
    matches!((fs::read(a), fs::read(b)), (Ok(a), Ok(b)) if !a.is_empty() && a == b)
}

/// What follows the last slash.
pub fn basename(path: &[u8]) -> &[u8] {
    path.rsplit(|&c| c == b'/').next().unwrap_or(path)
}

#[no_mangle]
unsafe extern "C" fn fs_compare_files(a: *const c_char, b: *const c_char) -> bool {
    // SAFETY: the caller passes C strings.
    unsafe { same_content(&c::path(a), &c::path(b)) }
}

#[no_mangle]
unsafe extern "C" fn fs_file_exists(path: *const c_char) -> bool {
    // SAFETY: the caller passes a C string.
    unsafe { c::path(path) }.exists()
}

/// 0 if there is no such file.
#[no_mangle]
unsafe extern "C" fn fs_filesize(path: *const c_char) -> c_long {
    // SAFETY: the caller passes a C string.
    fs::metadata(unsafe { c::path(path) }).map_or(0, |file| file.len() as c_long)
}

/// Whether the file could be opened, not whether it took the text: a GPIO that
/// is exported already refuses to be exported again, and that is fine.
pub fn write_text(path: &Path, text: &[u8]) -> bool {
    let Ok(mut file) = fs::File::create(path) else { return false };
    let _ = file.write_all(text);
    true
}

#[no_mangle]
unsafe extern "C" fn fs_write_text(path: *const c_char, text: *const c_char) -> bool {
    // SAFETY: the caller passes C strings.
    unsafe { write_text(&c::path(path), c::bytes(text)) }
}

/// Points into `path`.
#[no_mangle]
unsafe extern "C" fn fs_basename(path: *const c_char) -> *const c_char {
    // SAFETY: the caller passes a C string.
    basename(unsafe { c::bytes(path) }).as_ptr().cast()
}

#[test]
fn compares_whole_files() {
    let file = |name: &str| std::env::temp_dir().join(format!("same-{}-{name}", std::process::id()));
    let (a, b) = (file("a"), file("b"));
    for (left, right, same) in
        [("abc", "abc", true), ("abc", "abd", false), ("abc", "abcc", false), ("abcc", "abc", false), ("", "", false)]
    {
        fs::write(&a, left).unwrap();
        fs::write(&b, right).unwrap();
        assert_eq!(same_content(&a, &b), same, "{left} {right}");
    }
    fs::remove_file(&a).unwrap();
    assert!(!same_content(&a, &b) && !same_content(&b, &a));
    fs::remove_file(&b).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn a_refused_write_is_not_a_missing_file() {
    assert!(write_text(Path::new("/dev/full"), b"1"));
    assert!(!write_text(Path::new("/nonexistent/value"), b"1"));
}

#[test]
fn names_without_folder() {
    assert_eq!(basename(b"/mnt/app/script/wlan_stop.sh"), b"wlan_stop.sh");
    assert_eq!(basename(b"plain"), b"plain");
    assert_eq!(basename(b"dir/"), b"");
}
