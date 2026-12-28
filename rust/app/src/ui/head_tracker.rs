//! Head tracking, and the alarm for a tilted head. Each has its own rows.

use super::app::{self, save_setting, set_setting, setting};
use super::look;
use super::menu::Page;
use super::widgets::{self, Choice, Rows, Slider};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{rgb, Cells, Grid, Object, Timer, CENTER, LAST, START};
use crate::shared::Shared;

const VIEW_ROW: usize = 0;
const TRACKING_ROW: usize = 1;
const CALIBRATE_ROW: usize = 2;
const CENTER_ROW: usize = 3;
const MOST_ANGLE_ROW: usize = 4;
const BACK_ROW: usize = 5;
// While the page shows the alarm.
const ALARM_ROW: usize = 1;
const ANGLE_ROW: usize = 2;

pub static PAGE: Page = Page { enter, leave, turn, click, ..Page::new("Head Tracker", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 106, 106, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 26, 26, 26, 40, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 160, 160, 160, LAST], rows: &[55, 55, 55, 55, 55, 55, 60, 30, 40, 40, 40, LAST] }
};

const MOST_ANGLE: i32 = 360;

/// The tracking or the alarm.
static VIEW: Choice = Choice::new();
static TRACKING: Choice = Choice::new();
static MOST: Slider = Slider::new();
static ALARM: Choice = Choice::new();
static LABELS: Shared<Labels> = Shared::new(Labels {
    calibrate: Object::NONE,
    center: Object::NONE,
    angle: Object::NONE,
    channels: [Object::NONE; 3],
});
static IS_ANGLE_ACTIVE: Shared<bool> = Shared::new(false);
/// Updates the bars while the page is open.
static UPDATE: Shared<Option<Timer>> = Shared::new(None);
/// Until the pilot can read that the angle for the alarm is set.
static NOTICE: Shared<Option<Timer>> = Shared::new(None);

#[derive(Clone, Copy)]
struct Labels {
    calibrate: Object,
    center: Object,
    /// Sets the angle for the alarm.
    angle: Object,
    /// Pan, tilt and roll, as bars.
    channels: [Object; 3],
}

fn is_tracking_shown() -> bool {
    VIEW.selected() == 0
}

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Head Tracker"));
    let content = widgets::content(section, &GRID, &ROWS);
    VIEW.create(content, tr("Page"), &[tr("Tracking"), tr("Tilt Alarm")], VIEW_ROW as _);

    ALARM.create(content, tr("Alarm"), &[tr("Off"), tr("Video"), tr("Arm")], ALARM_ROW as _);
    let angle = widgets::label(content, tr("Set Alarm Angle"), 1, ANGLE_ROW as _, 1);
    angle.never_scroll();

    TRACKING.create(content, tr("Tracking"), &[tr("On"), tr("Off")], TRACKING_ROW as _);
    let calibrate = widgets::label(content, tr("Calibrate"), 1, CALIBRATE_ROW as _, 1);
    let center = widgets::label(content, tr("Set Center"), 1, CENTER_ROW as _, 1);
    MOST.create(content, tr("Max Angle"), MOST_ANGLE, setting!(ht.max_angle), MOST_ANGLE_ROW as _);
    widgets::back(content, BACK_ROW);

    TRACKING.select(i32::from(!setting!(ht.enable)));
    ALARM.select(setting!(ht.alarm_state) as _);

    let channels = [("Pan", 7), ("Tilt", 8), ("Roll", 9)];
    let channels = channels.map(|(name, row)| create_channel(content, tr(name), row));
    LABELS.set(Labels { calibrate, center, angle, channels });
    update_rows();
    page
}

fn create_channel(content: Object, name: &str, row: u32) -> Object {
    let (width, height) = if look::IS_SMALL { (320, 16) } else { (500, 25) };
    widgets::label(content, name, 1, row, 1);
    let bar = content.bar();
    // In microseconds, as for a servo.
    bar.set_bar_range(1000, 2000);
    bar.set_size(width, height);
    bar.center(0, 0);
    bar.set_value(0);
    bar.set_background(rgb(0xff, 0xff, 0xff));
    bar.set_corner_radius(0);
    bar.set_filling(if look::IS_SMALL { rgb(0, 0x80, 0) } else { rgb(0, 0xff, 0) });
    bar.place((START, CENTER), Cells(2, 1), Cells(row, 1));
    bar
}

