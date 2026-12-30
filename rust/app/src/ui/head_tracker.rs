//! Head tracking, and the alarm for a tilted head. Each has its own rows.

use super::app::{self, save_setting, set_setting, setting};
use super::look::{self, px};
use super::menu::Page;
use super::widgets::{self, Choice, Rows, Slider};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Object, Timer};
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

/// The cards of the tracking and of the alarm. The first and the last are the same.
const TRACKING_CARDS: [usize; 6] = [0, 1, 2, 3, 4, 7];
const ALARM_CARDS: [usize; 4] = [0, 5, 6, 7];

pub static PAGE: Page = Page { enter, leave, turn, click, ..Page::new("Head Tracker", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

const MOST_ANGLE: i32 = 360;

/// The tracking or the alarm.
static VIEW: Choice = Choice::new();
static TRACKING: Choice = Choice::new();
static MOST: Slider = Slider::new();
static ALARM: Choice = Choice::new();
static LABELS: Shared<Labels> =
    Shared::new(Labels { calibrate: Object::NONE, angle: Object::NONE, channels: [Object::NONE; 3] });
static IS_ANGLE_ACTIVE: Shared<bool> = Shared::new(false);
/// Updates the bars while the page is open.
static UPDATE: Shared<Option<Timer>> = Shared::new(None);
/// Until the pilot can read that the angle for the alarm is set.
static NOTICE: Shared<Option<Timer>> = Shared::new(None);

#[derive(Clone, Copy)]
struct Labels {
    calibrate: Object,
    /// Sets the angle for the alarm.
    angle: Object,
    /// Pan, tilt and roll, as bars.
    channels: [Object; 3],
}

fn is_tracking_shown() -> bool {
    VIEW.selected() == 0
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Head Tracker"));
    ROWS.create_some(content, TRACKING_CARDS[5] + 1, TRACKING_CARDS.len(), 3 * CHANNEL_HEIGHT);
    VIEW.create(&ROWS, tr("Page"), &[tr("Tracking"), tr("Tilt Alarm")], TRACKING_CARDS[VIEW_ROW]);

    TRACKING.create(&ROWS, tr("Tracking"), &[tr("On"), tr("Off")], TRACKING_CARDS[TRACKING_ROW]);
    let calibrate = ROWS.text(TRACKING_CARDS[CALIBRATE_ROW], tr("Calibrate"));
    ROWS.text(TRACKING_CARDS[CENTER_ROW], tr("Set Center"));
    MOST.create(&ROWS, tr("Max Angle"), MOST_ANGLE, setting!(ht.max_angle), TRACKING_CARDS[MOST_ANGLE_ROW]);
    ALARM.create(&ROWS, tr("Alarm"), &[tr("Off"), tr("Video"), tr("Arm")], ALARM_CARDS[ALARM_ROW]);
    let angle = ROWS.text(ALARM_CARDS[ANGLE_ROW], tr("Set Alarm Angle"));
    ROWS.back(TRACKING_CARDS[BACK_ROW]);

    TRACKING.select(i32::from(!setting!(ht.enable)));
    ALARM.select(setting!(ht.alarm_state) as _);

    let channels = [("Pan", 3), ("Tilt", 2), ("Roll", 1)];
    let channels = channels.map(|(name, row)| create_channel(content, tr(name), row));
    LABELS.set(Labels { calibrate, angle, channels });
    update_rows();
    page
}

const CHANNEL_HEIGHT: i32 = px(56);

/// The position of the head, so many lines above the end of the page.
fn create_channel(content: Object, name: &str, line: i32) -> Object {
    let y = look::CONTENT_HEIGHT - line * CHANNEL_HEIGHT + px(16);
    widgets::text(content, name, look::small(), look::LIGHT).set_position(px(28), y);
    let bar = widgets::progress_bar(content, (px(640), px(16)));
    bar.set_position(px(548), y + px(10));
    // In microseconds, as for a servo.
    bar.set_bar_range(1000, 2000);
    bar.set_value(0);
    bar
}

/// Show the rows of the tracking or of the alarm, and which of them can be used.
fn update_rows() {
    let is_on = setting!(ht.enable);
    if is_tracking_shown() {
        ROWS.arrange(&TRACKING_CARDS);
        for row in [CALIBRATE_ROW, CENTER_ROW, MOST_ANGLE_ROW] {
            ROWS.enable(row, is_on);
        }
    } else {
        ROWS.arrange(&ALARM_CARDS);
        ROWS.enable(ALARM_ROW, is_on);
        ROWS.enable(ANGLE_ROW, is_on && setting!(ht.alarm_state) != ffi::SETTING_HT_ALARM_STATE_OFF);
    }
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
