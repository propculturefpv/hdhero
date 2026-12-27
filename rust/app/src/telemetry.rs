//! Saves the flight controller's OSD as text next to each recording, as an .srt
//! file with the same name. Most video players show it without being asked.

use std::ffi::{c_void, CStr, OsStr};
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::Duration;

use crate::ffi;
use crate::log::error;
use crate::util::time_s;

/// The card gets the text in portions, to stay out of the recorder's way.
const SAVE_EVERY_MS: u32 = 10_000;
const PORTION: usize = 8192;
/// Older than this, the OSD is not worth showing.
const STALE_AFTER_S: u16 = 3;

/// Betaflight's font has its own symbols where ASCII has no letters or digits.
/// These have a meaning in words.
fn betaflight_symbol(symbol: u8) -> &'static str {
    match symbol {
        0x01 => "RSSI ",
        0x06 => "V",
        0x07 => "MAH",
        0x0c => "M",
        0x0d => "F",
        0x0e => "C",
        0x0f => "FT",
        0x11 => "HOME ",
        0x1e => "SAT ",
        0x7a => "TEMP ",
        0x7b => "LQ ",
        0x7d => "KM",
        0x7e => "MI",
        0x7f => "ALT ",
        0x89 => "LAT ",
        0x98 => "LON ",
        0x9a => "A",
        0x9b => "ON ",
        0x9c => "FLY ",
        0x9d => "MPH",
        0x9e => "KPH",
        _ => " ",
    }
}

/// The readable part of an OSD screen, a line for each row that has any.
fn render<const N: usize>(screen: &[[u16; N]], flight_controller: &[u8]) -> String {
    let betaflight = flight_controller.starts_with(b"BTFL");
    let mut text = String::new();
    for row in screen {
        let mut line = String::new();
        let mut spaces = 0;
        for &symbol in row {
            // Betaflight's other pages have the same symbols in other colors.
            let symbol = if betaflight { symbol & 0xff } else { symbol };
            let mut letter = [0; 4];
            let words: &str = match symbol {
                0x3c | 0x3e => " ", // < and > would be markup.
                0x20..=0x5f => char::from(symbol as u8).encode_utf8(&mut letter),
                _ if betaflight => betaflight_symbol(symbol as u8),
                _ => " ",
            };
            for letter in words.chars() {
                if letter == ' ' {
                    spaces += 1;
                    continue;
                }
                // Neighbors stay apart, but not as far as on the screen.
                if !line.is_empty() {
                    line.extend(std::iter::repeat_n(' ', spaces.min(2)));
                }
                spaces = 0;
                line.push(letter);
            }
        }
        // More would not be readable in a video.
        if !line.is_empty() && text.len() + line.len() < 1023 {
            if !text.is_empty() {
                text.push('\n');
            }
            text += &line;
        }
    }
    text
}

