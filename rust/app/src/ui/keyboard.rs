//! A keyboard on the screen that the dial goes through.

use std::ffi::{c_char, CStr, CString};
use std::sync::atomic::{AtomicU16, Ordering::Relaxed};

use super::look::{self, px};
use super::{style, widgets};
use crate::ffi;
use crate::lvgl::{Object, Text, MAIN};
use crate::shared::Shared;

const TEXT_SIZE: (i32, i32) = (look::WIDTH, px(88));
const KEYS_SIZE: (i32, i32) = (look::WIDTH, px(560));

const CHECKED: u32 = ffi::LV_BTNMATRIX_CTRL_CHECKED as u32;

/// The key that the dial is on.
static KEY: AtomicU16 = AtomicU16::new(0);
static PARTS: Shared<Parts> =
    Shared::new(Parts { keys: Object::NONE, text: Object::NONE, shade: Object::NONE, name: Object::NONE });

#[derive(Clone, Copy)]
struct Parts {
    keys: Object,
    text: Object,
    /// Black, over the page. All others are on it.
    shade: Object,
    /// What the text is for.
    name: Object,
}

/// The keys of three rows, how wide those of each row are, and the key that goes
/// to the next layout.
type Layout = (u32, [&'static str; 3], [u16; 3], &'static str);
const LAYOUTS: [Layout; 3] = [
    (ffi::LV_KEYBOARD_MODE_TEXT_LOWER as _, ["qwertyuiop", "asdfghjkl", "zxcvbnm"], [4, 3, 1], "ABC"),
    (ffi::LV_KEYBOARD_MODE_TEXT_UPPER as _, ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"], [4, 3, 1], "1#"),
    (ffi::LV_KEYBOARD_MODE_SPECIAL as _, ["1234567890", "+-*/=%!#<>,:;", "@\\_?$(){}[]'\"."], [1, 1, 1], "abc"),
];

/// LVGL keeps the layouts, so they are never freed.
fn add_layout(keyboard: Object, (mode, rows, widths, next): Layout) {
    let key = |text: &str| CString::new(text).unwrap_or_default().into_raw().cast_const();
    let symbol = |symbol: &'static [u8]| symbol.as_ptr().cast::<c_char>();
    let mut keys = Vec::new();
    let mut looks: Vec<ffi::lv_btnmatrix_ctrl_t> = Vec::new();
    for (row, width) in rows.into_iter().zip(widths) {
        for letter in row.chars() {
            keys.push(key(&letter.to_string()));
            looks.push(ffi::LV_BTNMATRIX_CTRL_POPOVER as u16 | width);
        }
        keys.push(c"\n".as_ptr());
    }
    let [left, right, delete]: [&'static [u8]; 3] =
        [ffi::LV_SYMBOL_LEFT, ffi::LV_SYMBOL_RIGHT, ffi::LV_SYMBOL_BACKSPACE];
    keys.extend([key(next), symbol(left), c" ".as_ptr(), symbol(right), symbol(delete), c"".as_ptr()]);
    let checked = CHECKED as u16;
    let special = (ffi::LV_BTNMATRIX_CTRL_NO_REPEAT | ffi::LV_BTNMATRIX_CTRL_CLICK_TRIG) as u16 | checked | 2;
    looks.extend([special, checked | 1, 4, checked | 1, special]);
    // SAFETY: both stay where they are, and end as LVGL expects.
    unsafe {
        ffi::lv_keyboard_set_map(keyboard.as_ptr(), mode as _, keys.leak().as_mut_ptr(), looks.leak().as_ptr());
    }
}

/// Once. It stays hidden until `open`.
pub fn create() {
    if PARTS.get().keys.exists() {
        return;
    }
    let shade = Object::screen().area();
    shade.set_position(0, look::CONTENT_Y);
    shade.set_size(look::SCREEN.0, look::SCREEN.1 - look::CONTENT_Y);
    shade.set_background(look::BLACK);
    shade.set_background_opacity(255);
    let name = widgets::text(shade, "", look::row(), look::LIGHT);
    name.set_position(look::MARGIN, 0);
    let (keys, text) = (shade.keyboard(), shade.text_field());
    // SAFETY: both exist until the end.
    unsafe { ffi::lv_keyboard_set_textarea(keys.as_ptr(), text.as_ptr()) };
    // First: where they are and how large is a style of LVGL too.
    for part in [keys, text] {
        part.remove_all_styles();
    }
    text.align(ffi::LV_ALIGN_TOP_LEFT as _, look::MARGIN, px(56));
    keys.align(ffi::LV_ALIGN_TOP_LEFT as _, look::MARGIN, px(180));
    keys.set_size(KEYS_SIZE.0, KEYS_SIZE.1);
    text.set_size(TEXT_SIZE.0, TEXT_SIZE.1);
    text.set_one_line(true);
    for layout in LAYOUTS {
        add_layout(keys, layout);
    }

    let [whole, key, dial, field, cursor] = &style::KEYBOARD;
    keys.add_style(whole, MAIN);
    keys.add_style(key, ffi::LV_PART_ITEMS);
    keys.add_style(dial, ffi::LV_PART_ITEMS | ffi::LV_STATE_CHECKED);
    keys.set_column_gap(px(12));
    keys.set_row_gap(px(12));
    text.add_style(field, MAIN);
    text.add_style(cursor, ffi::LV_PART_CURSOR | ffi::LV_STATE_FOCUSED);
    PARTS.set(Parts { keys, text, shade, name });
    close();
}

fn show(visible: bool) {
    let Parts { text, shade, .. } = PARTS.get();
    shade.show(visible);
    if visible {
        text.add_state(ffi::LV_STATE_FOCUSED);
    } else {
        text.clear_state(ffi::LV_STATE_FOCUSED);
    }
}

pub fn is_open() -> bool {
    PARTS.get().shade.is_shown()
}

/// `name` tells what the text is for.
pub fn open(name: &str) {
    PARTS.get().name.set_text(name);
    show(true);
}

pub fn close() {
    show(false);
    mark(0);
    set_text("");
}

fn mark(key: u16) {
    KEY.store(key, Relaxed);
    let keys = PARTS.get().keys.as_ptr();
    // SAFETY: the keyboard exists, and has this key.
    unsafe {
        ffi::lv_btnmatrix_clear_btn_ctrl_all(keys, CHECKED as _);
        ffi::lv_btnmatrix_set_btn_ctrl(keys, key, CHECKED as _);
    }
}

/// Of the layout that is shown.
fn key_count() -> u16 {
    // SAFETY: the keyboard exists. It starts with what a button matrix has.
    unsafe { (*PARTS.get().keys.as_ptr().cast::<ffi::lv_btnmatrix_t>()).btn_cnt }
}

/// The dial was turned.
pub fn turn(key: u8) {
    let count = i32::from(key_count());
    // Up goes to the right, unlike in the menu.
    let step = if u32::from(key) == ffi::DIAL_KEY_UP { 1 } else { -1 };
    mark((i32::from(KEY.load(Relaxed)) + step).rem_euclid(count) as _);
}

/// The dial was pressed.
pub fn press() {
    let keys = PARTS.get().keys.as_ptr();
    let mut key = KEY.load(Relaxed);
    // SAFETY: the keyboard exists, and has this key.
    let changes_layout = unsafe {
        let text = CStr::from_ptr(ffi::lv_btnmatrix_get_btn_text(keys, key)).to_bytes();
        let changes_layout = LAYOUTS.iter().any(|(.., next)| next.as_bytes() == text);
        ffi::lv_btnmatrix_set_selected_btn(keys, key);
        ffi::lv_event_send(keys, ffi::LV_EVENT_VALUE_CHANGED, (&raw mut key).cast());
        changes_layout
    };
    // The layouts have different numbers of keys. Stay on this one, the first of
    // the last row.
    mark(if changes_layout { key_count() - 5 } else { key });
}

pub fn set_text(text: impl Text) {
    PARTS.get().text.set_field_text(text);
}

/// What the pilot has typed.
pub fn text() -> String {
    // SAFETY: the text field exists, and its text is a C string.
    let text = unsafe { CStr::from_ptr(ffi::lv_textarea_get_text(PARTS.get().text.as_ptr())) };
    text.to_string_lossy().into_owned()
}
