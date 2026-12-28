//! What the pilot sees over the video, and where.

use super::app::{self, save_setting, setting};
use super::look;
use super::menu::Page;
use super::widgets::{self, Choice, Rows};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Grid, Object, LAST};

const ORBIT_ROW: usize = 0;
const MODE_ROW: usize = 1;
const STARTUP_ROW: usize = 2;
const ELEMENTS_ROW: usize = 3;
const BACK_ROW: usize = 4;

pub static PAGE: Page = Page { click, ..Page::new("OSD", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 120, 106, 106, 80, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 40, 40, 40, LAST] }
} else {
    Grid { columns: &[160, 180, 160, 160, 120, 160, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST] }
};

static ORBIT: Choice = Choice::new();
/// 4x3 or 16x9.
static MODE: Choice = Choice::new();
static AT_STARTUP: Choice = Choice::new();

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, "OSD");
    let content = widgets::content(section, &GRID, &ROWS);

    widgets::label(content, tr("Adjust OSD Elements"), 1, ELEMENTS_ROW as _, 1);
    ORBIT.create(content, &format!("OSD {}", tr("Orbit")), &[tr("Off"), tr("Min"), tr("Max")], ORBIT_ROW as _);
    MODE.create(content, &format!("OSD {}", tr("Mode")), &["4x3", "16x9"], MODE_ROW as _);
    let options = [tr("Show"), tr("Hide"), tr("Last")];
    AT_STARTUP.create(content, tr("At Startup"), &options, STARTUP_ROW as _);
    widgets::back(content, BACK_ROW);
    let note = [
        tr("Note: The positioning preview will display all OSD elements. Some elements might"),
        tr("not show during normal operation, depending on input source and conditions"),
        tr("OSD Element positioning is based on a 1280x720 canvas"),
        tr("Positions can be set for 4x3 and 16x9 modes separately"),
        tr("the Show Element toggle is shared between both modes"),
    ];
    let note = format!("{}\n{}.\n{},\n{}.\n{}.", note[0], note[1], note[2], note[3], note[4]);
    widgets::note(content, &note, BACK_ROW + 1);

    ORBIT.select(setting!(osd.orbit));
    update_mode();
    AT_STARTUP.select(setting!(osd.startup_visibility) as _);
    app::orbit(setting!(osd.orbit) > 0);
    page
}

/// The preview of the elements can change it too.
#[export_name = "page_osd_update_ui_elements"]
pub extern "C" fn update_mode() {
    MODE.select(setting!(osd.embedded_mode) as _);
}

fn click(row: usize) {
    match row {
        ELEMENTS_ROW => {
            app::show_source();
            // SAFETY: LVGL's mutex is held.
            unsafe { ffi::ui_osd_element_pos_on_enter() };
            app::go_to(ffi::APP_STATE_OSD_ELEMENT_PREV);
        }
        STARTUP_ROW => save_setting!(osd.startup_visibility = AT_STARTUP.select_next() as _),
        MODE_ROW => {
            save_setting!(osd.embedded_mode = MODE.select_next() as _);
            // SAFETY: LVGL's mutex is held.
            unsafe { ffi::osd_update_element_positions() };
        }
        ORBIT_ROW => {
            save_setting!(osd.orbit = ORBIT.select_next());
            app::orbit(setting!(osd.orbit) > 0);
        }
        _ => {}
    }
}