/// Show the rows of the tracking or of the alarm, and which of them can be used.
fn update_rows() {
    let is_on = setting!(ht.enable);
    let is_tracking = is_tracking_shown();
    let labels = LABELS.get();
    if is_tracking {
        labels.calibrate.enable(is_on);
        labels.center.enable(is_on);
        MOST.enable(is_on);
        ROWS.allow(TRACKING_ROW, true);
        for row in [CALIBRATE_ROW, CENTER_ROW, MOST_ANGLE_ROW] {
            ROWS.allow(row, is_on);
        }
    } else {
        let has_alarm = is_on && setting!(ht.alarm_state) != ffi::SETTING_HT_ALARM_STATE_OFF;
        labels.angle.enable(has_alarm);
        ALARM.enable(is_on);
        ROWS.allow(ALARM_ROW, is_on);
        ROWS.allow(ANGLE_ROW, has_alarm);
        ROWS.allow(CENTER_ROW, false);
        ROWS.allow(MOST_ANGLE_ROW, false);
    }

    TRACKING.show(is_tracking);
    MOST.show(is_tracking);
    labels.calibrate.show(is_tracking);
    labels.center.show(is_tracking);
    ALARM.show(!is_tracking);
    labels.angle.show(!is_tracking);
}

fn enter() {
    MOST.set(setting!(ht.max_angle));
    UPDATE.set(Some(Timer::new(50, show_channels)));
    IS_ANGLE_ACTIVE.set(false);
}

fn show_channels() {
    for (i, bar) in LABELS.get().channels.into_iter().enumerate() {
        // SAFETY: the head tracker has at least three channels.
        bar.set_value(unsafe { ffi::ht_get_channels().add(i).read_volatile() }.into());
    }
}

fn leave() {
    if IS_ANGLE_ACTIVE.get() {
        leave_angle();
    }
    if let Some(timer) = UPDATE.get() {
        timer.delete();
        UPDATE.set(None);
    }
    end_notice();
}

fn leave_angle() {
    app::select_row();
    MOST.set_active(false);
    save_setting!(ht.max_angle = setting!(ht.max_angle));
    IS_ANGLE_ACTIVE.set(false);
}

fn turn(key: u8) {
    if NOTICE.get().is_some() || !IS_ANGLE_ACTIVE.get() || app::step(key) == 0 {
        return;
    }
    let angle = (MOST.value() + app::step(key)).clamp(0, MOST_ANGLE);
    MOST.set(angle);
    // SAFETY: only a number.
    unsafe { ffi::ht_set_maxangle(angle) };
    set_setting!(ht.max_angle = angle);
}

fn click(row: usize) {
    if row == VIEW_ROW {
        VIEW.select_next();
    } else if is_tracking_shown() {
        click_tracking(row);
    } else {
        click_alarm(row);
    }
    update_rows();
}

fn click_tracking(row: usize) {
    match row {
        TRACKING_ROW => {
            let is_on = TRACKING.select_next() == 0;
            save_setting!(ht.enable = is_on);
            // SAFETY: LVGL's mutex is held.
            unsafe {
                if is_on {
                    ffi::ht_enable();
                } else {
                    ffi::ht_disable();
                }
            }
        }
        CALIBRATE_ROW => {
            let label = LABELS.get().calibrate;
            label.set_text(&format!("{}...", tr("Calibrating")));
            app::draw();
            // SAFETY: as above.
            unsafe { ffi::ht_calibrate() };
            label.set_text(tr("Re-calibrate"));
            app::draw();
        }
        // SAFETY: as above.
        CENTER_ROW => unsafe { ffi::ht_set_center_position() },
        MOST_ANGLE_ROW if IS_ANGLE_ACTIVE.get() => leave_angle(),
        MOST_ANGLE_ROW => {
            app::change_value();
            MOST.set_active(true);
            IS_ANGLE_ACTIVE.set(true);
        }
        _ => {}
    }
}

fn click_alarm(row: usize) {
    match row {
        ALARM_ROW => save_setting!(ht.alarm_state = ALARM.select_next() as _),
        ANGLE_ROW => {
            LABELS.get().angle.set_text("Updating Angle...");
            if let Some(timer) = NOTICE.get() {
                timer.delete();
            }
            NOTICE.set(Some(Timer::once(1000, end_notice)));
            // SAFETY: only reads the sensor's values.
            unsafe { ffi::ht_set_alarm_angle() };
        }
        _ => {}
    }
}

fn end_notice() {
    LABELS.get().angle.set_text(tr("Set Alarm Angle"));
    if let Some(timer) = NOTICE.get() {
        timer.delete();
        NOTICE.set(None);
    }
}
