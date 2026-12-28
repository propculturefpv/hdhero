//! What the recordings are like.

use super::app::{self, save_setting, set_setting, setting, Save};
use super::look;
use super::menu::Page;
use super::widgets::{self, Choice, Rows, Slider};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Cells, Grid, Object, LAST, STRETCH};
use crate::shared::Shared;

const MODE_ROW: usize = 0;
const FORMAT_ROW: usize = 1;
/// Two rows.
const BITRATE_ROW: usize = 2;
const RATE_CONTROL_ROW: usize = 4;
const QUALITY_ROW: usize = 5;
const MOST_QP_ROW: usize = 6;
const OSD_ROW: usize = 7;
const NAMING_ROW: usize = 8;
const ROLLING_ROW: usize = 9;
const STOP_DELAY_ROW: usize = 10;
const BACK_ROW: usize = 11;
const NOTE_ROW: usize = 12;

pub static PAGE: Page = Page { leave, turn, click, ..Page::new("Record Option", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid {
        columns: &[106, 132, 132, 106, 80, 80, LAST],
        rows: &[40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, LAST],
    }
} else {
    Grid {
        columns: &[160, 200, 200, 160, 120, 120, LAST],
        rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST],
    }
};

/// Automatic or manual.
static MODE: Choice = Choice::new();
static FORMAT: Choice = Choice::new();
static BITRATE: Choice = Choice::new();
static RATE_CONTROL: Choice = Choice::new();
static QUALITY: Slider = Slider::new();
static MOST_QP: Slider = Slider::new();
static OSD: Choice = Choice::new();
static NAMING: Choice = Choice::new();
static ROLLING: Choice = Choice::new();
static STOP_DELAY: Slider = Slider::new();

/// The row that the dial changes, and whether it has.
static ACTIVE: Shared<Option<(usize, bool)>> = Shared::new(None);

/// From low to high, except the first. The numbers are those that older firmware
/// has saved.
const BITRATES: [(&str, ffi::setting_record_bitrate_scale_t); 5] = [
    ("Normal", ffi::SETTING_RECORD_BITRATE_SCALE_NORMAL),
    ("1/4", ffi::SETTING_RECORD_BITRATE_SCALE_QUARTER),
    ("1/2", ffi::SETTING_RECORD_BITRATE_SCALE_HALF),
    ("1.5x", ffi::SETTING_RECORD_BITRATE_SCALE_HIGH),
    ("2x", ffi::SETTING_RECORD_BITRATE_SCALE_MAX),
];

/// Whether the OSD is drawn into the video, and whether it is saved as
/// subtitles.
const OSD_OPTIONS: [(&str, (bool, bool)); 4] =
    [("Video", (true, false)), ("SRT", (false, true)), ("Both", (true, true)), ("Off", (false, false))];

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Record Option"));
    section.add_flag(ffi::LV_OBJ_FLAG_SCROLLABLE);
    section.hide_scrollbar();
    let content = widgets::content(section, &GRID, &ROWS);

    MODE.create(content, tr("Record Mode"), &[tr("Auto"), tr("Manual")], MODE_ROW as _);
    FORMAT.create(content, tr("Record Format"), &["MP4", "TS"], FORMAT_ROW as _);
    let bitrates = BITRATES.map(|(name, _)| if name == "Normal" { tr(name) } else { name });
    BITRATE.create_in_two_rows(content, tr("Record Bitrate"), &bitrates, BITRATE_ROW as _);
    ROWS.bar(BITRATE_ROW).place((STRETCH, STRETCH), Cells(0, 6), Cells(BITRATE_ROW as _, 2));
    ROWS.allow(BITRATE_ROW + 1, false);
    RATE_CONTROL.create(content, tr("Rate Control"), &["CBR", "VBR"], RATE_CONTROL_ROW as _);
    QUALITY.create(content, tr("VBR Quality"), ffi::VBR_QUALITY_MAX as _, 0, QUALITY_ROW as _);
    MOST_QP.create(content, tr("VBR Max QP"), ffi::VBR_MAX_QP_MAX as _, 0, MOST_QP_ROW as _);
    let osd = OSD_OPTIONS.map(|(name, _)| if name == "SRT" { name } else { tr(name) });
    OSD.create(content, tr("Record OSD"), &osd, OSD_ROW as _);
    NAMING.create(content, tr("Naming Scheme"), &[tr("Digits"), tr("Date"), "ELRS"], NAMING_ROW as _);
    ROLLING.create(content, tr("Rolling Recording"), &[tr("Off"), tr("On")], ROLLING_ROW as _);
    ROLLING.move_right(2 * look::TEXT_PADDING);
    STOP_DELAY.create(content, tr("Auto DVR Stop Delay"), 30, 0, STOP_DELAY_ROW as _);
    widgets::back(content, BACK_ROW);
    let modes = tr("CBR keeps file size steady but quality varies with scene complexity; VBR treats bitrate as a ceiling for steadier quality and smaller files, with higher write peaks");
    let quality = tr("VBR Quality uses the encoder scale 0-13; Max QP is the quality floor (lower is better but creates larger files), and 40 is the suggested value");
    widgets::note(content, &format!("{modes}.\n{quality}."), NOTE_ROW);
    ROWS.allow(NOTE_ROW, false);

    MODE.select(setting!(record.mode_manual).into());
    FORMAT.select(setting!(record.format_ts).into());
    let bitrate = setting!(record.bitrate_scale);
    BITRATE.select(BITRATES.iter().position(|&(_, value)| value == bitrate).unwrap_or(0) as _);
    RATE_CONTROL.select(setting!(record.rc_mode) as _);
    let osd = (setting!(record.osd), setting!(record.osd_subtitles));
    OSD.select(OSD_OPTIONS.iter().position(|&(_, value)| value == osd).unwrap_or(0) as _);
    NAMING.select(setting!(record.naming) as _);
    ROLLING.select(setting!(record.rolling).into());
    for number in [&QUALITY_SETTING, &MOST_QP_SETTING, &STOP_DELAY_SETTING] {
        number.show();
    }
    update_rows();
    page
}

