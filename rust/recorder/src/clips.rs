//! Clip names, and loop recording: making room by removing the oldest clips.
//! Which files may be removed is the part that must never be wrong.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use hdhero_common::time::LocalTime;

const PREFIX: &str = "hdz_";
/// The playback page puts this in front of a favourite.
const FAVOURITE: &str = "hot_";
const TYPES: [&str; 2] = ["mp4", "ts"];
/// Anything longer was not written by this recorder.
const NAME_MAX: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Naming {
    #[default]
    Contiguous,
    Date,
    Elrs,
}

/// The name of a clip, without folder and type.
pub fn stem(naming: Naming, index: i32, label: &str, now: LocalTime) -> String {
    match naming {
        Naming::Date => {
            format!("{:04}{:02}{:02}-{:02}{:02}{:02}", now.year, now.month, now.day, now.hour, now.minute, now.second)
        }
        Naming::Elrs if !label.is_empty() => format!("{PREFIX}{index:04}-{label}"),
        _ => format!("{PREFIX}{index:04}"),
    }
}

/// The highest clip number in the folder, or -1.
pub fn highest_index(folder: &str) -> i32 {
    let Ok(entries) = fs::read_dir(folder) else { return -1 };
    let number = |name: &str| {
        let digits = name.strip_prefix(PREFIX)?.get(..4)?;
        TYPES
            .iter()
            .any(|t| name[PREFIX.len() + 4..].ends_with(&format!(".{t}")))
            .then(|| digits.chars().map_while(|c| c.to_digit(10)).fold(0, |n, d| n * 10 + d as i32))
    };
    entries
        .flatten()
        .filter(|entry| fs::metadata(entry.path()).is_ok_and(|m| m.is_file()))
        .filter_map(|entry| number(entry.file_name().to_str()?))
        .max()
        .unwrap_or(-1)
}

/// The name without its type, if this recorder wrote the clip and may remove it.
///
/// An allow-list: only the names the recorder makes qualify, so nothing else in
/// the folder is ever touched. Pictures and star files go together with their
/// clip, never alone.
fn removable(name: &str) -> Option<&str> {
    if name.len() >= NAME_MAX || name.starts_with(FAVOURITE) {
        return None;
    }
    let (stem, kind) = name.rsplit_once('.')?;
    if !TYPES.iter().any(|t| kind.eq_ignore_ascii_case(t)) {
        return None;
    }
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    let ours = if let Some(rest) = stem.strip_prefix(PREFIX) {
        // hdz_0001 or hdz_0001-label
        rest.is_char_boundary(4)
            && rest.len() >= 4
            && digits(&rest[..4])
            && (rest.len() == 4 || rest.as_bytes()[4] == b'-' && rest.len() > 5)
    } else {
        // 20260131-235959
        stem.len() == 15
            && stem.split_once('-').is_some_and(|(day, time)| day.len() == 8 && digits(day) && digits(time))
    };
    ours.then_some(stem)
}

/// Clips that may be removed, oldest first. `keep` is the one being written.
/// The name breaks ties: names are in time order too, even on goggles whose
/// clock has lost its battery.
pub fn oldest(folder: &str, keep: Option<&str>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut clips: Vec<(i64, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            removable(&name)?;
            let info = fs::metadata(entry.path()).ok()?;
            (info.is_file() && Some(name.as_str()) != keep).then(|| (info.mtime() as i64, name))
        })
        .collect();
    clips.sort();
    clips.into_iter().map(|(_, name)| name).collect()
}

/// Remove a clip with its picture, subtitles and stars. Checks the name again,
/// so that a mistake in the caller cannot remove a favourite.
pub fn remove(folder: &str, name: &str) -> io::Result<()> {
    let stem = removable(name).ok_or(io::ErrorKind::InvalidInput)?;
    let folder = Path::new(folder);
    // The clip first. If this is cut short, a picture is left over, which the
    // playback page ignores, and not a clip without a picture.
    fs::remove_file(folder.join(name))?;
    for companion in [format!("{name}.star.txt"), format!("{stem}.jpg"), format!("{stem}.srt")] {
        let _ = fs::remove_file(folder.join(companion));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::time::{Duration, UNIX_EPOCH};

    const NOW: LocalTime = LocalTime { year: 2026, month: 1, day: 2, hour: 3, minute: 4, second: 5 };

    #[test]
    fn names() {
        assert_eq!(stem(Naming::Contiguous, 7, "x", NOW), "hdz_0007");
        assert_eq!(stem(Naming::Elrs, 12345, "heat-1", NOW), "hdz_12345-heat-1");
        assert_eq!(stem(Naming::Elrs, 7, "", NOW), "hdz_0007");
        assert_eq!(stem(Naming::Date, 7, "", NOW), "20260102-030405");
    }

    #[test]
    fn only_our_own_clips_may_go() {
        for name in ["hdz_0001.ts", "hdz_0001.MP4", "hdz_0001-a.ts", "20260102-030405.mp4"] {
            assert!(removable(name).is_some(), "{name}");
        }
        let long = format!("hdz_0001-{}.ts", "x".repeat(60));
        for name in [
            "",
            ".ts",
            ".hdz_0001.ts",
            "hot_hdz_0001.ts",
            "hdz_0001.jpg",
            "hdz_0001.ts.star.txt",
            "hdz_001.ts",
            "hdz_00011.ts",
            "hdz_0001-.ts",
            "hdz_00é1.ts",
            "holiday.mp4",
            "20260102_030405.ts",
            "2026010-2030405.ts",
            "20260102-03040x.ts",
            "20260102-030405",
            &long,
        ] {
            assert!(removable(name).is_none(), "{name}");
        }
    }

    #[test]
    fn oldest_clips_go_first_with_their_companions() {
        let folder = std::env::temp_dir().join(format!("clips-{}", std::process::id()));
        fs::create_dir_all(folder.join("hdz_0099.ts")).unwrap(); // A folder is not a clip.
        let add = |name: &str, age: u64| {
            let file = File::create(folder.join(name)).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000 - age)).unwrap();
        };
        for (name, age) in [
            ("hdz_0003.ts", 10),
            ("hdz_0002.mp4", 30),
            ("hdz_0001-heat.ts", 20),
            ("hdz_0005.ts", 10),
            ("hot_hdz_0004.ts", 99),
            ("holiday.mp4", 99),
            ("hdz_0002.jpg", 99),
            ("hdz_0002.srt", 99),
            ("hdz_0002.mp4.star.txt", 99),
            ("hdz_0003.jpg", 99),
        ] {
            add(name, age);
        }
        let path = format!("{}/", folder.display());
        assert_eq!(highest_index(&path), 5);
        assert_eq!(oldest(&path, Some("hdz_0005.ts")), ["hdz_0002.mp4", "hdz_0001-heat.ts", "hdz_0003.ts"]);
        assert!(remove(&path, "hot_hdz_0004.ts").is_err() && remove(&path, "hdz_0777.ts").is_err());
        remove(&path, "hdz_0002.mp4").unwrap();
        let mut left: Vec<_> =
            fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(
            left,
            [
                "hdz_0001-heat.ts",
                "hdz_0003.jpg",
                "hdz_0003.ts",
                "hdz_0005.ts",
                "hdz_0099.ts",
                "holiday.mp4",
                "hot_hdz_0004.ts"
            ]
        );
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!((highest_index(&path), oldest(&path, None).len()), (-1, 0));
    }
}
