//! What the pilot sees over the video, and where.

use super::app::{self, save_setting, setting};
use super::menu::Page;
use super::osd_positions;
use super::widgets::{self, Choice, Rows};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::Object;

const ORBIT_ROW: usize = 0;
const MODE_ROW: usize = 1;
const STARTUP_ROW: usize = 2;
const ELEMENTS_ROW: usize = 3;
const BACK_ROW: usize = 4;

pub static PAGE: Page = Page { click, ..Page::new("OSD", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static ORBIT: Choice = Choice::new();
/// 4x3 or 16x9.
static MODE: Choice = Choice::new();
static AT_STARTUP: Choice = Choice::new();

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, "OSD");
    let note = [
        tr("Note: The positioning preview will display all OSD elements. Some elements might"),
        tr("not show during normal operation, depending on input source and conditions"),
        tr("OSD Element positioning is based on a 1280x720 canvas"),
        tr("Positions can be set for 4x3 and 16x9 modes separately"),
        tr("the Show Element toggle is shared between both modes"),
    ];
    let note = format!("{} {}.\n{}, {}.\n{}.", note[0], note[1], note[2], note[3], note[4]);
    let rest = widgets::space(widgets::note(content, &note));
    ROWS.create(content, BACK_ROW + 1, rest);

    ORBIT.create(&ROWS, &format!("OSD {}", tr("Orbit")), &[tr("Off"), tr("Min"), tr("Max")], ORBIT_ROW);
    MODE.create(&ROWS, &format!("OSD {}", tr("Mode")), &["4x3", "16x9"], MODE_ROW);
    AT_STARTUP.create(&ROWS, tr("At Startup"), &[tr("Show"), tr("Hide"), tr("Last")], STARTUP_ROW);
    ROWS.text(ELEMENTS_ROW, tr("Adjust OSD Elements"));
    ROWS.back(BACK_ROW);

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
            osd_positions::open();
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
