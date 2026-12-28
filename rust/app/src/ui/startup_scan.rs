//! What the goggles show after they are turned on.

use super::app::{save_setting, setting};
use super::look;
use super::menu::Page;
use super::widgets::{self, Choice, Rows};
use crate::language::tr;
use crate::lvgl::{Cells, Grid, Object, LAST, STRETCH};

const SCAN_ROW: usize = 0;
/// Two rows.
const SOURCE_ROW: usize = 1;
const BOOT_ROW: usize = 3;
const BACK_ROW: usize = 4;

pub static PAGE: Page = Page { click, ..Page::new("Startup Scan", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 100, 120, 146, 120, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 40, 40, 40, LAST] }
} else {
    Grid { columns: &[160, 150, 180, 220, 180, 160, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST] }
};

static SCAN: Choice = Choice::new();
/// In the order of `setting_autoscan_source_t`.
static SOURCE: Choice = Choice::new();
/// Yes: straight into the source. No: look for a channel with its protocol first.
static BOOT_TO_SOURCE: Choice = Choice::new();

fn create(menu: Object) -> Object {
    /// Only they have an analog receiver.
    const HAS_ANALOG: bool = cfg!(not(feature = "goggle"));

    let (page, section) = widgets::page(menu, tr("Startup Scan"));
    let content = widgets::content(section, &GRID, &ROWS);
    ROWS.bar(SOURCE_ROW).place((STRETCH, STRETCH), Cells(0, 6), Cells(SOURCE_ROW as _, 2));
    ROWS.allow(SOURCE_ROW + 1, false);

    SCAN.create(content, tr("Startup Scan"), &[tr("On"), tr("Last"), tr("Off")], SCAN_ROW as _);
    let sources = [tr("Last"), tr("HDZero"), tr("Analog"), tr("AV In"), tr("HDMI In"), tr("Auto")];
    let sources = if HAS_ANALOG { &sources } else { &sources[..5] };
    SOURCE.create_in_two_rows(content, tr("Source"), sources, SOURCE_ROW as _);
    BOOT_TO_SOURCE.create(content, tr("Boot to Source"), &[tr("Yes"), tr("No")], BOOT_ROW as _);
    // The text is wider than its column, and would be under the first arrow.
    BOOT_TO_SOURCE.move_to_column(3, BOOT_ROW as _);
    widgets::back(content, BACK_ROW);

    let last = tr("*if Startup Scan is 'Last', goggles will default to show last tuned channel");
    let boot = if HAS_ANALOG {
        tr("*'Boot to Source' does not affect AV In or HDMI In; they always load from boot")
    } else {
        tr("*'Boot to Source' does not affect Analog, AV In or HDMI In; they always load from boot")
    };
    widgets::note(content, &format!("{last}\n{boot}"), BACK_ROW + 1);

    SCAN.select(setting!(autoscan.status) as _);
    SOURCE.select(setting!(autoscan.source) as _);
    BOOT_TO_SOURCE.select(!setting!(autoscan.load_from_boot) as _);
    page
}

fn click(row: usize) {
    match row {
        SCAN_ROW => save_setting!(autoscan.status = SCAN.select_next() as _),
        SOURCE_ROW => save_setting!(autoscan.source = SOURCE.select_next() as _),
        BOOT_ROW => save_setting!(autoscan.load_from_boot = BOOT_TO_SOURCE.select_next() == 0),
        _ => {}
    }
}
