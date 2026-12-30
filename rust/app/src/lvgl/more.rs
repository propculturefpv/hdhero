//! What the menu needs of LVGL besides the basics in `lvgl.rs`.

use std::ffi::CStr;

use super::{Object, Text, MAIN};
use crate::ffi;

/// The part of an object, or the state it is in, that a style is for.
pub type Part = u32;
/// The dial is on it.
pub const DIAL: Part = ffi::LV_STATE_FOCUSED;
/// The chosen one of several options.
pub const CHOSEN: Part = ffi::LV_STATE_CHECKED;
/// It cannot be used now.
pub const OFF: Part = ffi::LV_STATE_USER_1;
pub const KNOB: Part = ffi::LV_PART_KNOB;
/// The dial stops at the row.
pub const SELECTABLE: u32 = ffi::LV_OBJ_FLAG_USER_1;

/// `name(arguments) => function(what it gets after the object);`
macro_rules! calls {
    ($($(#[$about:meta])* $name:ident($($argument:ident: $type:ty),*) => $function:ident($($value:expr),*);)*) => {
        // SAFETY, for all of these: see `Object`.
        #[allow(clippy::undocumented_unsafe_blocks, clippy::unnecessary_cast)]
        impl Object {$(
            $(#[$about])*
            pub fn $name(self $(, $argument: $type)*) {
                if self.exists() {
                    unsafe { ffi::$function(self.0 $(, $value)*) };
                }
            }
        )*}
    };
}

calls! {
    /// How the text of a label behaves that is too long, `LV_LABEL_LONG_*`.
    set_long_mode(mode: u32) => lv_label_set_long_mode(mode as _);
    /// `LV_TEXT_ALIGN_*`
    align_text(align: u32) => lv_obj_set_style_text_align(align as _, MAIN);

    set_width(width: i32) => lv_obj_set_width(width as _);
    set_y(y: i32) => lv_obj_set_y(y as _);
    /// `LV_ALIGN_*`, and this far from there.
    align(align: u32, x: i32, y: i32) => lv_obj_align(align as _, x as _, y as _);
    /// 0 is behind all others, -1 in front of them.
    move_to_index(index: i32) => lv_obj_move_to_index(index);
    delete_children() => lv_obj_clean();

    add_flag(flag: u32) => lv_obj_add_flag(flag as _);
    clear_flag(flag: u32) => lv_obj_clear_flag(flag as _);
    add_state(state: u32) => lv_obj_add_state(state as _);
    clear_state(state: u32) => lv_obj_clear_state(state as _);

    set_background_of(color: ffi::lv_color_t, part: Part) => lv_obj_set_style_bg_color(color, part);
    set_background_opacity_of(opacity: u32, part: Part) => lv_obj_set_style_bg_opa(opacity as _, part);
    set_border_width(width: i32) => lv_obj_set_style_border_width(width as _, MAIN);


    set_padding_bottom(padding: i32) => lv_obj_set_style_pad_bottom(padding as _, MAIN);
    /// Between the columns, or between the rows, of what is in it.
    set_column_gap(gap: i32) => lv_obj_set_style_pad_column(gap as _, MAIN);
    set_row_gap(gap: i32) => lv_obj_set_style_pad_row(gap as _, MAIN);

    /// `LV_FLEX_FLOW_*`
    set_flex_flow(flow: u32) => lv_obj_set_flex_flow(flow as _);
    /// `LV_FLEX_ALIGN_*`, along the flow, across it, and of several rows.
    set_flex_align(along: u32, across: u32, rows: u32) => lv_obj_set_flex_align(along as _, across as _, rows as _);

    /// Of a text field.
    set_one_line(on: bool) => lv_textarea_set_one_line(on);


    set_bar_range(from: i32, to: i32) => lv_bar_set_range(from, to);
    set_slider_range(from: i32, to: i32) => lv_bar_set_range(from, to);

}

#[allow(clippy::undocumented_unsafe_blocks)] // See `Object`.
impl Object {
    pub fn slider(self) -> Self {
        unsafe { Self(ffi::lv_slider_create(self.0)) }
    }

    pub fn keyboard(self) -> Self {
        unsafe { Self(ffi::lv_keyboard_create(self.0)) }
    }

    /// Where a keyboard writes to.
    pub fn text_field(self) -> Self {
        unsafe { Self(ffi::lv_textarea_create(self.0)) }
    }

    pub fn set_field_text(self, text: impl Text) {
        if self.exists() {
            text.with(|text| unsafe { ffi::lv_textarea_set_text(self.0, text) });
        }
    }

    /// With nothing to see and no styles of its own, for other things to be in.
    pub fn area(self) -> Self {
        let area = self.panel();
        area.remove_all_styles();
        area.never_scroll();
        area
    }

    #[cfg(not(feature = "goggle"))]
    pub fn parent(self) -> Self {
        unsafe { Self(ffi::lv_obj_get_parent(self.0)) }
    }

    pub fn has_state(self, state: Part) -> bool {
        self.exists() && u32::from(unsafe { ffi::lv_obj_get_state(self.0) }) & state != 0
    }

    pub fn set_state(self, state: Part, on: bool) {
        if on != self.has_state(state) {
            if on {
                self.add_state(state);
            } else {
                self.clear_state(state);
            }
        }
    }

    /// Also of everything in it.
    pub fn set_state_of_all(self, state: Part, on: bool) {
        if self.exists() {
            self.set_state(state, on);
            for index in 0..unsafe { ffi::lv_obj_get_child_cnt(self.0) } {
                self.child(index as _).set_state_of_all(state, on);
            }
        }
    }

    /// The text of a label.
    pub fn text(self) -> String {
        if !self.exists() {
            return String::new();
        }
        unsafe { CStr::from_ptr(ffi::lv_label_get_text(self.0)) }.to_string_lossy().into_owned()
    }

    /// `set_text`, if it is another one. Returns whether it was.
    pub fn say(self, text: &str) -> bool {
        let is_new = self.exists() && self.text() != text;
        if is_new {
            self.set_text(text);
        }
        is_new
    }

    /// How wide the text of a label is in this font.
    pub fn text_width_in(self, font: &'static ffi::lv_font_t) -> i32 {
        text_width(&self.text(), font)
    }

    pub fn has_flag(self, flag: u32) -> bool {
        self.exists() && unsafe { ffi::lv_obj_has_flag(self.0, flag as _) }
    }

    #[cfg(not(feature = "goggle"))]
    pub fn height(self) -> i32 {
        unsafe { ffi::lv_obj_get_height(self.0) }.into()
    }

    pub fn width(self) -> i32 {
        unsafe { ffi::lv_obj_get_width(self.0) }.into()
    }

    /// Also if it was only just made, or is wrapped to its width.
    pub fn height_now(self) -> i32 {
        unsafe {
            ffi::lv_obj_update_layout(self.0);
            ffi::lv_obj_get_height(self.0).into()
        }
    }

    pub fn is_shown(self) -> bool {
        !self.has_flag(ffi::LV_OBJ_FLAG_HIDDEN)
    }

    pub fn remove_all_styles(self) {
        if self.exists() {
            let any = ffi::LV_PART_ANY | ffi::LV_STATE_ANY as u32;
            unsafe { ffi::lv_obj_remove_style(self.0, std::ptr::null_mut(), any) };
        }
    }

    pub fn child(self, index: i32) -> Self {
        unsafe { Self(ffi::lv_obj_get_child(self.0, index)) }
    }

    /// Of a slider.
    pub fn slider_value(self) -> i32 {
        unsafe { ffi::lv_bar_get_value(self.0) }
    }

    pub fn set_slider_value(self, value: i32) {
        if self.exists() {
            unsafe { ffi::lv_bar_set_value(self.0, value, ffi::LV_ANIM_OFF) };
        }
    }

    /// A picture that shows what is in `pixels`, which must stay there.
    pub fn canvas<const COUNT: usize>(
        self,
        pixels: *mut [ffi::lv_color_t; COUNT],
        width: usize,
        height: usize,
    ) -> Self {
        assert!(width * height <= COUNT);
        unsafe {
            let canvas = Self(ffi::lv_canvas_create(self.0));
            let kind = ffi::LV_IMG_CF_TRUE_COLOR as _;
            ffi::lv_canvas_set_buffer(canvas.0, pixels.cast(), width as _, height as _, kind);
            canvas
        }
    }

    /// For what is not here. It may be null.
    pub fn as_ptr(self) -> *mut ffi::lv_obj_t {
        self.0
    }
}

/// In pixels.
pub fn text_width(text: &str, font: &'static ffi::lv_font_t) -> i32 {
    let mut size = ffi::lv_point_t::default();
    // SAFETY: a C string and a table. This changes nothing else.
    text.with(|text| unsafe {
        ffi::lv_txt_get_size(&mut size, text, font, 0, 0, i16::MAX, ffi::LV_TEXT_FLAG_NONE as _)
    });
    size.x.into()
}
