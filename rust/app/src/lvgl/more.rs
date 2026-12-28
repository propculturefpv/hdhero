//! What the menu needs of LVGL besides the basics in `lvgl.rs`.

use std::ffi::CStr;

use super::{Object, Text, MAIN};
use crate::ffi;
use crate::shared::Shared;

/// The part of an object, or the state it is in, that a style is for.
pub type Part = u32;
pub const KNOB: Part = ffi::LV_PART_KNOB;
pub const PRESSED: Part = ffi::LV_STATE_PRESSED;
/// A state of our own: LVGL's would also change the background.
pub const DISABLED: Part = ffi::LV_STATE_USER_1;
/// The dial stops at the row.
pub const SELECTABLE: u32 = ffi::LV_OBJ_FLAG_USER_1;

/// For the end of the columns and rows of a grid.
pub const LAST: i16 = ffi::LV_GRID_TEMPLATE_LAST as i16;

/// The columns and rows of a grid, each ending with `LAST`.
pub struct Grid {
    pub columns: &'static [i16],
    pub rows: &'static [i16],
}

/// Where a part of a grid goes: the first column or row, and how many of them.
#[derive(Clone, Copy)]
pub struct Cells(pub u32, pub u32);

pub use ffi::{
    LV_GRID_ALIGN_CENTER as CENTER, LV_GRID_ALIGN_END as END, LV_GRID_ALIGN_START as START,
    LV_GRID_ALIGN_STRETCH as STRETCH,
};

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
    /// Lets a text change its color with `#ff0000 text#`.
    allow_colors(allowed: bool) => lv_label_set_recolor(allowed);
    /// `LV_TEXT_ALIGN_*`
    align_text(align: u32) => lv_obj_set_style_text_align(align as _, MAIN);
    set_letter_space(space: i32) => lv_obj_set_style_text_letter_space(space as _, MAIN);

    set_width(width: i32) => lv_obj_set_width(width as _);
    /// `LV_ALIGN_*`, and this far from there.
    align(align: u32, x: i32, y: i32) => lv_obj_align(align as _, x as _, y as _);
    /// Draws it this far from its place.
    move_x(x: i32) => lv_obj_set_style_translate_x(x as _, MAIN);
    move_y(y: i32) => lv_obj_set_style_translate_y(y as _, MAIN);
    /// 0 is behind all others, -1 in front of them.
    move_to_index(index: i32) => lv_obj_move_to_index(index);
    scroll_to_view(animate: bool) => lv_obj_scroll_to_view(animate as _);
    /// Also the parents of its parent.
    scroll_all_to_view() => lv_obj_scroll_to_view_recursive(ffi::LV_ANIM_OFF);
    delete_children() => lv_obj_clean();

    add_flag(flag: u32) => lv_obj_add_flag(flag as _);
    clear_flag(flag: u32) => lv_obj_clear_flag(flag as _);
    add_state(state: u32) => lv_obj_add_state(state as _);
    clear_state(state: u32) => lv_obj_clear_state(state as _);

    set_text_color_of(color: ffi::lv_color_t, part: Part) => lv_obj_set_style_text_color(color, part);
    set_background_of(color: ffi::lv_color_t, part: Part) => lv_obj_set_style_bg_color(color, part);
    set_background_opacity_of(opacity: u32, part: Part) => lv_obj_set_style_bg_opa(opacity as _, part);
    /// Of the whole object, 255 is solid.
    set_opacity(opacity: u32) => lv_obj_set_style_opa(opacity as _, MAIN);
    set_border_width(width: i32) => lv_obj_set_style_border_width(width as _, MAIN);
    set_border_color(color: ffi::lv_color_t) => lv_obj_set_style_border_color(color, MAIN);
    /// `LV_BORDER_SIDE_*`
    set_border_sides(sides: u32) => lv_obj_set_style_border_side(sides as _, MAIN);
    set_shadow_width(width: i32) => lv_obj_set_style_shadow_width(width as _, MAIN);

    /// Also of what is in it.
    clip_corners(clip: bool) => lv_obj_set_style_clip_corner(clip, MAIN);

    set_padding_top(padding: i32) => lv_obj_set_style_pad_top(padding as _, MAIN);
    set_padding_bottom(padding: i32) => lv_obj_set_style_pad_bottom(padding as _, MAIN);
    set_padding_left(padding: i32) => lv_obj_set_style_pad_left(padding as _, MAIN);
    set_padding_right(padding: i32) => lv_obj_set_style_pad_right(padding as _, MAIN);
    /// Between the columns, or between the rows, of what is in it.
    set_column_gap(gap: i32) => lv_obj_set_style_pad_column(gap as _, MAIN);
    set_row_gap(gap: i32) => lv_obj_set_style_pad_row(gap as _, MAIN);

    /// `LV_FLEX_FLOW_*`
    set_flex_flow(flow: u32) => lv_obj_set_flex_flow(flow as _);
    /// `LV_FLEX_ALIGN_*`, along the flow, across it, and of several rows.
    set_flex_align(along: u32, across: u32, rows: u32) => lv_obj_set_flex_align(along as _, across as _, rows as _);

    /// Of a text field.
    set_one_line(on: bool) => lv_textarea_set_one_line(on);

    set_image_zoom(zoom: u32) => lv_img_set_zoom(zoom as _);
    /// Gives a picture another color, as far as it is not transparent.
    set_image_color(color: ffi::lv_color_t) => lv_obj_set_style_img_recolor(color, MAIN);
    set_image_color_opacity(opacity: u32) => lv_obj_set_style_img_recolor_opa(opacity as _, MAIN);

    set_bar_range(from: i32, to: i32) => lv_bar_set_range(from, to);
    set_slider_range(from: i32, to: i32) => lv_bar_set_range(from, to);

    set_line_color(color: ffi::lv_color_t) => lv_obj_set_style_line_color(color, MAIN);
    set_point_count(count: u16) => lv_chart_set_point_count(count);
    /// After a change of its points.
    redraw_chart() => lv_chart_refresh();
}

