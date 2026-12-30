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
        border(i32) => lv_style_set_border_width;
        radius(i32) => lv_style_set_radius;
        sides(u32) => lv_style_set_border_side;
        padding_y(i32) => lv_style_set_pad_top lv_style_set_pad_bottom;
        padding_x(i32) => lv_style_set_pad_left lv_style_set_pad_right;
        padding_bottom(i32) => lv_style_set_pad_bottom;
        align_text(u32) => lv_style_set_text_align;
    }

    color_setters! {
        background => lv_style_set_bg_color;
        text => lv_style_set_text_color;
        border_color => lv_style_set_border_color;
    }

    /// Also when only the state of a label changes: LVGL measures the text again if a
    /// style has a padding, but not if it only has another font. The text would keep
    /// its old width, and lose its last word.
    fn font(&self, font: look::Font) -> &Self {
        // SAFETY: as above.
        unsafe { ffi::lv_style_set_text_font(self.as_ptr(), font) };
        self.padding_x(0)
    }
}

macro_rules! styles {
    ($($(#[$about:meta])* $name:ident;)*) => {$(
        $(#[$about])*
        pub static $name: Style = Style::new();
    )*};
}

/// Of the OSD over the video, which is not a part of the menu.
#[export_name = "style_osd"]
pub static OSD: Style = Style::new();

styles! {
    /// A row, a tile or a button: usually, with the dial on it, and switched off.
    CARD;
    CARD_DIAL;
    CARD_OFF;
    /// A text on it. It has its own color, except in these cases.
    TEXT_DIAL;
    TEXT_OFF;
    /// The selected page in the list.
    NAME_DIAL;
    /// The chosen one of several options, in the three fonts that they can have.
    CHOSEN;
    CHOSEN_SMALL;
    CHOSEN_LIST;
    CHOSEN_DIAL;
    CHOSEN_OFF;
    /// A line that is filled from the left.
    LINE;
    LINE_DIAL;
    LINE_OFF;
    FILLING;
    FILLING_DIAL;
    FILLING_OFF;
    KNOB;
    KNOB_DIAL;
    KNOB_OFF;
}

/// Of the whole keyboard, a key, the key that the dial is on, the text above it,
/// and the cursor in that.
pub static KEYBOARD: [Style; 5] = [const { Style::new() }; 5];

/// Call it before the first object is made.
#[no_mangle]
extern "C" fn style_init() -> i32 {
    const OPAQUE: u32 = 255;
    let start = Style::start;
    let fill = |style: &'static Style, color| start(style).opacity(OPAQUE).background(color);

    start(&OSD).background(rgb(0x7f, 0x7f, 0x7f)).border(0).radius(0);

    fill(&CARD, look::CARD);
    fill(&CARD_DIAL, look::DIAL);
    fill(&CARD_OFF, look::OFF_CARD);
    start(&TEXT_DIAL).text(look::BLACK);
    start(&TEXT_OFF).text(look::OFF);
    start(&NAME_DIAL).text(look::BLACK).font(look::list_bold());

    for (style, font) in
        [(&CHOSEN, look::row_bold()), (&CHOSEN_SMALL, look::small_bold()), (&CHOSEN_LIST, look::list_bold())]
    {
        start(style).font(font).text(look::WHITE).border(look::px(5)).border_color(look::WHITE);
        // LVGL keeps room for the line on all four sides.
        style
            .sides(ffi::LV_BORDER_SIDE_BOTTOM)
            .padding_x(-look::px(5))
            .padding_y(-look::px(5))
            .padding_bottom(look::px(3));
    }
    start(&CHOSEN_DIAL).text(look::BLACK).border_color(look::BLACK);
    start(&CHOSEN_OFF).text(look::OFF).border_color(look::OFF);

    fill(&LINE, look::TRACK);
    // Black that lets some of the amber through.
    start(&LINE_DIAL).opacity(ffi::LV_OPA_30).background(look::BLACK);
    fill(&LINE_OFF, look::CARD);
    fill(&FILLING, look::WHITE);
    fill(&FILLING_DIAL, look::BLACK);
    fill(&FILLING_OFF, look::TRACK);
    // The line is thin, and the knob is this much larger.
    let knob = |style, color| {
        fill(style, color).padding_y(look::px(14)).padding_x(look::px(2));
    };
    knob(&KNOB, look::WHITE);
    knob(&KNOB_DIAL, look::BLACK);
    knob(&KNOB_OFF, look::OFF);

    let [all, key, dial, text, cursor] = &KEYBOARD;
    start(all).padding_x(0).padding_y(0);
    fill(key, look::CARD).text(look::LIGHT).font(look::row());
    fill(dial, look::DIAL).text(look::BLACK).font(look::row_bold());
    fill(text, look::CARD).text(look::WHITE).font(look::list()).padding_x(look::px(28)).padding_y(look::px(14));
    text.align_text(ffi::LV_TEXT_ALIGN_LEFT as _);
    start(cursor).border(look::px(3)).border_color(look::WHITE).sides(ffi::LV_BORDER_SIDE_LEFT);
    0
}
