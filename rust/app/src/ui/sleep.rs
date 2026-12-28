//! Turns the goggles off for a while.

use super::app;
use super::menu::Page;
use super::widgets::{self, Rows};
use crate::language::tr;
use crate::lvgl::Object;

pub static PAGE: Page = Page { enter: app::sleep, ..Page::new("Go Sleep!", &ROWS, create) };
static ROWS: Rows = Rows::new(0);

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Go Sleep"));
    let text = [tr("Click the Enter Button to go sleep"), tr("Click any button to exit sleep mode")];
    widgets::description(section, &format!("{}.\n{}.", text[0], text[1]));
    page
}