#[allow(clippy::undocumented_unsafe_blocks)] // See `Object`.
impl Object {
    /// The parent of all pages of the menu.
    pub fn menu(self) -> Self {
        unsafe { Self(ffi::lv_menu_create(self.0)) }
    }

    pub fn menu_page(self, title: Option<&'static CStr>) -> Self {
        let title = title.map_or(std::ptr::null_mut(), |title| title.as_ptr().cast_mut());
        unsafe { Self(ffi::lv_menu_page_create(self.0, title)) }
    }

    pub fn menu_section(self) -> Self {
        unsafe { Self(ffi::lv_menu_section_create(self.0)) }
    }

    /// One entry of a section.
    pub fn menu_entry(self) -> Self {
        unsafe { Self(ffi::lv_menu_cont_create(self.0)) }
    }

    pub fn button(self) -> Self {
        unsafe { Self(ffi::lv_btn_create(self.0)) }
    }

    /// Rows with one text each, see `list_entry`.
    pub fn list(self) -> Self {
        unsafe { Self(ffi::lv_list_create(self.0)) }
    }

    pub fn list_entry(self, text: impl Text) -> Self {
        text.with(|text| unsafe { Self(ffi::lv_list_add_btn(self.0, std::ptr::null(), text)) })
    }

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

    pub fn dropdown(self) -> Self {
        unsafe { Self(ffi::lv_dropdown_create(self.0)) }
    }

    /// A box with a title and a text, over everything else.
    pub fn message_box(self, title: impl Text, text: impl Text) -> Self {
        let none = std::ptr::null_mut();
        title.with(|title| text.with(|text| unsafe { Self(ffi::lv_msgbox_create(self.0, title, text, none, false)) }))
    }

    pub fn message_title(self) -> Self {
        unsafe { Self(ffi::lv_msgbox_get_title(self.0)) }
    }

