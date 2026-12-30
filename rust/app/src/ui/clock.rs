//! Date and time.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

use super::app::{self, save_setting, setting};
use super::look;
use super::menu::{self, Page};
use super::question::Question;
use super::widgets::{self, Choice, Rows, Stepper};
use crate::ffi::{self, rtc_date};
use crate::language::tr;
use crate::lvgl::{Object, Timer};
use crate::shared::Shared;

// The first rows are year, month, day, hour, minute and second.
const FORMAT_ROW: usize = 6;
const SET_ROW: usize = 7;
const BACK_ROW: usize = 8;

pub static PAGE: Page = Page {
    fact: || NOW.lock().unwrap().clone(),
    back: cancel,
    enter,
    leave,
    update,
    turn,
    click,
    ..Page::new("Clock", &ROWS, create)
};
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

/// The first option of each part.
const FIRST: [i32; 6] = [2023, 1, 1, 0, 0, 0];
const YEARS: i32 = 300;

const NO_DATE: rtc_date = rtc_date { year: 0, month: 0, day: 0, hour: 0, min: 0, sec: 0 };

static PARTS: [Stepper; 6] = [const { Stepper::new() }; 6];
static HOURS: Choice = Choice::new();
/// Date, time, and AM or PM.
static NOW: Mutex<String> = Mutex::new(String::new());
static LABELS: Shared<Labels> = Shared::new(Labels { state: Object::NONE, battery: Object::NONE });

#[derive(Clone, Copy)]
struct Labels {
    /// What the pilot still has to do to set the clock.
    state: Object,
    battery: Object,
}

/// The part that the dial changes.
static OPEN: Shared<Option<usize>> = Shared::new(None);
/// The pilot can read that the clock is being set.
static IS_SETTING: AtomicBool = AtomicBool::new(false);
/// The pilot has selected something, but not set the clock yet.
static IS_CHANGED: AtomicBool = AtomicBool::new(false);
static DATE: Shared<rtc_date> = Shared::new(NO_DATE);
static LAST_INPUT: AtomicU32 = AtomicU32::new(0);
static LAST_UPDATE: AtomicU32 = AtomicU32::new(0);
static UPDATES: AtomicU32 = AtomicU32::new(0);

fn ticks() -> u32 {
    // SAFETY: only a number.
    unsafe { ffi::lv_tick_get() }
}

fn now() -> rtc_date {
    let mut date = NO_DATE;
    // SAFETY: room for one.
    unsafe { ffi::rtc_get_clock(&mut date) };
    date
}

fn parts(date: &rtc_date) -> [i32; 6] {
    [date.year, date.month, date.day, date.hour, date.min, date.sec]
}

/// The clock keeps its time without power.
fn has_battery() -> bool {
    // SAFETY: LVGL's mutex is held.
    unsafe { ffi::rtc_has_battery() == 0 }
}

/// The options of a part, all with two digits or more.
fn options(first: i32, count: i32) -> Vec<String> {
    (first..first + count).map(|number| format!("{number:02}")).collect()
}

/// Fill the rows and select this date. Its day may be too large for its
/// month, then it is changed.
fn fill(date: &mut rtc_date) {
    // SAFETY: only numbers.
    let days = unsafe { ffi::rtc_days_per_month(date.year as _, (date.month - 1) as _) };
    date.day = date.day.min(days);
    let counts = [YEARS, 12, days, 24, 60, 60];
    for (i, part) in PARTS.iter().enumerate() {
        part.set_options(options(FIRST[i], counts[i]));
        select(i, date);
    }
}

/// The last option if there is no such.
fn select(part: usize, date: &rtc_date) {
    PARTS[part].select((parts(date)[part] - FIRST[part]) as u16 as _);
}

fn selected_date() -> rtc_date {
    let mut parts = PARTS.iter().zip(FIRST);
    let mut next = || parts.next().map_or(0, |(part, first)| first + part.selected() as i32);
    rtc_date { year: next(), month: next(), day: next(), hour: next(), min: next(), sec: next() }
}

fn create(menu: Object) -> Object {
    DATE.set(now());
    let (page, content) = widgets::page(menu, tr("Clock"));
    let battery = if has_battery() {
        Object::NONE
    } else {
        widgets::note(content, &format!("{}.", tr("Battery not installed or clock not configured")))
    };
    let rest = if battery.exists() { widgets::space(battery) } else { 0 };
    ROWS.create(content, BACK_ROW + 1, rest);

    for (row, (part, name)) in PARTS.iter().zip(["Year", "Month", "Day", "Hour", "Minute", "Second"]).enumerate() {
        part.create(&ROWS, tr(name), row);
    }
    let mut date = DATE.get();
    fill(&mut date);
    DATE.set(date);
    if date.year < FIRST[0] {
        PARTS[0].select(0);
    }

    let twelve = format!("{}/{}", tr("AM"), tr("PM"));
    HOURS.create(&ROWS, tr("Format"), &[twelve.as_str(), tr("24 Hour")], FORMAT_ROW);
    HOURS.select(setting!(clock.format));
    let state = ROWS.text_with_value(SET_ROW, tr("Set Clock"), "");
    ROWS.back(BACK_ROW);
    LABELS.set(Labels { state, battery });
    page
}

