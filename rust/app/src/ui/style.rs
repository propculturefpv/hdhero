//! Styles that several objects share. LVGL reads them while it draws.

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;

use super::look;
use crate::ffi::{self, lv_color_t, lv_style_t};
use crate::lvgl::rgb;

#[repr(transparent)]
pub struct Style(UnsafeCell<lv_style_t>);

// SAFETY: `init` fills it before the first object exists.
unsafe impl Sync for Style {}

/// Each sets one property, and gives back the style for the next one.
macro_rules! setters {
    ($($name:ident($type:ty) => $($function:ident)+;)*) => {$(
        fn $name(&self, value: $type) -> &Self {
            // SAFETY: LVGL has initialized it, and nobody else uses it yet.
            unsafe { $(ffi::$function(self.as_ptr(), value as _);)+ }
            self
        }
    )*};
}

macro_rules! color_setters {
    ($($name:ident => $function:ident;)*) => {$(
        fn $name(&self, color: lv_color_t) -> &Self {
            // SAFETY: as above.
            unsafe { ffi::$function(self.as_ptr(), color) };
            self
        }
    )*};
}

impl Style {
    const fn new() -> Self {
        // SAFETY: LVGL's own `lv_style_init` fills it with zeros too.
        Self(UnsafeCell::new(unsafe { MaybeUninit::zeroed().assume_init() }))
    }

    pub fn as_ptr(&self) -> *mut lv_style_t {
        self.0.get()
    }

    /// Empty again.
    fn start(&self) -> &Self {
        // SAFETY: all zeros, or a style that LVGL has made.
        unsafe {
            ffi::lv_style_reset(self.as_ptr());
            ffi::lv_style_init(self.as_ptr());
        }
        self
    }

    setters! {
        opacity(u32) => lv_style_set_bg_opa;
        radius(i32) => lv_style_set_radius;
        border(i32) => lv_style_set_border_width;
        padding_top(i32) => lv_style_set_pad_top;
        padding_left(i32) => lv_style_set_pad_left;
        padding_y(i32) => lv_style_set_pad_top lv_style_set_pad_bottom;
        padding_x(i32) => lv_style_set_pad_left lv_style_set_pad_right;
        align(u32) => lv_style_set_align;
        align_text(u32) => lv_style_set_text_align;
    }

    color_setters! {
        background => lv_style_set_bg_color;
        text => lv_style_set_text_color;
        border_color => lv_style_set_border_color;
    }
}

macro_rules! styles {
    ($($(#[$about:meta])* $name:ident = $c_name:literal;)*) => {$(
        $(#[$about])*
        #[export_name = $c_name]
        pub static $name: Style = Style::new();
    )*};
}

styles! {
    /// The list of pages.
    PAGE_LIST = "style_rootmenu";
    PAGE = "style_subpage";
    /// The part of a page with the title and everything under it.
    SECTION = "style_submenu";
    /// The rows of a page.
    CONTENT = "style_context";
    STATUS_BAR = "style_statusbar";
    SLIDER = "style_silder_main";
    /// While a value is being changed.
    SLIDER_ACTIVE = "style_silder_select";
    SLIDER_FILLING = "style_silder_indicator";
    SLIDER_KNOB = "style_silder_knob";
    SLIDER_PRESSED = "style_silder_pressed_color";
    SCAN = "style_scan";
    /// The row that the dial is on.
    SELECTED = "style_select";
    OSD = "style_osd";
    DROPDOWN = "style_dropdown";
    /// The clip that is selected, and the others.
    FRAME = "style_pb";
    NO_FRAME = "style_pb_dark";
}

/// Of the whole keyboard, a key, the text above it, and the cursor in it.
#[export_name = "style_keyboard"]
pub static KEYBOARD: [Style; ffi::KB_STYLE_COUNT as usize] = [const { Style::new() }; ffi::KB_STYLE_COUNT as usize];

/// Call it before the first object is made.
#[no_mangle]
extern "C" fn style_init() -> i32 {
    const OPAQUE: u32 = 255;

    let start = Style::start;
    start(&PAGE_LIST).background(look::DARK_PANEL).text(look::TEXT).padding_x(0).padding_y(0).radius(0);
    PAGE_LIST.border(0).border_color(look::ACCENT);
    // SAFETY: only looks up a color.
    let (green, dark_cyan) =
        unsafe { (ffi::lv_palette_main(ffi::LV_PALETTE_GREEN), ffi::lv_palette_darken(ffi::LV_PALETTE_CYAN, 2)) };
    start(&PAGE).border_color(green).padding_x(0).padding_y(0).radius(0);
    let (left, top) = look::PAGE_PADDING;
    start(&SECTION).background(look::PANEL).border(0).text(look::TEXT).padding_y(0).padding_x(0).radius(0);
    SECTION.padding_top(top).padding_left(left).align(ffi::LV_ALIGN_TOP_LEFT as _);
    start(&CONTENT).border(0).background(look::PANEL).text(rgb(0xff, 0xff, 0xff)).padding_y(0).padding_x(0).radius(0);
    start(&STATUS_BAR).background(look::DARK_PANEL);

    for (style, color) in [
        (&SLIDER, look::TEXT),
        (&SLIDER_ACTIVE, rgb(0, 0xff, 0)),
        (&SLIDER_FILLING, look::TEXT),
        (&SLIDER_KNOB, look::TEXT),
    ] {
        start(style).opacity(OPAQUE).background(color).radius(0);
    }
    // The line is thin, and the knob is this much larger.
    SLIDER_KNOB.padding_y(20).padding_x(2);
    start(&SLIDER_PRESSED).background(dark_cyan);

    start(&SCAN).background(rgb(0xff, 0, 0)).border(0);
    start(&SELECTED).background(look::SELECTED_ROW).opacity(OPAQUE).border(0).radius(0);
    start(&OSD).background(rgb(0x7f, 0x7f, 0x7f)).border(0).radius(0);
    start(&DROPDOWN).background(look::DROPDOWN).text(look::DROPDOWN_TEXT).border(2).border_color(look::ACCENT);
    start(&FRAME).border(3).border_color(look::ACCENT).radius(0);
    start(&NO_FRAME).border(3).border_color(look::PANEL).radius(0);

    let [all, key, text, cursor] = &KEYBOARD;
    start(all).background(look::KEYBOARD).text(look::KEYBOARD_TEXT).border(0).border_color(look::ACCENT);
    start(key).background(look::BUTTON).text(look::TEXT).border(2).border_color(look::ACCENT);
    start(text).background(look::BUTTON).text(look::TEXT).border(0).border_color(look::ACCENT);
    text.align_text(ffi::LV_TEXT_ALIGN_CENTER as _).opacity(OPAQUE).radius(0);
    start(cursor).border_color(look::TEXT);
    0
}