    pub fn message_text(self) -> Self {
        unsafe { Self(ffi::lv_msgbox_get_text(self.0)) }
    }

    pub fn set_grid(self, grid: &'static Grid) {
        // LVGL keeps the pointers, and does not write to them.
        unsafe {
            ffi::lv_obj_set_layout(self.0, ffi::LV_LAYOUT_GRID.into());
            ffi::lv_obj_set_style_grid_column_dsc_array(self.0, grid.columns.as_ptr(), MAIN);
            ffi::lv_obj_set_style_grid_row_dsc_array(self.0, grid.rows.as_ptr(), MAIN);
        }
    }

    /// Put it into the grid of its parent, with `START`, `CENTER`, `END` or
    /// `STRETCH` for each direction.
    pub fn place(self, align: (u32, u32), columns: Cells, rows: Cells) {
        if self.exists() {
            let count = |cells: Cells| (cells.0 as u8, cells.1 as u8);
            let ((column, width), (row, height)) = (count(columns), count(rows));
            unsafe { ffi::lv_obj_set_grid_cell(self.0, align.0 as _, column, width, align.1 as _, row, height) };
        }
    }

    /// Whether it can be used. It turns grey if not.
    pub fn enable(self, enabled: bool) {
        if enabled {
            self.clear_state(DISABLED);
        } else {
            self.add_state(DISABLED);
        }
    }

    pub fn has_flag(self, flag: u32) -> bool {
        self.exists() && unsafe { ffi::lv_obj_has_flag(self.0, flag as _) }
    }

    /// It scrolls, but does not say so.
    pub fn hide_scrollbar(self) {
        if self.exists() {
            unsafe { ffi::lv_obj_set_scrollbar_mode(self.0, ffi::LV_SCROLLBAR_MODE_OFF as _) };
        }
    }

