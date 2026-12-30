//! Tells the pilot whose firmware this is, after each start until they do not
//! want to see it any more.

use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::look::{self, px};
use super::{app, question};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Lock, Object};
use crate::settings;

const SHOWN_FOR: Duration = Duration::from_secs(10);
enum Notice {
    /// It waits for the menu. If the goggles start with video, never cover that.
    Waiting,
    Shown(Popup),
    Done,
}

struct Popup {
    shade: Object,
    /// Close it, and close it for good.
    buttons: Vec<Object>,
    selected: usize,
    since: Instant,
}

static NOTICE: Mutex<Notice> = Mutex::new(Notice::Waiting);
static IS_SHOWN: AtomicBool = AtomicBool::new(false);

fn product_text(text: &'static [u8]) -> &'static str {
    CStr::from_bytes_with_nul(text).ok().and_then(|text| text.to_str().ok()).unwrap_or_default()
}

impl Popup {
    fn new() -> Self {
        let (shade, front) = question::front(Object::top_layer());
        let name = format!("{} {}", product_text(ffi::PRODUCT_NAME), product_text(ffi::PRODUCT_VERSION));
        let (_, mut y) = question::paragraph(front, px(46), &name, look::heading(), look::WHITE);
        for text in [tr(product_text(ffi::PRODUCT_DISCLAIMER)), product_text(ffi::PRODUCT_URL)] {
            if !text.is_empty() {
                y = question::paragraph(front, y + px(24), text, look::row(), look::WHITE).1;
            }
        }
        let names = [tr("Exit"), tr("Do Not Show Again")].map(str::to_owned);
        let buttons = question::add_buttons(front, y + px(36), &names);
        Self { shade, buttons, selected: 0, since: Instant::now() }
    }
}

impl Notice {
    fn show(&mut self) {
        *self = Self::Shown(Popup::new());
        IS_SHOWN.store(true, Relaxed);
    }

    fn end(&mut self) {
        if let Self::Shown(popup) = std::mem::replace(self, Self::Done) {
            popup.shade.delete();
        }
        IS_SHOWN.store(false, Relaxed);
    }
}

/// Any thread may call it.
#[no_mangle]
extern "C" fn fw_notice_popup_active() -> bool {
    IS_SHOWN.load(Relaxed)
}

/// The main loop calls it all the time.
#[no_mangle]
extern "C" fn fw_notice_tick() {
    let mut notice = NOTICE.lock().unwrap();
    // SAFETY: plain values.
    let is_starting = unsafe { (&raw const ffi::g_init_done).cast::<i32>().read_volatile() == 0 };
    // SAFETY: LVGL's mutex is held.
    if matches!(*notice, Notice::Done) || is_starting || unsafe { ffi::startup_screen_active() } {
        return;
    }
    // SAFETY: as above.
    let in_menu = unsafe { ffi::main_menu_is_shown() } && app::state() != ffi::APP_STATE_VIDEO;
    match &*notice {
        Notice::Waiting if in_menu && settings::read_bool(c"notice", c"unofficial_seen", false) => notice.end(),
        Notice::Waiting if in_menu => notice.show(),
        Notice::Shown(popup) if !in_menu || popup.since.elapsed() >= SHOWN_FOR => notice.end(),
        _ => {}
    }
}

/// The thread for the buttons calls it, without LVGL's mutex. Returns whether
/// the key was for the notice.
#[no_mangle]
extern "C" fn fw_notice_handle_key(key: ffi::fw_notice_key_t) -> bool {
    let _lock = Lock::new();
    let mut notice = NOTICE.lock().unwrap();
    let Notice::Shown(popup) = &mut *notice else { return false };
    match key {
        ffi::FW_NOTICE_KEY_UP | ffi::FW_NOTICE_KEY_DOWN => {
            popup.selected = 1 - popup.selected;
            question::select(&popup.buttons, popup.selected);
        }
        _ => {
            if key == ffi::FW_NOTICE_KEY_CLICK && popup.selected == 1 {
                settings::save_bool(c"notice", c"unofficial_seen", true);
            }
            notice.end();
        }
    }
    true
}
