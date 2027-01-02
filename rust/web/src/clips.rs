//! The clips on the card.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

use hdhero_common::clip_files;

use crate::ts;

/// The app does not show clips with a longer name.
const LONGEST_FILE_NAME: usize = 63;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub file: String,
    pub size: u64,
    /// Seconds since 1970, as far as the goggles knew.
    pub time: u64,
}

impl Clip {
    /// Without the type. Its picture and its telemetry have the same.
    pub fn name(&self) -> &str {
        self.file.rsplit_once('.').map_or(&self.file, |(name, _)| name)
    }

    pub fn is_ts(&self) -> bool {
        self.file.to_ascii_lowercase().ends_with(".ts")
    }
}

/// Newest first. The name breaks ties, as the clock may have stood still.
pub fn all(folder: &Path) -> Vec<Clip> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut clips: Vec<Clip> = entries
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().into_string().ok()?;
            let kind = file.rsplit_once('.')?.1;
            let is_video = ["ts", "mp4"].iter().any(|known| kind.eq_ignore_ascii_case(known));
            if file.starts_with('.') || !is_video {
                return None;
            }
            let info = entry.metadata().ok().filter(fs::Metadata::is_file)?;
            let time = info.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
            Some(Clip { file, size: info.len(), time: time.map_or(0, |time| time.as_secs()) })
        })
        .collect();
    clips.sort_by(|a, b| (b.time, &b.file).cmp(&(a.time, &a.file)));
    clips
}

/// Only what is in the list can be asked for, so no name leads out of the folder.
pub fn find(folder: &Path, file: &str) -> Option<Clip> {
    all(folder).into_iter().find(|clip| clip.file == file)
}

pub fn delete(folder: &Path, clip: &Clip) -> Result<(), &'static str> {
    // The goggles do the same: everything up to the first dot.
    let done = clip_files::delete(folder, clip.name().as_ref());
    sync(folder);
    if done {
        Ok(())
    } else {
        Err("The clip could not be deleted")
    }
}

/// The file's new name.
pub fn rename(folder: &Path, clip: &Clip, name: &str) -> Result<String, &'static str> {
    let is_good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    if name.is_empty() || !name.chars().all(is_good) {
        return Err("Use only letters, numbers, - and _");
    }
    let kind = clip.file.rsplit_once('.').map_or("", |(_, kind)| kind);
    let file = format!("{name}.{kind}");
    // The longest file that goes with a clip is the one with its stars.
    if file.len() > LONGEST_FILE_NAME {
        return Err("That name is too long");
    }
    if file == clip.file {
        return Ok(file);
    }
    // The card does not tell large letters from small ones. And a clip must not get
    // the picture of another one.
    let old = clip.name().to_ascii_lowercase();
    let new = name.to_ascii_lowercase();
    let is_taken = fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let other = entry.file_name().to_string_lossy().to_ascii_lowercase();
            other.split('.').next() == Some(&new)
        })
    });
    if new == old {
        return Err("Change more than large and small letters");
    }
    if is_taken {
        return Err("Another clip has this name");
    }
    let done = clip_files::rename(folder, clip.name().as_ref(), name.as_ref());
    sync(folder);
    if done {
        Ok(file)
    } else {
        Err("The clip could not be renamed")
    }
}

/// Goggles are switched off by pulling the plug.
fn sync(folder: &Path) {
    if let Ok(folder) = File::open(folder) {
        let _ = folder.sync_all();
    }
}

/// How long it is. Reads only a little at both ends.
pub fn seconds(path: &Path, clip: &Clip) -> Option<f64> {
    let mut file = File::open(path).ok()?;
    if clip.is_ts() {
        Some(ts::Index::new(&mut file).ok()?.seconds())
    } else {
        mp4_seconds(&mut file)
    }
}

fn mp4_seconds(file: &mut File) -> Option<f64> {
    let mut at = 0;
    // `moov` comes after the video, and has `mvhd` as its first part.
    loop {
        let mut head = [0; 16];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut head).ok()?;
        let number = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let size = match number(0) {
            1 => u64::from(number(8)) << 32 | u64::from(number(12)),
            size => size.into(),
        };
        if &head[4..8] == b"moov" {
            break;
        }
        if size < 8 {
            return None;
        }
        at = at.checked_add(size)?;
    }
    let mut head = [0; 8 + 8 + 32];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut head).ok()?;
    let head = &head[8..];
    if &head[4..8] != b"mvhd" {
        return None;
    }
    let number = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let (scale, length) = match head[8] {
        0 => (number(20), number(24).into()),
        _ => (number(28), u64::from(number(32)) << 32 | u64::from(number(36))),
    };
    (scale > 0).then(|| length as f64 / f64::from(scale))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn folder(name: &str, files: &[(&str, u64)]) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("web-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for (file, time) in files {
            let made = File::create(folder.join(file)).unwrap();
            made.set_modified(UNIX_EPOCH + Duration::from_secs(*time)).unwrap();
        }
        folder
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn the_list() {
        let folder = folder(
            "list",
            &[("hdz_0001.ts", 9), ("hdz_0002.MP4", 9), ("race.ts", 20), ("hdz_0001.jpg", 9), (".x.ts", 9), ("a", 1)],
        );
        fs::create_dir(folder.join("folder.ts")).unwrap();
        let files: Vec<_> = all(&folder).into_iter().map(|clip| clip.file).collect();
        assert_eq!(files, ["race.ts", "hdz_0002.MP4", "hdz_0001.ts"]);
        assert!(find(&folder, "hdz_0001.ts").is_some());
        for file in ["../x.ts", "hdz_0001.jpg", "", "folder.ts", "./race.ts", "/etc/passwd"] {
            assert_eq!(find(&folder, file), None, "{file}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_clip_keeps_its_files() {
        let files = ["a.ts", "a.jpg", "a.srt", "a.ts.star.txt", "ab.ts", "ab.jpg", "left.jpg"];
        let folder = folder("files", &files.map(|file| (file, 1)));
        let clip = find(&folder, "a.ts").unwrap();
        for name in ["", "ab", "AB", "left", "A", "x y", "../x", "x.y", "é", &"x".repeat(61)] {
            assert!(rename(&folder, &clip, name).is_err(), "{name}");
        }
        assert_eq!(names(&folder), ["a.jpg", "a.srt", "a.ts", "a.ts.star.txt", "ab.jpg", "ab.ts", "left.jpg"]);
        assert_eq!(rename(&folder, &clip, "a").as_deref(), Ok("a.ts"));
        assert_eq!(rename(&folder, &clip, "Race-1_b").as_deref(), Ok("Race-1_b.ts"));
        let clip = find(&folder, "Race-1_b.ts").unwrap();
        assert_eq!(names(&folder)[..4], ["Race-1_b.jpg", "Race-1_b.srt", "Race-1_b.ts", "Race-1_b.ts.star.txt"]);
        delete(&folder, &clip).unwrap();
        assert_eq!(names(&folder), ["ab.jpg", "ab.ts", "left.jpg"]);
        fs::remove_dir_all(folder).unwrap();
    }
}
