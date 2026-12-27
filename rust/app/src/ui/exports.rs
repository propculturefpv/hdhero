//! The widgets for the pages that are still C. See `src/ui/page_common.h`.
#![allow(clippy::too_many_arguments)]

use std::ffi::{c_char, c_int, c_void, CStr};

use super::widgets::{self, Choice, CompactChoice, Dropdown, Rows, Slider};
use crate::ffi::lv_font_t;
use crate::language::tr;
use crate::lvgl::{Cells, Object, Text};

/// A text of the C side. The functions below may only get texts that exist.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct CText(*const c_char);

impl Text for CText {
    fn with<R>(&self, use_it: impl FnOnce(*const c_char) -> R) -> R {
        use_it(self.0)
    }
}

#[no_mangle]
extern "C" fn create_text(_: *mut c_void, parent: Object, _: bool, text: CText, _: u8) -> c_int {
    // SAFETY: a C string.
    let text = unsafe { CStr::from_ptr(text.0) };
    widgets::title(parent, tr(text.to_str().unwrap_or_default()));
    0
}

#[no_mangle]
extern "C" fn create_select_item(rows: &Rows, parent: Object) {
    rows.create(parent);
}

#[no_mangle]
extern "C" fn set_select_item(rows: &Rows, row: c_int) {
    rows.mark(usize::try_from(row).ok());
}

#[no_mangle]
extern "C" fn create_msgbox_item(title: CText, text: CText) -> Object {
    widgets::message_box(title, text)
}

#[no_mangle]
extern "C" fn create_label_item(parent: Object, text: CText, column: c_int, row: c_int, columns: c_int) -> Object {
    widgets::label(parent, text, column as _, row as _, columns as _)
}

#[no_mangle]
extern "C" fn create_info_item(parent: Object, text: CText, column: c_int, row: c_int, columns: c_int) -> Object {
    widgets::info(parent, text, column as _, row as _, columns as _)
}

#[no_mangle]
extern "C" fn create_label_item_compact(
    parent: Object,
    text: CText,
    column: c_int,
    row: c_int,
    columns: c_int,
    height: c_int,
    align_text: u8,
    align: u8,
    font: &'static lv_font_t,
) -> Object {
    let label = widgets::compact_label(parent, text, (Cells(column as _, columns as _), row as _), height, font);
    label.align_text(align_text.into());
    label.place((align.into(), crate::lvgl::CENTER), Cells(column as _, columns as _), Cells(row as _, 1));
    label
}

#[no_mangle]
extern "C" fn create_btn_item(parent: Object, text: CText, column: c_int, row: c_int) {
    widgets::button(parent, text, column as _, row as _);
}

#[no_mangle]
extern "C" fn create_dropdown_item(
    parent: Object,
    options: CText,
    column: c_int,
    row: c_int,
    width: c_int,
    height: c_int,
    columns: c_int,
    padding_top: c_int,
    align: u8,
    font: &'static lv_font_t,
) -> Object {
    let columns = Cells(column as _, columns as _);
    let size = (width, height);
    let look = Dropdown { columns, row: row as _, size, padding_top, align: align.into(), font };
    widgets::dropdown(parent, options, &look)
}

#[no_mangle]
extern "C" fn create_slider_item(
    slider: &mut Slider,
    parent: Object,
    name: CText,
    most: c_int,
    value: c_int,
    row: c_int,
) {
    *slider = Slider::new(parent, name, most, value, row as _);
}

#[no_mangle]
extern "C" fn create_slider_item_compact(
    slider: &mut Slider,
    parent: Object,
    name: CText,
    most: c_int,
    value: c_int,
    row: c_int,
    font: &'static lv_font_t,
) {
    *slider = Slider::compact(parent, name, most, value, row as _, font);
}

#[no_mangle]
extern "C" fn update_slider_item_with_value(slider: &Slider, value: c_int) {
    slider.set(value);
}

#[no_mangle]
extern "C" fn slider_show(slider: &Slider, visible: bool) {
    slider.show(visible);
}

#[no_mangle]
extern "C" fn slider_enable(slider: &Slider, enabled: bool) {
    slider.enable(enabled);
}

#[no_mangle]
extern "C" fn create_btn_group_item(
    choice: &Choice,
    parent: Object,
    count: c_int,
    name: CText,
    a: CText,
    b: CText,
    c: CText,
    d: CText,
    row: c_int,
) {
    choice.create(parent, name, &[a, b, c, d][..count as usize], row as _);
}

#[no_mangle]
extern "C" fn create_btn_group_item2(
    choice: &Choice,
    parent: Object,
    count: c_int,
    name: CText,
    a: CText,
    b: CText,
    c: CText,
    d: CText,
    e: CText,
    f: CText,
    row: c_int,
) {
    choice.create_in_two_rows(parent, name, &[a, b, c, d, e, f][..count as usize], row as _);
}

#[no_mangle]
extern "C" fn create_btn_group_item_compact(
    choice: &Choice,
    parent: Object,
    count: c_int,
    name: CText,
    a: CText,
    b: CText,
    c: CText,
    d: CText,
    row: c_int,
    height: c_int,
    arrow_percent: c_int,
    font: &'static lv_font_t,
) {
    let look = CompactChoice { height, arrow_percent, font };
    choice.create_compact(parent, name, &[a, b, c, d][..count as usize], row as _, &look);
}

#[no_mangle]
extern "C" fn btn_group_set_sel(choice: &Choice, option: c_int) {
    choice.select(option);
}

#[no_mangle]
extern "C" fn btn_group_get_sel(choice: &Choice) -> c_int {
    choice.selected()
}

#[no_mangle]
extern "C" fn btn_group_toggle_sel(choice: &Choice) {
    choice.select_next();
}

#[no_mangle]
extern "C" fn btn_group_show(choice: &Choice, visible: bool) {
    choice.show(visible);
}

#[no_mangle]
extern "C" fn btn_group_enable(choice: &Choice, enabled: bool) {
    choice.enable(enabled);
}
