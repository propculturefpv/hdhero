//! Tells the pilot whose firmware this is, after each start until they do not
//! want to see it any more.

use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{app, look};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{percent, rgb, Lock, Object, Text, FIT};
use crate::settings;

const SHOWN_FOR: Duration = Duration::from_secs(10);
enum Notice {
    /// It waits for the menu. If the goggles start with video, never cover that.
    Waiting,
    Shown(Popup),
    Done,
}

struct Popup {
    panel: Object,
    /// Close it, and close it for good.
    buttons: [Object; 2],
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
        // SAFETY: a null pointer means the only display.
        let is_large = unsafe { ffi::lv_disp_get_hor_res(std::ptr::null_mut()) } >= 1600;
        let panel = Object::top_layer().panel();
        panel.set_size(if is_large { 1000 } else { 760 }, FIT);
        panel.never_scroll();
        panel.set_background(look::PANEL);
        panel.set_background_opacity(255);
        panel.set_border(3, look::ACCENT);
        panel.set_corner_radius(4);
        panel.set_padding(if is_large { 32 } else { 24 });
        panel.set_row_gap(if is_large { 20 } else { 14 });
        panel.set_flex_flow(ffi::LV_FLEX_FLOW_COLUMN);
        panel.center(0, 0);

        let white = rgb(0xff, 0xff, 0xff);
        let name = format!("{} {}", product_text(ffi::PRODUCT_NAME), product_text(ffi::PRODUCT_VERSION));
        add_text(panel, &name, look::ACCENT);
        add_text(panel, tr(product_text(ffi::PRODUCT_DISCLAIMER)), white);
        let page = product_text(ffi::PRODUCT_URL);
        if !page.is_empty() {
            add_text(panel, page, white);
        }

        let row = panel.panel();
        row.set_size(percent(100), FIT);
        row.never_scroll();
        row.set_background_opacity(0);
        row.set_border_width(0);
        row.set_padding(0);
        row.set_column_gap(16);
        row.set_flex_flow(ffi::LV_FLEX_FLOW_ROW_WRAP);
        let buttons = [tr("Exit"), tr("Do Not Show Again")].map(|text| add_button(row, text));

        let popup = Self { panel, buttons, selected: 0, since: Instant::now() };
        popup.mark();
        popup
    }

    fn mark(&self) {
        for (i, button) in self.buttons.into_iter().enumerate() {
            let (background, text) = match i == self.selected {
                true => (look::ACCENT, rgb(0, 0, 0)),
                false => (look::BUTTON, rgb(0xff, 0xff, 0xff)),
            };
            button.set_background(background);
            button.set_text_color(text);
        }
    }
}

fn add_text(panel: Object, text: impl Text, color: ffi::lv_color_t) {
    let label = panel.label();
    label.set_text(text);
    label.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
    label.set_width(percent(100));
    label.set_font(look::text_font());
    label.set_text_color(color);
}

fn add_button(row: Object, text: &str) -> Object {
    let button = row.panel();
    button.set_size(FIT, FIT);
    button.never_scroll();
    button.clear_flag(ffi::LV_OBJ_FLAG_CLICKABLE);
    button.set_corner_radius(4);
    button.set_border_width(0);
    button.set_padding_of(12, 24, crate::lvgl::MAIN);
    let label = button.label();
    label.set_text(text);
    label.set_font(look::text_font());
    button
}

impl Notice {
    fn show(&mut self) {
        *self = Self::Shown(Popup::new());
        IS_SHOWN.store(true, Relaxed);
    }

    fn end(&mut self) {
        if let Self::Shown(popup) = std::mem::replace(self, Self::Done) {
            popup.panel.delete();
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
            popup.mark();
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