fn timestamp(ms: u32) -> String {
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// The subtitles of one clip.
#[derive(Default)]
struct Subtitles {
    clip: PathBuf,
    count: u32,
    created: bool,
    /// What is on the screen, and since when.
    text: String,
    text_ms: u32,
    last_ms: u32,
    saved_ms: u32,
    unsaved: String,
}

impl Subtitles {
    fn save(&mut self) {
        let text = std::mem::take(&mut self.unsaved);
        // No clip means that the card is gone. Do not fill the folder below it.
        if text.is_empty() || !self.clip.exists() {
            return;
        }
        let path = self.clip.with_extension("srt");
        let mut options = OpenOptions::new();
        let created = std::mem::replace(&mut self.created, true);
        options.create(true).append(created).write(true).truncate(!created);
        if let Err(error) = options.open(&path).and_then(|mut file| file.write_all(text.as_bytes())) {
            error!("{}: {error}", path.display());
        }
    }

    fn end_text(&mut self, ms: u32) {
        let text = std::mem::take(&mut self.text);
        if text.is_empty() {
            return;
        }
        self.count += 1;
        let mut entry = String::new();
        let (start, end) = (timestamp(self.text_ms), timestamp(ms));
        let _ = write!(entry, "{}\n{start} --> {end}\n{text}\n\n", self.count);
        if self.unsaved.len() + entry.len() > PORTION {
            self.save();
        }
        self.unsaved += &entry;
    }

    /// Call this about once a second. `clip` is `None` while nothing records.
    fn update(&mut self, clip: Option<&Path>, ms: u32, text: &str) {
        if clip != Some(&self.clip) {
            self.end_text(self.last_ms + 500);
            self.save();
            *self = Self::default();
            let Some(clip) = clip else { return };
            self.clip = clip.into();
        }
        if text != self.text {
            self.end_text(ms);
            (self.text, self.text_ms) = (text.into(), ms);
        }
        self.last_ms = ms;
        if ms.wrapping_sub(self.saved_ms) >= SAVE_EVERY_MS {
            self.save();
            self.saved_ms = ms;
        }
    }
}

/// The clip that is being recorded, and how long already.
fn current_clip() -> Option<(PathBuf, u32)> {
    let (mut path, mut ms) = ([0; 256], 0);
    // SAFETY: the function writes a C string that fits, and a number.
    unsafe {
        let recording =
            ffi::g_setting.record.osd_subtitles && ffi::dvr_current_clip(path.as_mut_ptr(), path.len(), &mut ms);
        recording.then(|| (OsStr::from_bytes(CStr::from_ptr(path.as_ptr()).to_bytes()).into(), ms))
    }
}

/// What the flight controller shows, if that is up to date.
fn current_text() -> String {
    // SAFETY: plain numbers. In the worst case, half a row is a moment older.
    unsafe {
        let age = (time_s() as u16).wrapping_sub(ffi::last_rcv_seconds0);
        if ffi::g_source_info.source != ffi::SOURCE_HDZERO || age >= STALE_AFTER_S {
            return String::new();
        }
        let screen = ffi::fc_osd;
        render(&screen, &ffi::fc_variant.map(|letter| letter as u8))
    }
}

#[no_mangle]
extern "C" fn thread_telemetry_srt(_: *mut c_void) -> *mut c_void {
    let mut subtitles = Subtitles::default();
    loop {
        match current_clip() {
            Some((clip, ms)) => subtitles.update(Some(&clip), ms, &current_text()),
            None if !subtitles.clip.as_os_str().is_empty() => subtitles.update(None, 0, ""),
            None => {}
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    #[allow(unreachable_code)]
    null_mut()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Screen = [[u16; 50]; 18];

    fn put(screen: &mut Screen, row: usize, column: usize, symbols: &[u8]) {
        for (cell, &symbol) in screen[row][column..].iter_mut().zip(symbols) {
            *cell = symbol.into();
        }
    }

    #[test]
    fn shows_what_can_be_read() {
        let mut screen: Screen = [[0x20; 50]; 18];
        assert_eq!(render(&screen, b"BTFL\0"), "");
        put(&mut screen, 0, 1, b"16.8\x06");
        put(&mut screen, 0, 40, b"\x0198");
        put(&mut screen, 5, 20, b"\x72\x73\x74"); // The crosshair.
        put(&mut screen, 9, 3, b"A<B>");
        // A colored letter in Betaflight, a symbol in INAV.
        screen[17][2] = 0x100 + u16::from(b'X');
        assert_eq!(render(&screen, b"BTFL\0"), "16.8V  RSSI 98\nA B\nX");
        assert_eq!(render(&screen, b"INAV\0"), "16.8  98\nA B");
    }

    #[test]
    fn a_full_screen_is_cut() {
        assert!(render(&[[0x01; 50]; 18], b"BTFL\0").len() < 1024);
    }

    struct Card(PathBuf);

    impl Card {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("srt-{name}-{}", std::process::id()));
            std::fs::create_dir(&folder).unwrap();
            Self(folder)
        }

        fn clip(&self, name: &str) -> PathBuf {
            let clip = self.0.join(name);
            std::fs::write(&clip, "").unwrap();
            clip
        }

        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.0.join(name)).unwrap()
        }
    }

    impl Drop for Card {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn follows_the_clips() {
        let card = Card::new("clips");
        let (a, b) = (card.clip("hdz_0001.ts"), card.clip("hdz_0002.mp4"));
        let mut subtitles = Subtitles::default();
        subtitles.update(None, 0, "");
        for (ms, text) in [(0, "one"), (1000, "one"), (2000, "two"), (3000, ""), (3_661_001, "three")] {
            subtitles.update(Some(&a), ms, text);
        }
        subtitles.update(Some(&b), 0, "four");
        assert_eq!(
            card.read("hdz_0001.srt"),
            "1\n00:00:00,000 --> 00:00:02,000\none\n\n\
             2\n00:00:02,000 --> 00:00:03,000\ntwo\n\n\
             3\n01:01:01,001 --> 01:01:01,501\nthree\n\n"
        );
        subtitles.update(None, 0, "");
        assert_eq!(card.read("hdz_0002.srt"), "1\n00:00:00,000 --> 00:00:00,500\nfour\n\n");

        // A long recording: every text arrives, whole, however often it is saved.
        for i in 0..600 {
            let text = if i < 60 { format!("{}{i}", "x".repeat(900)) } else { "short".into() };
            subtitles.update(Some(&b), i * 1000, &text);
        }
        subtitles.update(None, 0, "");
        let text = card.read("hdz_0002.srt");
        assert!(text.contains("\n61\n00:01:00,000 --> 00:09:59,500\nshort\n"));
        for i in 0..60 {
            assert!(text.contains(&format!("\n{}{i}\n", "x".repeat(900))), "{i}");
        }
    }

    #[test]
    fn no_text_no_file() {
        let card = Card::new("empty");
        let clip = card.clip("a.ts");
        let mut subtitles = Subtitles::default();
        subtitles.update(Some(&clip), 0, "");
        subtitles.update(Some(&clip), 20_000, "");
        subtitles.update(None, 0, "");
        assert!(!card.0.join("a.srt").exists());
    }

    #[test]
    fn nothing_is_written_where_the_card_was() {
        let card = Card::new("lost");
        let mut subtitles = Subtitles::default();
        subtitles.update(Some(&card.0.join("gone.ts")), 0, "lost");
        subtitles.update(None, 0, "");
        assert!(!card.0.join("gone.srt").exists());
    }
}