fn show_now() {
    let date = now();
    let has_24_hours = setting!(clock.format) != 0;
    let hour = match date.hour {
        hour if has_24_hours => hour,
        hour if hour > 12 => hour - 12,
        0 => 12,
        hour => hour,
    };
    let half = match date.hour {
        _ if has_24_hours => "",
        12.. => tr("PM"),
        _ => tr("AM"),
    };
    let day = format!("{:04}/{:02}/{:02}", date.year, date.month, date.day);
    let time = format!("{hour:02}:{:02}:{:02}", date.min, date.sec);
    *NOW.lock().unwrap() = format!("{day}  {time} {half}").trim_end().to_owned();
}

/// Four times a second. The time is right also while the page is not entered.
fn update(_: u32) {
    if ticks().wrapping_sub(LAST_UPDATE.load(Relaxed)) < 250 {
        return;
    }
    LAST_UPDATE.store(ticks(), Relaxed);
    show_now();
    if UPDATES.fetch_add(1, Relaxed) % 4 == 3 {
        follow_clock();
    }
}

/// Let the rows show the time too, but never while the pilot uses them.
fn follow_clock() {
    let is_in_use = IS_CHANGED.load(Relaxed) || OPEN.get().is_some();
    if is_in_use || ticks().wrapping_sub(LAST_INPUT.load(Relaxed)) < 3000 {
        return;
    }
    let mut date = now();
    let before = DATE.get();
    if (date.year, date.month) != (before.year, before.month) {
        fill(&mut date);
    } else {
        for (i, part) in PARTS.iter().enumerate() {
            if part.selected() as i32 != parts(&date)[i] - FIRST[i] {
                select(i, &date);
            }
        }
    }
    DATE.set(date);
}

fn show_state() {
    let text = if IS_SETTING.load(Relaxed) {
        format!("{} {}...", tr("Updating"), tr("Clock"))
    } else if IS_CHANGED.load(Relaxed) {
        tr("Not set yet").to_owned()
    } else {
        String::new()
    };
    LABELS.get().state.set_text(&text);
}

fn end_setting() {
    IS_SETTING.store(false, Relaxed);
    ROWS.freeze(false);
    show_state();
}

fn set_clock() {
    let date = selected_date();
    DATE.set(date);
    save_setting!(clock.year = date.year);
    save_setting!(clock.month = date.month);
    save_setting!(clock.day = date.day);
    save_setting!(clock.hour = date.hour);
    save_setting!(clock.min = date.min);
    save_setting!(clock.sec = date.sec);
    // SAFETY: LVGL's mutex is held.
    unsafe { ffi::rtc_set_clock(&date) };
    show_now();
    IS_CHANGED.store(false, Relaxed);
    end_setting();
    if has_battery() {
        LABELS.get().battery.show(false);
    }
}

fn enter() {
    let mut date = now();
    fill(&mut date);
    DATE.set(date);
    show_now();
}

fn leave() {
    cancel();
    let mut date = DATE.get();
    fill(&mut date);
    DATE.set(date);
    IS_CHANGED.store(false, Relaxed);
    end_setting();
}

/// The part that the dial changes stays as it was.
fn cancel() -> bool {
    let Some(part) = OPEN.get() else { return false };
    PARTS[part].cancel();
    OPEN.set(None);
    app::select_row();
    true
}

fn turn(key: u8) {
    LAST_INPUT.store(ticks(), Relaxed);
    if let Some(part) = OPEN.get() {
        PARTS[part].turn(key);
    }
}

fn click(row: usize) {
    LAST_INPUT.store(ticks(), Relaxed);
    if IS_SETTING.load(Relaxed) {
        return;
    }
    match row {
        FORMAT_ROW => save_setting!(clock.format = HOURS.select_next()),
        SET_ROW => ask(),
        BACK_ROW => {}
        part if OPEN.get().is_some() => accept(part),
        part => {
            OPEN.set(Some(part));
            PARTS[part].open();
            app::change_value();
        }
    }
}

fn ask() {
    let rtc_date { year, month, day, hour, min, .. } = selected_date();
    let text = format!("{year:04}/{month:02}/{day:02}  {hour:02}:{min:02}");
    menu::ask(
        &PAGE,
        Question {
            title: tr("Set Clock").to_owned(),
            facts: vec![(tr("Clock").to_owned(), text, look::WHITE)],
            text: String::new(),
            yes: Some((tr("Set Clock").to_owned(), || {
                IS_SETTING.store(true, Relaxed);
                ROWS.freeze(true);
                show_state();
                Timer::once(1000, set_clock);
            })),
        },
    );
}

fn accept(part: usize) {
    OPEN.set(None);
    app::select_row();
    if PARTS[part].accept() {
        IS_CHANGED.store(true, Relaxed);
        show_state();
    }
    // Another month can have fewer days.
    if part < 2 {
        fill(&mut selected_date());
    }
}
