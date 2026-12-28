//! A clip is several files that share a name. These act on all of them.

use std::ffi::{c_char, OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::{fs, io};

use crate::c;

/// Everything in `dir` that is called `name` up to its first dot, with the rest
/// of the file name.
fn files(dir: &Path, name: &OsStr) -> io::Result<Vec<(OsString, OsString)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)?.flatten() {
        let file = entry.file_name();
        match file.as_bytes().strip_prefix(name.as_bytes()) {
            Some(rest) if rest.starts_with(b".") => {
                let rest = OsStr::from_bytes(rest).to_owned();
                found.push((file, rest));
            }
            _ => {}
        }
    }
    Ok(found)
}

/// False if any file could not be removed.
pub fn delete(dir: &Path, name: &OsStr) -> bool {
    let Ok(files) = files(dir, name) else { return false };
    files.iter().fold(true, |ok, (file, _)| fs::remove_file(dir.join(file)).is_ok() && ok)
}

/// Replaces nothing: a file whose new name is taken stays as it is, and the
/// answer is false.
pub fn rename(dir: &Path, name: &OsStr, new_name: &OsStr) -> bool {
    let Ok(files) = files(dir, name) else { return false };
    files.iter().fold(true, |ok, (file, rest)| {
        let mut to = new_name.to_owned();
        to.push(rest);
        let to = dir.join(to);
        !to.exists() && fs::rename(dir.join(file), to).is_ok() && ok
    })
}

#[no_mangle]
unsafe extern "C" fn clip_files_delete(dir: *const c_char, name: *const c_char) -> bool {
    // SAFETY: the caller passes C strings.
    unsafe { delete(&c::path(dir), c::path(name).as_os_str()) }
}

#[no_mangle]
unsafe extern "C" fn clip_files_rename(dir: *const c_char, name: *const c_char, new_name: *const c_char) -> bool {
    // SAFETY: the caller passes C strings.
    unsafe { rename(&c::path(dir), c::path(name).as_os_str(), c::path(new_name).as_os_str()) }
}
