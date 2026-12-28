//! A keyboard on the screen that the dial goes through.

use std::ffi::{c_char, c_int, CStr, CString};
use std::sync::atomic::{AtomicU16, Ordering::Relaxed};

use super::{look, style};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Object, Text, MAIN};
use crate::osd;
use crate::shared::Shared;

const TEXT_SIZE: (i32, i32) = if look::IS_SMALL { (980, 40) } else { (1416, 60) };
const TEXT_BOTTOM: i32 = if look::IS_SMALL { -250 } else { -372 };
const KEYS_SIZE: (i32, i32) = if look::IS_SMALL { (980, 250) } else { (1416, 374) };

const CHECKED: u32 = ffi::LV_BTNMATRIX_CTRL_CHECKED as u32;

/// The key that the dial is on.
static KEY: AtomicU16 = AtomicU16::new(0);
static PARTS: Shared<Parts> = Shared::new(Parts { keys: Object::NONE, text: Object::NONE, help: [Object::NONE; 6] });

#[derive(Clone, Copy)]
struct Parts {
    keys: Object,
    text: Object,
    /// Pictures and texts that say what the buttons do.
    help: [Object; 6],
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
    let screen = Object::screen();
    let (keys, text) = (screen.keyboard(), screen.text_field());
    // SAFETY: both exist until the end.
    unsafe { ffi::lv_keyboard_set_textarea(keys.as_ptr(), text.as_ptr()) };
    text.align(ffi::LV_ALIGN_BOTTOM_MID as _, 0, TEXT_BOTTOM);
    keys.set_size(KEYS_SIZE.0, KEYS_SIZE.1);
    text.set_size(TEXT_SIZE.0, TEXT_SIZE.1);
    text.set_one_line(true);
    for layout in LAYOUTS {
        add_layout(keys, layout);
    }

    let [whole, key, field, cursor] = &style::KEYBOARD;
    keys.add_style(whole, MAIN);
    keys.add_style(key, ffi::LV_PART_ITEMS | ffi::LV_STATE_CHECKED);
    text.add_style(field, MAIN);
    text.add_style(cursor, ffi::LV_PART_CURSOR | ffi::LV_STATE_FOCUSED);
    let key_color = if look::IS_SMALL { look::BUTTON } else { look::TEXT };
    keys.set_background_of(key_color, ffi::LV_PART_ITEMS);

    let press = format!("{}: {}\n{}: {}", tr("Click"), tr("Close Keyboard"), tr("Hold"), tr("Erase Text"));
    let (y, text_y, button_y) = if look::IS_SMALL { (64, 96, 85) } else { (100, 130, 116) };
    let x = if look::IS_SMALL { [346, 450, 612, 710, 822, 905] } else { [520, 620, 920, 1020, 1270, 1360] };
    let picture = |file, x| {
        let picture = screen.image();
        picture.add_flag(ffi::LV_OBJ_FLAG_FLOATING);
        picture.never_scroll();
        picture.set_position(x, y);
        picture.set_image_file(&osd::picture(file, false));
        picture
    };
    let label = |text: &str, x, y, has_colors| {
        let label = screen.label();
        label.add_style(&style::PAGE_LIST, MAIN);
        label.set_text(text);
        label.set_font(look::menu_font());
        label.align_text(ffi::LV_TEXT_ALIGN_LEFT);
        label.set_position(x, y);
        label.allow_colors(has_colors);
        label
    };
    let help = [
        picture("dial_scroll.png", x[0]),
        label(tr("Highlight Key"), x[1], text_y, false),
        picture("dial_click.png", x[2]),
        label(tr("Select Key"), x[3], text_y, true),
        picture("right_button.png", x[4]),
        label(&press, x[5], button_y, true),
    ];
    PARTS.set(Parts { keys, text, help });
    close();
}

fn show(visible: bool) {
    let Parts { keys, text, help } = PARTS.get();
    for part in [keys, text].into_iter().chain(help) {
        part.show(visible);
    }
    if visible {
        text.add_state(ffi::LV_STATE_FOCUSED);
    } else {
        text.clear_state(ffi::LV_STATE_FOCUSED);
    }
}

pub fn is_open() -> bool {
    PARTS.get().keys.is_shown()
}

pub fn open() {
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

// For the pages that are still C.

#[no_mangle]
extern "C" fn keyboard_active() -> bool {
    is_open()
}

#[no_mangle]
extern "C" fn keyboard_open() {
    open();
}

#[no_mangle]
extern "C" fn keyboard_close() {
    close();
}

#[no_mangle]
extern "C" fn keyboard_scroll(key: u8) {
    turn(key);
}

#[no_mangle]
extern "C" fn keyboard_press() {
    press();
}

#[no_mangle]
extern "C" fn keyboard_clear_text() {
    set_text("");
}

/// # Safety
/// `text` must be a C string.
#[no_mangle]
unsafe extern "C" fn keyboard_set_text(text: *const c_char) {
    // SAFETY: promised by the caller.
    set_text(unsafe { CStr::from_ptr(text) });
}

/// Leaves the buffer as it is if there is no text.
///
/// # Safety
/// `buffer` must have room for `size` bytes.
#[no_mangle]
unsafe extern "C" fn keyboard_get_text(buffer: *mut c_char, size: u32) -> c_int {
    let text = text();
    if text.is_empty() {
        return 0;
    }
    // SAFETY: promised by the caller.
    unsafe { crate::c::put(buffer, size as _, &text) }
}
