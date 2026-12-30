//! The design of the menu: colors, sizes and fonts. Pages take them from here and
//! from `widgets.rs`, and have none of their own.
//!
//! All sizes are for a display of 1920x1080. The BoxPro, which has 1280x720, gets
//! two thirds of each.

use crate::ffi::{lv_color_t, lv_font_t};
use crate::lvgl::rgb;

pub const IS_SMALL: bool = cfg!(feature = "boxpro");

pub const fn px(size: i32) -> i32 {
    if IS_SMALL {
        (size * 2 + 1) / 3
    } else {
        size
    }
}

/// Only for where the dial is. Exactly one thing on the display has it.
pub const DIAL: lv_color_t = rgb(0xff, 0xb0, 0);
pub const BLACK: lv_color_t = rgb(0, 0, 0);
/// What is active: a chosen option, what is being watched, a live signal.
pub const WHITE: lv_color_t = rgb(0xff, 0xff, 0xff);
/// What could be chosen, and the names of things.
pub const LIGHT: lv_color_t = rgb(0xb8, 0xb8, 0xb8);
/// Text that cannot be used now, and what it is on.
pub const OFF: lv_color_t = rgb(0x8c, 0x8c, 0x8c);
pub const OFF_CARD: lv_color_t = rgb(0x0e, 0x0e, 0x0e);
/// Rows and tiles.
pub const CARD: lv_color_t = rgb(0x1c, 0x1c, 0x1c);
/// A button on the black of a question.
pub const BUTTON: lv_color_t = rgb(0x2e, 0x2e, 0x2e);
/// The part of a line that is not filled.
pub const TRACK: lv_color_t = rgb(0x4a, 0x4a, 0x4a);
/// Always with a word that says the same.
pub const GOOD: lv_color_t = rgb(0x5f, 0xe0, 0x8a);
pub const BAD: lv_color_t = rgb(0xff, 0x5c, 0x50);

pub type Font = &'static lv_font_t;

macro_rules! fonts {
    ($($(#[$about:meta])* $name:ident: $large:ident $small:ident;)*) => {
        extern "C" {
            $(#[cfg(not(feature = "boxpro"))] static $large: lv_font_t;
            #[cfg(feature = "boxpro")] static $small: lv_font_t;)*
        }
        $($(#[$about])* pub fn $name() -> Font {
            // SAFETY: a table that nobody writes to.
            #[cfg(not(feature = "boxpro"))]
            return unsafe { &$large };
            #[cfg(feature = "boxpro")]
            return unsafe { &$small };
        })*
    };
}

// `utilities/font/menu_fonts.py` makes them, with the characters that the menu has.
fonts! {
    /// 28: the status bar, hints and notes. Nothing is smaller.
    small: menu_small_28 menu_small_19;
    small_bold: menu_small_bold_28 menu_small_bold_19;
    /// 34: the rows of a page.
    row: menu_row_34 menu_row_23;
    row_bold: menu_row_bold_34 menu_row_bold_23;
    /// 42: the list of pages.
    list: menu_list_42 menu_list_28;
    list_bold: menu_list_bold_42 menu_list_bold_28;
    /// 60: over a summary or a question.
    heading: menu_heading_60 menu_heading_40;
    /// 76: the name of the page, and channels.
    title: menu_title_76 menu_title_51;
}

/// What we draw on, a little larger than the display so that `orbit` can shift it.
pub const SCREEN: (i32, i32) = if IS_SMALL { (1288, 728) } else { (1928, 1088) };
/// Empty at both sides.
pub const MARGIN: i32 = px(72);
pub const WIDTH: i32 = px(1920) - 2 * MARGIN;
/// The status bar, the title of a page, and what is on it.
pub const STATUS_Y: i32 = px(44);
pub const TITLE_Y: i32 = px(112);
pub const HINT_Y: i32 = px(158);
pub const FACT_Y: i32 = px(146);
pub const CONTENT_Y: i32 = px(236);
pub const CONTENT_HEIGHT: i32 = px(796);
/// Between tiles.
pub const GAP: i32 = px(16);
