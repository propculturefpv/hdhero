//! What is on the screen while a clip plays: how far it is, and its stars.
//! `player.rs` plays it.

use std::ffi::{c_void, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering::Relaxed};
use std::sync::Mutex;

use super::look::{self, px};
use super::playback::with_suffix;
use super::{app, widgets};
use crate::ffi::{self, lv_color_t, media_info_t, player_cmd_t};
use crate::log::{error, info};
use crate::lvgl::paint::Painter;
use crate::lvgl::{Lock, Object};
use crate::shared::Shared;

const SCREEN: (i32, i32) = (px(1920), px(1080));
const BAR: (i32, i32) = (look::WIDTH, px(104));
const BUTTON: i32 = px(48);
/// Where the line starts, and its size. The time is after it.
const LINE_X: i32 = px(28) + BUTTON + px(36);
const LINE: (i32, i32) = (px(1330), px(8));
const STAR: i32 = px(30);

const MOST_STARS: usize = 10;
/// With each step of the dial.
const STEP_MS: i32 = 5000;

#[derive(Clone, Copy)]
struct Parts {
    background: Object,
    bar: Object,
    button: Object,
    line: Object,
    time: Object,
}
static PARTS: Shared<Parts> = Shared::new(Parts {
    background: Object::NONE,
    bar: Object::NONE,
    button: Object::NONE,
    line: Object::NONE,
    time: Object::NONE,
});

/// A mark that the pilot has set while recording.
struct Star {
    object: Object,
    seconds: u32,
}
struct Stars {
    all: Vec<Star>,
    /// They have their place, for which the length of the clip must be known.
    are_placed: bool,
}
static STARS: Mutex<Stars> = Mutex::new(Stars { all: Vec::new(), are_placed: false });

/// Null if the clip cannot be played.
static MEDIA: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static IS_OPEN: AtomicBool = AtomicBool::new(false);
static IS_PLAYING: AtomicBool = AtomicBool::new(false);
static IS_BAR_SHOWN: AtomicBool = AtomicBool::new(false);
/// Both in ms. The player updates them.
static POSITION: AtomicI32 = AtomicI32::new(0);
static LENGTH: AtomicI32 = AtomicI32::new(0);

pub fn open(file: &Path) {
    info!("mplayer {}", file.display());
    let stars = std::fs::read(with_suffix(file, ".star.txt")).unwrap_or_default();
    create(&read_stars(&String::from_utf8_lossy(&stars)));
    let path = CString::new(file.as_os_str().as_bytes()).unwrap_or_default();
    // SAFETY: a C string that it does not change or keep.
    let media = unsafe { ffi::media_instantiate(path.as_ptr().cast_mut(), Some(progress)) };
    if media.is_null() {
        error!("media_instantiate failed.");
    }
    MEDIA.store(media.cast(), Relaxed);
    control(ffi::PLAYER_START, 0);
    update();
}

/// Lines like "1:05 star", in minutes and seconds.
fn read_stars(text: &str) -> Vec<u32> {
    let star = |line: &str| {
        let (minutes, rest) = line.trim_ascii_start().split_once(':')?;
        let end = rest.bytes().take(2).take_while(u8::is_ascii_digit).count();
        Some(minutes.parse::<u32>().ok()?.wrapping_mul(60).wrapping_add(rest[..end].parse().ok()?))
    };
    text.lines().map_while(star).take(MOST_STARS).collect()
}

#[test]
fn stars() {
    assert_eq!(read_stars("0:05 star\n12:30 star\n"), [5, 750]);
    assert_eq!(read_stars("1:00 star\nx\n2:00 star\n"), [60]);
    assert_eq!(read_stars(&"0:01 star\n".repeat(20)).len(), MOST_STARS);
    assert!(read_stars("").is_empty());
}

fn create(stars: &[u32]) {
    let screen = Object::screen();
    let background = screen.panel();
    background.never_scroll();
    background.set_size(SCREEN.0, SCREEN.1);
    background.set_position(0, 0);
    // The video is behind it.
    background.set_background(lv_color_t { full: 0 });
    background.set_border_width(0);
    background.set_corner_radius(0);

    let bar = screen.area();
    bar.set_size(BAR.0, BAR.1);
    bar.set_position(look::MARGIN, SCREEN.1 - BAR.1 - px(48));
    bar.set_background(look::CARD);
    bar.set_background_opacity(230);

    let button = bar.area();
    button.set_size(BUTTON, BUTTON);
    button.align(ffi::LV_ALIGN_LEFT_MID as _, px(28), 0);
    button.on_paint(paint_button);

    let line = widgets::progress_bar(bar, LINE);
    line.align(ffi::LV_ALIGN_LEFT_MID as _, LINE_X, 0);
    line.set_bar_range(0, 100);
    line.set_value(0);

    let time = widgets::text(bar, "00:00/00:00", look::row_bold(), look::WHITE);
    time.align(ffi::LV_ALIGN_RIGHT_MID as _, -px(28), 0);

    let all = stars.iter().map(|&seconds| {
        let object = widgets::star(bar, STAR);
        object.set_position(LINE_X, STAR_Y);
        Star { object, seconds }
    });
    *STARS.lock().unwrap() = Stars { all: all.collect(), are_placed: false };

    PARTS.set(Parts { background, bar, button, line, time });
    IS_OPEN.store(true, Relaxed);
    IS_BAR_SHOWN.store(true, Relaxed);
    IS_PLAYING.store(true, Relaxed);
    POSITION.store(0, Relaxed);
    LENGTH.store(0, Relaxed);
}

