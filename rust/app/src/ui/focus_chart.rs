//! Shows a picture that helps to focus the lenses.

use super::app::{self, setting};
use super::look;
use super::menu::Page;
use super::widgets::{self, Rows};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::Object;
use crate::osd;
use crate::shared::Shared;

pub static PAGE: Page = Page { enter, leave, click, ..Page::new("Focus Chart", &ROWS, create) };
static ROWS: Rows = Rows::new(0);
static CHART: Shared<Object> = Shared::new(Object::NONE);

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Focus Chart"));
    let enter = tr("Click the Enter Button to display the Back Focusing Chart");
    let leave = tr("Click the Enter Button again to exit");
    widgets::description(section, &format!("{enter}.\n{leave}."));

    let chart = Object::screen().image();
    chart.show(false);
    chart.add_flag(ffi::LV_OBJ_FLAG_FLOATING);
    chart.never_scroll();
    chart.set_position(0, 0);
    chart.set_size(look::SCREEN.0, look::SCREEN.1);
    chart.set_image_file(&osd::picture("focus_chart.png", !look::IS_SMALL));
    CHART.set(chart);
    page
}

fn enter() {
    let chart = CHART.get();
    chart.move_to_index(-1);
    chart.show(true);
    app::orbit(false);
}

fn leave() {
    CHART.get().show(false);
}

fn click(_: usize) {
    leave();
    app::orbit(setting!(osd.orbit) > 0);
    app::leave_page();
}
