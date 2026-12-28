//! What is on the screen while a clip plays: how far it is, and its stars.
//! `player.rs` plays it.

use std::ffi::{c_void, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering::Relaxed};
use std::sync::Mutex;

use super::playback::with_suffix;
use super::{app, look, style};
use crate::ffi::{self, lv_color_t, lv_img_dsc_t, media_info_t, player_cmd_t};
use crate::log::{error, info};
use crate::lvgl::{rgb, Lock, Object, INDICATOR, KNOB, MAIN, PRESSED};
use crate::shared::Shared;

extern "C" {
    static img_Play_0: lv_img_dsc_t;
    static img_Stop_0: lv_img_dsc_t;
    static img_star: lv_img_dsc_t;
}

const SCREEN: (i32, i32) = if look::IS_SMALL { (1280, 720) } else { (1920, 1080) };
const BAR: (i32, i32) = if look::IS_SMALL { (460, 56) } else { (700, 84) };
const BUTTON: i32 = if look::IS_SMALL { 32 } else { 48 };
const GAP: i32 = if look::IS_SMALL { 4 } else { 16 };
const LINE: (i32, i32) = if look::IS_SMALL { (260, 2) } else { (400, 3) };
/// Where the line starts.
const LINE_X: i32 = GAP + BUTTON + GAP;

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

    let bar = screen.panel();
    bar.never_scroll();
    bar.set_size(BAR.0, BAR.1);
    bar.set_position((SCREEN.0 - BAR.0) >> 1, SCREEN.1 - 160);
    bar.set_background(rgb(0x26, 0x26, 0x26));
    bar.set_opacity(90);
    bar.set_corner_radius(0);
    bar.set_border_width(0);

    let button = bar.image();
    button.set_size(BUTTON, BUTTON);
    button.set_position(GAP, 0);

    let line = bar.slider();
    line.remove_all_styles();
    line.add_style(&style::SLIDER, MAIN);
    line.add_style(&style::SLIDER_FILLING, INDICATOR);
    line.add_style(&style::SLIDER_PRESSED, INDICATOR | PRESSED);
    line.add_style(&style::SLIDER_KNOB, KNOB);
    line.add_style(&style::SLIDER_PRESSED, KNOB | PRESSED);
    line.set_position(LINE_X, 20);
    line.set_size(LINE.0, LINE.1);
    line.set_slider_range(0, 100);
    line.set_slider_value(0);

    let time = bar.label();
    time.set_text("00:00/00:00");
    // SAFETY: never written to.
    time.set_font(unsafe {
        if look::IS_SMALL {
            &ffi::lv_font_montserrat_14
        } else {
            &ffi::lv_font_montserrat_26
        }
    });
    time.align_text(ffi::LV_TEXT_ALIGN_CENTER);
    time.set_padding_top(12);
    time.set_long_mode(ffi::LV_LABEL_LONG_SCROLL_CIRCULAR);
    time.set_text_color(rgb(0xc0, 0xc0, 0xc0));
    time.set_position(LINE_X + LINE.0 + GAP, 0);
    time.set_size(160, BUTTON);

    let all = stars.iter().map(|&seconds| {
        let object = bar.image();
        // SAFETY: never written to.
        object.set_image(unsafe { &img_star });
        object.set_position(LINE_X, 20);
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

/// `value` as a part of 100, or 0 if `whole` is not known.
fn percent(value: u64, whole: u32) -> i32 {
    (value * 100).checked_div(whole.into()).unwrap_or(0) as _
}

fn show_time() {
    let Parts { line, time, .. } = PARTS.get();
    if MEDIA.load(Relaxed).is_null() {
        time.set_text("Bad file");
        line.set_slider_value(0);
        return;
    }
    let (now, length) = (POSITION.load(Relaxed) as u32, LENGTH.load(Relaxed) as u32);
    let text = |ms: u32| format!("{:02}:{:02}", ms / 60_000, ms % 60_000 / 1000);
    time.set_text(&format!("{}/{}", text(now), text(length)));
    line.set_slider_value(percent(now.into(), length));

    let mut stars = STARS.lock().unwrap();
    if !stars.are_placed {
        // SAFETY: never written to.
        let half = unsafe { img_star.header.w() } as i32 / 2;
        for star in &stars.all {
            let x = LINE.0 * percent(u64::from(star.seconds) * 1000, length) / 100;
            star.object.set_position(LINE_X + x - half, 20);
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
        // SAFETY: never written to.
        button.set_image(unsafe {
            if IS_PLAYING.load(Relaxed) {
                &img_Stop_0
            } else {
                &img_Play_0
            }
        });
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

fn close() {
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