/// Above the line.
const STAR_Y: i32 = px(12);

/// What a press does now.
fn paint_button(_: Object, painter: &Painter) {
    if IS_PLAYING.load(Relaxed) {
        for x in [px(8), px(28)] {
            painter.fill((x, px(4)), (px(12), px(40)), look::WHITE, 255);
        }
    } else {
        painter.shape(&[(px(8), px(4)), (px(44), px(24)), (px(8), px(44))], look::WHITE);
    }
}

/// `value` as a part of 100, or 0 if `whole` is not known.
fn percent(value: u64, whole: u32) -> i32 {
    (value * 100).checked_div(whole.into()).unwrap_or(0) as _
}

fn show_time() {
    let Parts { line, time, .. } = PARTS.get();
    if MEDIA.load(Relaxed).is_null() {
        time.set_text("Bad file");
        line.set_value(0);
        return;
    }
    let (now, length) = (POSITION.load(Relaxed) as u32, LENGTH.load(Relaxed) as u32);
    let text = |ms: u32| format!("{:02}:{:02}", ms / 60_000, ms % 60_000 / 1000);
    time.set_text(&format!("{}/{}", text(now), text(length)));
    line.set_value(percent(now.into(), length));

    let mut stars = STARS.lock().unwrap();
    if !stars.are_placed {
        for star in &stars.all {
            let x = LINE.0 * percent(u64::from(star.seconds) * 1000, length) / 100;
            star.object.set_position(LINE_X + x - STAR / 2, STAR_Y);
        }
        stars.are_placed = length != 0;
    }
}

fn update() {
    let Parts { background, bar, button, .. } = PARTS.get();
    background.show(true);
    let is_shown = IS_BAR_SHOWN.load(Relaxed);
    bar.show(is_shown);
    if is_shown {
        button.repaint();
        show_time();
    }
}

/// The player calls this from its own thread.
unsafe extern "C" fn progress(info: *mut media_info_t) {
    // SAFETY: the player passes one.
    let media_info_t { playing_time, duration } = unsafe { info.read() };
    // The last two numbers are events: the end, and an error.
    if MEDIA.load(Relaxed).is_null() || playing_time >= 0xffff_fffe {
        return;
    }
    POSITION.store(playing_time as _, Relaxed);
    LENGTH.store(duration as _, Relaxed);
    let _lock = Lock::new();
    show_time();
    app::draw();
}

/// `PLAYER_*`
fn control(command: ffi::player_opt_t, argument: u32) {
    let media = MEDIA.load(Relaxed);
    if !media.is_null() {
        // SAFETY: the clip is open.
        unsafe { ffi::media_control(media.cast(), &mut player_cmd_t { opt: command, params: argument }) };
    }
}

/// Returns true if the clip was closed.
pub fn key(key: u8) -> bool {
    if !IS_OPEN.load(Relaxed) {
        return false;
    }
    info!("mplayer_on_key: {key}");
    match u32::from(key) {
        ffi::DIAL_KEY_PRESS => {
            close();
            return true;
        }
        ffi::DIAL_KEY_CLICK => {
            let was_playing = IS_PLAYING.fetch_xor(true, Relaxed);
            control(if was_playing { ffi::PLAYER_PAUSE } else { ffi::PLAYER_START }, 0);
        }
        ffi::DIAL_KEY_UP => seek(STEP_MS),
        ffi::DIAL_KEY_DOWN => seek(-STEP_MS),
        ffi::RIGHT_KEY_CLICK => {
            IS_BAR_SHOWN.fetch_xor(true, Relaxed);
        }
        _ => {}
    }
    update();
    false
}

fn seek(distance: i32) {
    let position = POSITION.load(Relaxed).saturating_add(distance).min(LENGTH.load(Relaxed)).max(0);
    POSITION.store(position, Relaxed);
    control(ffi::PLAYER_PAUSE, 0);
    control(ffi::PLAYER_SEEK, position as _);
    if IS_PLAYING.load(Relaxed) {
        control(ffi::PLAYER_START, 0);
    }
}

pub fn close() {
    let media = MEDIA.load(Relaxed);
    if !media.is_null() {
        // The player's thread may wait for the mutex, and this waits for it.
        // SAFETY: nobody uses the clip any more.
        app::without_lock(|| unsafe { ffi::media_exit(media.cast()) });
        MEDIA.store(std::ptr::null_mut(), Relaxed);
    }
    IS_OPEN.store(false, Relaxed);
    let Parts { background, bar, .. } = PARTS.get();
    // With everything on it.
    bar.delete();
    background.delete();
}