/// A row with a number.
struct Number {
    slider: &'static Slider,
    key: &'static std::ffi::CStr,
    get: fn() -> u8,
    set: fn(u8),
    text: fn(u8) -> String,
    range: (u32, u32),
    step: i32,
}

static QUALITY_SETTING: Number = Number {
    slider: &QUALITY,
    key: c"vbr_quality",
    get: || setting!(record.vbr_quality),
    set: |value| set_setting!(record.vbr_quality = value),
    text: |value| value.to_string(),
    range: (ffi::VBR_QUALITY_MIN, ffi::VBR_QUALITY_MAX),
    step: 1,
};
static MOST_QP_SETTING: Number = Number {
    slider: &MOST_QP,
    key: c"vbr_max_qp",
    get: || setting!(record.vbr_max_qp),
    set: |value| set_setting!(record.vbr_max_qp = value),
    text: |value| format!("{value}{}", if u32::from(value) == ffi::VBR_MAX_QP_RECOMMENDED { " *" } else { "" }),
    range: (0, ffi::VBR_MAX_QP_MAX),
    step: 1,
};
static STOP_DELAY_SETTING: Number = Number {
    slider: &STOP_DELAY,
    key: c"stop_delay_seconds",
    get: || setting!(record.stop_delay_seconds),
    set: |value| set_setting!(record.stop_delay_seconds = value),
    text: |value| if value == 0 { tr("Off").to_string() } else { format!("{value}s") },
    range: (0, 30),
    step: 5,
};

impl Number {
    fn of(row: usize) -> Option<&'static Self> {
        match row {
            QUALITY_ROW => Some(&QUALITY_SETTING),
            MOST_QP_ROW => Some(&MOST_QP_SETTING),
            STOP_DELAY_ROW => Some(&STOP_DELAY_SETTING),
            _ => None,
        }
    }

    fn show(&self) {
        let value = (self.get)();
        self.slider.set(value.into());
        self.slider.set_text(&(self.text)(value));
    }
}

/// The quality can be chosen only if the bitrate varies.
fn update_rows() {
    let is_variable = RATE_CONTROL.selected() == ffi::SETTING_RECORD_RC_VBR as i32;
    QUALITY.enable(is_variable);
    MOST_QP.enable(is_variable);
    ROWS.allow(QUALITY_ROW, is_variable);
    ROWS.allow(MOST_QP_ROW, is_variable);
}

fn leave() {
    let Some((row, has_changed)) = ACTIVE.get() else { return };
    if let Some(number) = Number::of(row) {
        number.slider.set_active(false);
        app::select_row();
        // Only now, as every step would write to the flash memory.
        if has_changed {
            (number.get)().save(c"record", number.key);
        }
    }
    ACTIVE.set(None);
}

fn turn(key: u8) {
    let Some((row, _)) = ACTIVE.get() else { return };
    let Some(number) = Number::of(row) else { return };
    let before = (number.get)();
    let (least, most) = number.range;
    let value = (i32::from(before) + app::step(key) * number.step).clamp(least as _, most as _) as u8;
    if value != before {
        (number.set)(value);
        number.show();
        ACTIVE.set(Some((row, true)));
    }
}

fn click(row: usize) {
    if ACTIVE.get().is_some() {
        leave();
        return;
    }
    match row {
        MODE_ROW => save_setting!(record.mode_manual = MODE.select_next() != 0),
        FORMAT_ROW => save_setting!(record.format_ts = FORMAT.select_next() != 0),
        BITRATE_ROW => save_setting!(record.bitrate_scale = BITRATES[BITRATE.select_next() as usize].1),
        RATE_CONTROL_ROW => {
            save_setting!(record.rc_mode = RATE_CONTROL.select_next() as _);
            update_rows();
        }
        OSD_ROW => {
            let (in_video, as_subtitles) = OSD_OPTIONS[OSD.select_next() as usize].1;
            save_setting!(record.osd = in_video);
            save_setting!(record.osd_subtitles = as_subtitles);
        }
        NAMING_ROW => {
            save_setting!(record.naming = NAMING.select_next() as _);
            if setting!(record.naming) != ffi::SETTING_NAMING_ELRS {
                // SAFETY: any thread may call it.
                unsafe { ffi::dvr_clear_race_label() };
            }
        }
        ROLLING_ROW => save_setting!(record.rolling = ROLLING.select_next() != 0),
        _ => {
            if let Some(number) = Number::of(row) {
                ACTIVE.set(Some((row, false)));
                app::change_value();
                number.slider.set_active(true);
            }
        }
    }
}
