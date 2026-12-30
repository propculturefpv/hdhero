//! Lets a page draw something that LVGL has no object for.

use super::Object;
#[cfg(not(feature = "goggle"))]
use super::Text;
use crate::ffi::{self, lv_area_t, lv_color_t, lv_point_t};

/// Draws on an object, while LVGL draws that. All positions are from its top left
/// corner.
pub struct Painter {
    context: *mut ffi::lv_draw_ctx_t,
    origin: (i32, i32),
}

pub type Paint = fn(Object, &Painter);

impl Object {
    /// Over its background, and behind what is in it.
    pub fn on_paint(self, paint: Paint) {
        unsafe extern "C" fn draw(event: *mut ffi::lv_event_t) {
            // SAFETY: LVGL calls it with an event for drawing, whose data is the
            // function from below.
            unsafe {
                let paint = std::mem::transmute::<*mut std::ffi::c_void, Paint>(ffi::lv_event_get_user_data(event));
                let object = ffi::lv_event_get_target(event);
                let area = (*object).coords;
                let context = ffi::lv_event_get_draw_ctx(event);
                paint(Object(object), &Painter { context, origin: (area.x1.into(), area.y1.into()) });
            }
        }
        if self.exists() {
            // SAFETY: a function lives as long as the app.
            unsafe { ffi::lv_obj_add_event_cb(self.0, Some(draw), ffi::LV_EVENT_DRAW_MAIN, paint as *mut _) };
        }
    }

    /// Draw it again.
    pub fn repaint(self) {
        if self.exists() {
            // SAFETY: it exists.
            unsafe { ffi::lv_obj_invalidate(self.0) };
        }
    }
}

// SAFETY, for all of these: LVGL gave us the context for as long as it draws.
impl Painter {
    fn point(&self, (x, y): (i32, i32)) -> lv_point_t {
        lv_point_t { x: (self.origin.0 + x) as _, y: (self.origin.1 + y) as _ }
    }

    fn area(&self, (x, y): (i32, i32), (width, height): (i32, i32)) -> lv_area_t {
        let (from, to) = (self.point((x, y)), self.point((x + width - 1, y + height - 1)));
        lv_area_t { x1: from.x, y1: from.y, x2: to.x, y2: to.y }
    }

    pub fn fill(&self, at: (i32, i32), size: (i32, i32), color: lv_color_t, opacity: u8) {
        if size.0 <= 0 || size.1 <= 0 {
            return;
        }
        let mut look = ffi::lv_draw_rect_dsc_t::default();
        let area = self.area(at, size);
        unsafe {
            ffi::lv_draw_rect_dsc_init(&mut look);
            look.bg_color = color;
            look.bg_opa = opacity;
            ffi::lv_draw_rect(self.context, &look, &area);
        }
    }

    #[cfg(not(feature = "goggle"))]
    /// With round ends, so that several of them have no gaps.
    pub fn line(&self, from: (i32, i32), to: (i32, i32), width: i32, color: lv_color_t) {
        let mut look = ffi::lv_draw_line_dsc_t::default();
        let (from, to) = (self.point(from), self.point(to));
        unsafe {
            ffi::lv_draw_line_dsc_init(&mut look);
            look.color = color;
            look.width = width as _;
            look.set_round_start(1);
            look.set_round_end(1);
            ffi::lv_draw_line(self.context, &look, &from, &to);
        }
    }

    #[cfg(not(feature = "goggle"))]
    /// Up and down or from left to right, with pieces of `on` pixels and gaps of
    /// `off`.
    pub fn dashes(
        &self,
        at: (i32, i32),
        length: i32,
        is_down: bool,
        (width, on, off): (i32, i32, i32),
        color: lv_color_t,
    ) {
        for start in (0..length).step_by((on + off) as usize) {
            let piece = on.min(length - start);
            if is_down {
                self.fill((at.0, at.1 + start), (width, piece), color, 255);
            } else {
                self.fill((at.0 + start, at.1), (piece, width), color, 255);
            }
        }
    }

    /// Without a corner that points inwards.
    pub fn shape(&self, corners: &[(i32, i32)], color: lv_color_t) {
        let mut look = ffi::lv_draw_rect_dsc_t::default();
        let corners: Vec<_> = corners.iter().map(|&corner| self.point(corner)).collect();
        unsafe {
            ffi::lv_draw_rect_dsc_init(&mut look);
            look.bg_color = color;
            ffi::lv_draw_polygon(self.context, &look, corners.as_ptr(), corners.len() as _);
        }
    }

    #[cfg(not(feature = "goggle"))]
    pub fn text(&self, at: (i32, i32), text: &str, font: &'static ffi::lv_font_t, color: lv_color_t) {
        let mut look = ffi::lv_draw_label_dsc_t::default();
        let area = self.area(at, (super::text_width(text, font) + 2, i32::from(font.line_height)));
        text.with(|text| unsafe {
            ffi::lv_draw_label_dsc_init(&mut look);
            look.font = font;
            look.color = color;
            ffi::lv_draw_label(self.context, &look, &area, text, std::ptr::null_mut());
        });
    }
}