    pub fn width(self) -> i32 {
        unsafe { ffi::lv_obj_get_width(self.0) }.into()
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

    /// Above and below, and at the sides.
    pub fn set_padding_of(self, y: i32, x: i32, part: Part) {
        if self.exists() {
            unsafe {
                ffi::lv_obj_set_style_pad_top(self.0, y as _, part);
                ffi::lv_obj_set_style_pad_bottom(self.0, y as _, part);
                ffi::lv_obj_set_style_pad_left(self.0, x as _, part);
                ffi::lv_obj_set_style_pad_right(self.0, x as _, part);
            }
        }
    }

    pub fn child(self, index: i32) -> Self {
        unsafe { Self(ffi::lv_obj_get_child(self.0, index)) }
    }

    /// `LV_EVENT_*`
    pub fn send(self, event: ffi::lv_event_code_t) {
        if self.exists() {
            unsafe { ffi::lv_event_send(self.0, event, std::ptr::null_mut()) };
        }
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

    /// Something to draw on, that shows what is in `pixels`.
    pub fn canvas<const COUNT: usize>(
        self,
        pixels: &'static Shared<[ffi::lv_color_t; COUNT]>,
        width: usize,
        height: usize,
    ) -> Self {
        assert!(width * height <= COUNT);
        unsafe {
            let canvas = Self(ffi::lv_canvas_create(self.0));
            let (kind, pixels) = (ffi::LV_IMG_CF_TRUE_COLOR as _, pixels.as_ptr().cast());
            ffi::lv_canvas_set_buffer(canvas.0, pixels, width as _, height as _, kind);
            canvas
        }
    }

    /// Everything on a canvas.
    pub fn fill_canvas(self, color: ffi::lv_color_t) {
        if self.exists() {
            unsafe { ffi::lv_canvas_fill_bg(self.0, color, ffi::LV_OPA_COVER as _) };
        }
    }

    /// Up to 200 pixels wide, on a canvas.
    pub fn draw_text(self, (x, y): (i16, i16), text: &str, font: &'static ffi::lv_font_t, color: ffi::lv_color_t) {
        if self.exists() {
            let mut look = ffi::lv_draw_label_dsc_t::default();
            text.with(|text| unsafe {
                ffi::lv_draw_label_dsc_init(&mut look);
                look.font = font;
                look.color = color;
                ffi::lv_canvas_draw_text(self.0, x, y, 200, &mut look, text);
            });
        }
    }

    /// From left to right, on a canvas.
    pub fn draw_line(self, (from, to): (i16, i16), y: i16, width: i16, color: ffi::lv_color_t) {
        if self.exists() {
            let points = [ffi::lv_point_t { x: from, y }, ffi::lv_point_t { x: to, y }];
            let mut look = ffi::lv_draw_line_dsc_t::default();
            unsafe {
                ffi::lv_draw_line_dsc_init(&mut look);
                look.color = color;
                look.width = width;
                ffi::lv_canvas_draw_line(self.0, points.as_ptr(), 2, &look);
            }
        }
    }

    pub fn chart(self) -> Self {
        unsafe { Self(ffi::lv_chart_create(self.0)) }
    }

    /// Values from 0 to `most`, over a grid.
    pub fn set_chart(self, most: i16, rows: u8, columns: u8) {
        unsafe {
            ffi::lv_chart_set_type(self.0, ffi::LV_CHART_TYPE_LINE as _);
            ffi::lv_chart_set_range(self.0, ffi::LV_CHART_AXIS_PRIMARY_Y as _, 0, most);
            ffi::lv_chart_set_div_line_count(self.0, rows, columns);
        }
    }

    /// Of the dots of a chart.
    pub fn set_point_size(self, size: i32, part: Part) {
        unsafe {
            ffi::lv_obj_set_style_width(self.0, size as _, part);
            ffi::lv_obj_set_style_height(self.0, size as _, part);
        }
    }

    /// The chart always shows what is in `points` when it is drawn.
    pub fn add_line<const COUNT: usize>(self, color: ffi::lv_color_t, points: &'static Shared<[i16; COUNT]>) {
        unsafe {
            let line = ffi::lv_chart_add_series(self.0, color, ffi::LV_CHART_AXIS_PRIMARY_Y as _);
            ffi::lv_chart_set_ext_y_array(self.0, line, points.as_ptr().cast());
        }
    }

    /// Open the list of a dropdown.
    pub fn open(self) {
        unsafe { ffi::lv_dropdown_open(self.0) };
    }

    pub fn close(self) {
        unsafe { ffi::lv_dropdown_close(self.0) };
    }

    /// Of a dropdown that is open.
    pub fn option_list(self) -> Self {
        unsafe { Self(ffi::lv_dropdown_get_list(self.0)) }
    }

    /// `LV_KEY_*`
    pub fn send_key(self, key: u32) {
        let mut key = key;
        if self.exists() {
            unsafe { ffi::lv_event_send(self.0, ffi::LV_EVENT_KEY, (&raw mut key).cast()) };
        }
    }

    /// One option on each line.
    pub fn set_options(self, options: impl Text) {
        options.with(|options| unsafe { ffi::lv_dropdown_set_options(self.0, options) });
    }

    /// What a dropdown shows while its list is closed, up to a zero byte. LVGL keeps
    /// the pointer.
    pub fn set_dropdown_text(self, text: &'static Shared<[u8; 256]>) {
        unsafe { ffi::lv_dropdown_set_text(self.0, text.as_ptr().cast()) };
    }

    pub fn select_option(self, option: u32) {
        if self.exists() {
            unsafe { ffi::lv_dropdown_set_selected(self.0, option as _) };
        }
    }

    pub fn selected_option(self) -> u32 {
        unsafe { ffi::lv_dropdown_get_selected(self.0) }.into()
    }

    /// For what is not here. It may be null.
    pub fn as_ptr(self) -> *mut ffi::lv_obj_t {
        self.0
    }

    /// # Safety
    /// Null, or an object that exists.
    pub unsafe fn from_ptr(object: *mut ffi::lv_obj_t) -> Self {
        Self(object)
    }
}
