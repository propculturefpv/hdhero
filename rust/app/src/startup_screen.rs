//! The first picture after the goggles are turned on: our logo, the version, and
//! how far the video is when they start on a video source.
//!
//! It only covers the time that they need anyway. Nothing waits for it, except
//! the notice about the firmware, which would be hidden behind it. The logo moves
//! if its parts are there too, see `parts`.

mod parts;

use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::ffi::{self, g_setting};
use crate::log::{error, info};
use crate::lvgl::{percent, rgb, Lock, Object};
use crate::osd;
use parts::Moving;

/// `render.sh` in `utilities/splash` makes it. A pilot can put another one on the
/// card, in the same folder.
const LOGO: &str = "startup.png";

/// Not quite black, as black is what the video shines through. So is that of the logo.
const BLACK: ffi::lv_color_t = rgb(1, 1, 1);

/// In front of the menu it stays this long, so that one can see what it is.
const IN_MENU: Duration = Duration::from_millis(2500);
/// And never longer than this, even if the video does not come.
const MOST: Duration = Duration::from_secs(20);

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The pilot used a button.
static LEFT: AtomicBool = AtomicBool::new(false);
static LIT_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// What there is to see, which only LVGL's timer and `show` use.
static PARTS: Mutex<Option<Parts>> = Mutex::new(None);

struct Parts {
    cover: Object,
    bar: Object,
    moving: Option<Moving>,
    /// The size of the display that they were made for.
    width: i32,
}

/// What decides whether it is over.
struct Now {
    /// `None` before the screens are on.
    lit_for: Option<Duration>,
    left: bool,
    /// The video is there, or LVGL has another size for it.
    is_replaced: bool,
    /// The video is on its way. It would only uncover the menu for a moment.
    is_loading: bool,
}

impl Now {
    fn is_over(&self) -> bool {
        let Some(lit_for) = self.lit_for else { return false };
        // The picture of a camera is what matters: do not cover it for a moment.
        self.left || self.is_replaced || lit_for >= if self.is_loading { MOST } else { IN_MENU }
    }
}

/// Whether a source comes next. Opening one keeps the main thread busy, and then the
/// video replaces the logo.
fn leads_to_source() -> bool {
    // SAFETY: plain numbers.
    let setting = unsafe { g_setting.autoscan };
    setting.source != ffi::SETTING_AUTOSCAN_SOURCE_HDZERO || setting.status != ffi::SETTING_AUTOSCAN_STATUS_OFF
}

