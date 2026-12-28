//! Sizes, fonts and colors. The BoxPro has a display of 1280x720, the others of
//! 1920x1080.

use crate::ffi::{self, lv_color_t, lv_font_t};
use crate::lvgl::rgb;

pub const IS_SMALL: bool = cfg!(feature = "boxpro");

const fn number(large: i32, small: i32) -> i32 {
    if IS_SMALL {
        small
    } else {
        large
    }
}

const fn size(large: (i32, i32), small: (i32, i32)) -> (i32, i32) {
    if IS_SMALL {
        small
    } else {
        large
    }
}

/// `0xRRGGBB`
const fn color(large: u32, small: u32) -> lv_color_t {
    let [_, red, green, blue] = if IS_SMALL { small } else { large }.to_be_bytes();
    rgb(red, green, blue)
}

/// The one color besides grey. Amber stays clear of the red used for faults and
/// the green used for good signals, and is easy to see on the OLEDs.
pub const ACCENT: lv_color_t = rgb(0xff, 0xb0, 0);
pub const PANEL: lv_color_t = rgb(32, 32, 32);
/// Behind the list of pages, the status bar and message boxes.
pub const DARK_PANEL: lv_color_t = rgb(19, 19, 19);
pub const BUTTON: lv_color_t = rgb(0x40, 0x40, 0x40);
pub const TEXT: lv_color_t = color(0xffffff, 0x808080);
/// Of what cannot be used right now.
pub const TEXT_DISABLED: lv_color_t = color(0x808080, 0x303030);
pub const SELECTED_ROW: lv_color_t = color(0x646464, 0x404040);
pub const DROPDOWN: lv_color_t = color(0x646464, 0x606060);
pub const DROPDOWN_TEXT: lv_color_t = color(0xffffff, 0x202020);
pub const KEYBOARD: lv_color_t = color(0x646464, 0x606060);
pub const KEYBOARD_TEXT: lv_color_t = color(0x000000, 0x202020);

pub type Font = &'static lv_font_t;

/// Of the list of pages.
pub fn menu_font() -> Font {
    text_font()
}

/// Of the text on a page.
pub fn text_font() -> Font {
    // SAFETY, here and below: never written to.
    unsafe {
        if IS_SMALL {
            &ffi::lv_font_montserrat_18
        } else {
            &ffi::lv_font_montserrat_24
        }
    }
}

/// Of what a page has to say in more words.
pub fn info_font() -> Font {
    unsafe { &ffi::lv_font_montserrat_18 }
}

/// Of the notes at the end of a page.
pub fn note_font() -> Font {
    unsafe {
        if IS_SMALL {
            &ffi::lv_font_montserrat_14
        } else {
            &ffi::lv_font_montserrat_16
        }
    }
}

/// Of what is over the video.
pub fn overlay_font() -> Font {
    unsafe {
        if IS_SMALL {
            &ffi::lv_font_montserrat_14
        } else {
            &ffi::lv_font_montserrat_20
        }
    }
}

/// What we draw on, a little larger than the display so that `orbit` can shift it.
pub const SCREEN: (i32, i32) = size((1928, 1088), (1288, 728));
/// The menu ends as far from the right edge as it starts from the left one.
pub const STATUS_BAR_HEIGHT: i32 = number(96, 48);
pub const MENU_POSITION: (i32, i32) = size((250, 96), (150, 48));
pub const MENU_LIST: (i32, i32) = size((250, 975), (240, 672));
pub const MENU_PROGRESS_BAR: (i32, i32) = size((320, 20), (210, 12));
pub const PAGE: (i32, i32) = size((1053, 900), (780, 600));
pub const PAGE_PADDING: (i32, i32) = size((48, 96), (32, 110));
pub const TEXT_PADDING: i32 = number(12, 8);
/// Of a text as wide as this many columns.
pub const fn label(columns: i32) -> (i32, i32) {
    size((320 * columns, 60), (210 * columns, 40))
}
pub const fn compact_label_width(columns: i32) -> i32 {
    columns * number(120, 80)
}
pub const fn info(columns: i32) -> (i32, i32) {
    size((320 * columns, 40), (210 * columns, 26))
}
pub const MESSAGE_BOX_WIDTH: i32 = number(600, 400);
pub const BUTTON_SIZE: (i32, i32) = size((160, 60), (100, 40));
pub const COMPACT_BUTTON_WIDTH: i32 = number(120, 80);

pub const SLIDER_LINE: (i32, i32) = size((320, 3), (210, 2));
pub const SLIDER_VALUE: (i32, i32) = size((160, 60), (106, 40));
pub const COMPACT_SLIDER_NAME: (i32, i32) = size((200, 40), (130, 26));
pub const COMPACT_SLIDER_VALUE: (i32, i32) = size((160, 40), (100, 26));

/// One of several options, with and without the arrow in front of it.
pub const OPTION: (i32, i32) = size((200, 60), (160, 40));
pub const OPTION_TEXT: (i32, i32) = size((160, 60), (104, 40));
pub const COMPACT_OPTION_WIDTH: i32 = number(200, 160);
pub const COMPACT_OPTION_TEXT_WIDTH: i32 = number(160, 106);
