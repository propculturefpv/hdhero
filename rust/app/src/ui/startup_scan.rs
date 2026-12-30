//! What the goggles show after they are turned on.

use super::app::{save_setting, setting};
use super::menu::Page;
use super::widgets::{self, Choice, Rows};
use crate::language::tr;
use crate::lvgl::Object;

const SCAN_ROW: usize = 0;
const SOURCE_ROW: usize = 1;
const BOOT_ROW: usize = 2;
const BACK_ROW: usize = 3;

pub static PAGE: Page = Page { click, ..Page::new("Startup Scan", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static SCAN: Choice = Choice::new();
/// In the order of `setting_autoscan_source_t`.
static SOURCE: Choice = Choice::new();
/// Yes: straight into the source. No: look for a channel with its protocol first.
static BOOT_TO_SOURCE: Choice = Choice::new();

fn create(menu: Object) -> Object {
    /// Only they have an analog receiver.
    const HAS_ANALOG: bool = cfg!(not(feature = "goggle"));

    let (page, content) = widgets::page(menu, tr("Startup Scan"));
    let last = tr("*if Startup Scan is 'Last', goggles will default to show last tuned channel");
    let boot = if HAS_ANALOG {
        tr("*'Boot to Source' does not affect AV In or HDMI In; they always load from boot")
    } else {
        tr("*'Boot to Source' does not affect Analog, AV In or HDMI In; they always load from boot")
    };
    let rest = widgets::space(widgets::note(content, &format!("{last}\n{boot}")));
    ROWS.create(content, BACK_ROW + 1, rest);

    SCAN.create(&ROWS, tr("Startup Scan"), &[tr("On"), tr("Last"), tr("Off")], SCAN_ROW);
    let sources = [tr("Last"), tr("HDZero"), tr("Analog"), tr("AV In"), tr("HDMI In"), tr("Auto")];
    SOURCE.create(&ROWS, tr("Source"), if HAS_ANALOG { &sources } else { &sources[..5] }, SOURCE_ROW);
    BOOT_TO_SOURCE.create(&ROWS, tr("Boot to Source"), &[tr("Yes"), tr("No")], BOOT_ROW);
    ROWS.back(BACK_ROW);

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