/// Do `work` on another thread, and let the logo move meanwhile. The work must not
/// use LVGL. This takes no longer than the work, so the logo may have to jump to its
/// end, as nothing draws it while a source is opened.
pub fn play_during(work: impl FnOnce() + Send + 'static) {
    if !ACTIVE.load(Relaxed) {
        return work();
    }
    let began = Instant::now();
    let work = std::thread::spawn(work);
    while !work.is_finished() {
        let lock = Lock::new();
        // SAFETY: LVGL's mutex is held.
        unsafe { ffi::lv_timer_handler() };
        drop(lock);
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = work.join();
    info!("startup screen: was up during {} ms of work", began.elapsed().as_millis());
    if !leads_to_source() {
        return;
    }
    let _lock = Lock::new();
    if let Some(moving) = PARTS.lock().unwrap().as_mut().and_then(|parts| parts.moving.as_mut()) {
        if let Some(done) = moving.finish() {
            tell(done);
        }
    }
    // SAFETY: LVGL's mutex is held, and a null pointer means its only display.
    unsafe { ffi::lv_refr_now(std::ptr::null_mut()) };
}

fn tell((pictures, time): (u32, Duration)) {
    info!("startup screen: {pictures} pictures in {} ms", time.as_millis());
}

/// How long the logo may move. What is left of `IN_MENU` has to show it at rest for
/// a moment. `None`: too short, so it is at rest at once.
fn time_to_move(lit_for: Duration, is_loading: bool) -> Option<Duration> {
    const REST: Duration = Duration::from_millis(400);
    const LEAST: Duration = Duration::from_millis(500);
    if is_loading {
        return Some(parts::LENGTH);
    }
    let left = IN_MENU.saturating_sub(lit_for + REST);
    (left >= LEAST).then(|| left.min(parts::LENGTH))
}

fn width_of_display() -> i32 {
    // SAFETY: LVGL has its display, and a null pointer means that one.
    unsafe { ffi::lv_disp_get_hor_res(std::ptr::null_mut()).into() }
}

#[no_mangle]
extern "C" fn startup_screen_show() {
    let width = width_of_display();
    let is_large = width >= 1600;
    // In 720 lines, two thirds of the size.
    let scale = |length: i32| if is_large { length } else { length * 2 / 3 };

    let cover = Object::top_layer().panel();
    cover.never_scroll();
    cover.set_size(percent(100), percent(100));
    cover.set_background(BLACK);
    cover.set_background_opacity(255);
    cover.set_border(0, BLACK);
    cover.set_corner_radius(0);
    cover.set_padding(0);

    let file = osd::existing_picture(LOGO, is_large);
    let moving = file.as_ref().and_then(|logo| Moving::create(cover, logo, is_large));
    if moving.is_some() {
        // It has the logo.
    } else if let Some(file) = file {
        let logo = cover.image();
        logo.set_image_file(&file);
        logo.center(0, scale(-70));
    } else {
        error!("there is no {LOGO}");
        let name = cover.label();
        name.set_text(CStr::from_bytes_with_nul(ffi::PRODUCT_NAME).unwrap_or_default());
        name.set_text_color(rgb(0xff, 0xb0, 0));
        name.center(0, scale(-70));
    }

    let bar = cover.bar();
    bar.set_size(scale(560), scale(9));
    bar.center(0, scale(270));
    bar.set_corner_radius(0);
    bar.set_background(rgb(0x30, 0x30, 0x30));
    bar.set_background_opacity(255);
    bar.set_filling(rgb(0xff, 0xb0, 0));
    bar.show(false);

    let label = cover.label();
    let version = CStr::from_bytes_with_nul(ffi::PRODUCT_VERSION).unwrap_or_default();
    label.set_text(&CString::new(format!("Version {}", version.to_string_lossy())).unwrap_or_default());
    label.set_text_color(rgb(0x9a, 0x9a, 0x9a));
    label.center(0, scale(330));

    *PARTS.lock().unwrap() = Some(Parts { cover, bar, moving, width });
    ACTIVE.store(true, Relaxed);
    // SAFETY: the caller has LVGL to itself, and the function fits.
    unsafe { ffi::lv_timer_create(Some(tick), 50, std::ptr::null_mut()) };
}

#[no_mangle]
extern "C" fn startup_screen_lit() {
    *LIT_AT.lock().unwrap() = Some(Instant::now());
}

#[no_mangle]
extern "C" fn startup_screen_active() -> bool {
    ACTIVE.load(Relaxed)
}

/// The pilot wants to go on. Any thread may call it.
pub fn leave() {
    LEFT.store(true, Relaxed);
}

/// LVGL calls it with its mutex held.
unsafe extern "C" fn tick(timer: *mut ffi::lv_timer_t) {
    let mut parts = PARTS.lock().unwrap();
    let Some(Parts { cover, bar, moving, width }) = &mut *parts else { return };
    // SAFETY: plain numbers.
    let (is_waiting, progress, in_video) = unsafe {
        (
            (&raw const ffi::progress_bar.start).read_volatile() != 0,
            (&raw const ffi::progress_bar.val).read_volatile(),
            ffi::g_app_state == ffi::APP_STATE_VIDEO,
        )
    };
    let now = Now {
        lit_for: LIT_AT.lock().unwrap().map(|at| at.elapsed()),
        left: LEFT.load(Relaxed),
        is_replaced: in_video && osd::is_shown() || width_of_display() != *width,
        is_loading: is_waiting || in_video,
    };
    if now.is_over() {
        cover.delete();
        // Only now, as LVGL drew the pictures that are in it.
        *parts = None;
        ACTIVE.store(false, Relaxed);
        // SAFETY: LVGL allows a timer to delete itself.
        unsafe { ffi::lv_timer_del(timer) };
    } else {
        bar.show(is_waiting);
        bar.set_value(progress);
        let Some((moving, lit_for)) = moving.as_mut().zip(now.lit_for) else { return };
        let is_done = moving.go_on(|| if leads_to_source() {
            Some(parts::QUICK)
        } else {
            time_to_move(lit_for, now.is_loading)
        });
        if let Some(done) = is_done {
            tell(done);
        }
        // SAFETY: LVGL passes the timer.
        unsafe { ffi::lv_timer_set_period(timer, if moving.is_moving() { 10 } else { 50 }) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(ms: u64) -> Now {
        let lit_for = Some(Duration::from_millis(ms));
        Now { lit_for, left: false, is_replaced: false, is_loading: false }
    }

    #[test]
    fn stays_for_a_moment_in_front_of_the_menu() {
        assert!(!menu(0).is_over());
        assert!(!menu(2400).is_over());
        assert!(menu(2500).is_over());
    }

    #[test]
    fn the_logo_only_moves_in_the_time_that_there_is() {
        let ms = Duration::from_millis;
        assert_eq!(time_to_move(ms(100), false), Some(parts::LENGTH));
        assert_eq!(time_to_move(ms(1200), false), Some(ms(900)));
        assert_eq!(time_to_move(ms(1700), false), None);
        assert_eq!(time_to_move(ms(9000), false), None);
        assert_eq!(time_to_move(ms(9000), true), Some(parts::LENGTH));
    }

    #[test]
    fn waits_until_the_screens_are_on() {
        assert!(!Now { lit_for: None, left: true, ..menu(0) }.is_over());
    }

    #[test]
    fn a_button_ends_it() {
        assert!(Now { left: true, ..menu(0) }.is_over());
        assert!(Now { left: true, is_loading: true, ..menu(0) }.is_over());
    }

    #[test]
    fn never_covers_the_video() {
        assert!(Now { is_replaced: true, ..menu(0) }.is_over());
        assert!(Now { is_replaced: true, is_loading: true, ..menu(0) }.is_over());
    }

    #[test]
    fn stays_while_the_video_is_on_its_way_but_not_forever() {
        let loading = |ms| Now { is_loading: true, ..menu(ms) };
        assert!(!loading(9000).is_over());
        assert!(loading(20_000).is_over());
    }
}
