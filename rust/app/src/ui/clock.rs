//! Date and time.
//!
//! The dial goes through more than one thing in a row here, so this page does
//! itself what the menu does for the others.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};

use super::app::{self, save_setting, setting};
use super::menu::Page;
use super::widgets::{self, Choice, Dropdown, Rows};
use super::{look, style};
use crate::ffi::{self, rtc_date};
use crate::language::tr;
use crate::lvgl::{Cells, Grid, Object, Timer, LAST, MAIN, START};
use crate::shared::Shared;

// What the dial can be on. First year, month, day, hour, minute and second.
const FORMAT: usize = 6;
const SET: usize = 7;
const BACK: usize = 8;
const COUNT: usize = 9;

const FORMAT_ROW: usize = 2;
const DATE_ROW: usize = 5;
const BATTERY_ROW: usize = 6;

pub static PAGE: Page = Page { enter, leave, update, turn, click, ..Page::new("Clock", &ROWS, create) };
/// Without a count, the menu does not select any.
static ROWS: Rows = Rows::new(0);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 106, 106, 106, LAST], rows: &[40, 40, 40, 40, 40, 10, 6, 40, 40, 40, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 160, 160, 160, LAST], rows: &[60, 60, 60, 60, 60, 15, 10, 60, 60, 60, LAST] }
};

/// The first option of each dropdown.
const FIRST: [i32; 6] = [2023, 1, 1, 0, 0, 0];
const YEARS: i32 = 300;

const NO_DATE: rtc_date = rtc_date { year: 0, month: 0, day: 0, hour: 0, min: 0, sec: 0 };

static DROPDOWNS: Shared<[Object; 6]> = Shared::new([Object::NONE; 6]);
static HOURS: Choice = Choice::new();
static LABELS: Shared<Labels> =
    Shared::new(Labels { set: Object::NONE, now: [Object::NONE; 3], battery: Object::NONE });

#[derive(Clone, Copy)]
struct Labels {
    set: Object,
    /// Date, time, and AM or PM.
    now: [Object; 3],
    battery: Object,
}

/// What setting the clock waits for.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Idle,
    /// Another click.
    Asked,
    /// The pilot can read that it happens.
    Running,
}

static SELECTED: AtomicUsize = AtomicUsize::new(0);
/// The dropdown is open, and had this option before.
static OPEN: Shared<Option<u32>> = Shared::new(None);
static STEP: Shared<Step> = Shared::new(Step::Idle);
/// The pilot has selected something, but not set the clock yet.
static IS_CHANGED: AtomicBool = AtomicBool::new(false);
/// Draws attention to that. Never ends.
static GLOW: Shared<Option<Timer>> = Shared::new(None);
/// How red it is, and how that changes.
static RED: Shared<(i32, i32)> = Shared::new((150, 20));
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

/// The options of a dropdown, all with two digits or more.
fn options(first: i32, count: i32) -> String {
    (first..first + count).map(|number| format!("{number:02}")).collect::<Vec<_>>().join("\n")
}

/// Fill the dropdowns and select this date. Its day may be too large for its
/// month, then it is changed.
fn fill(date: &mut rtc_date) {
    // SAFETY: only numbers.
    let days = unsafe { ffi::rtc_days_per_month(date.year as _, (date.month - 1) as _) };
    date.day = date.day.min(days);
    let counts = [YEARS, 12, days, 24, 60, 60];
    for (i, dropdown) in DROPDOWNS.get().into_iter().enumerate() {
        dropdown.set_options(&options(FIRST[i], counts[i]));
        select(dropdown, i, date);
    }
}

/// The last option if there is no such.
fn select(dropdown: Object, part: usize, date: &rtc_date) {
    dropdown.select_option((parts(date)[part] - FIRST[part]) as u16 as u32);
}

fn selected_date() -> rtc_date {
    let mut dropdowns = DROPDOWNS.get().into_iter().zip(FIRST);
    let mut next = || dropdowns.next().map_or(0, |(dropdown, first)| first + dropdown.selected_option() as i32);
    rtc_date { year: next(), month: next(), day: next(), hour: next(), min: next(), sec: next() }
}

fn create(menu: Object) -> Object {
    DATE.set(now());
    let (page, section) = widgets::page(menu, tr("Clock"));
    let content = widgets::content(section, &GRID, &ROWS);

    DROPDOWNS.set(std::array::from_fn(|i| {
        let look = Dropdown {
            columns: Cells(i as u32 % 3 + 1, 1),
            row: i as u32 / 3,
            size: if look::IS_SMALL { (106, 26) } else { (160, 40) },
            padding_top: 4,
            align: START,
            font: look::text_font(),
        };
        widgets::dropdown(content, "", &look)
    }));
    let mut date = DATE.get();
    fill(&mut date);
    DATE.set(date);
    if date.year < FIRST[0] {
        DROPDOWNS.get()[0].select_option(0);
    }

    let twelve = format!("{}/{}", tr("AM"), tr("PM"));
    let formats = [twelve.as_str(), tr("24 Hour")];
    HOURS.create(content, tr("Format"), &formats, FORMAT_ROW as _);
    HOURS.select(setting!(clock.format));
    let set = widgets::label(content, tr("Set Clock"), 1, bar_of(SET) as _, 3);
    widgets::back(content, bar_of(BACK));

    let now = [0, 100, 170].map(|x| {
        let label = widgets::note(content, "", DATE_ROW);
        label.align_text(ffi::LV_TEXT_ALIGN_RIGHT);
        label.set_padding_top(if look::IS_SMALL { 6 } else { 8 });
        label.set_padding_left(x);
        label
    });
    let battery = if has_battery() {
        Object::NONE
    } else {
        let text = tr("Battery not installed or clock not configured");
        widgets::note(content, &format!("*{text}."), BATTERY_ROW)
    };
    LABELS.set(Labels { set, now, battery });
    page
}

/// The row of what is not a dropdown.
fn bar_of(item: usize) -> usize {
    item - FORMAT + FORMAT_ROW
}

/// Show what the dial is on, if on anything.
fn mark(selected: Option<usize>) {
    for item in FORMAT..COUNT {
        ROWS.bar(bar_of(item)).show(selected == Some(item));
    }
    for (i, dropdown) in DROPDOWNS.get().into_iter().enumerate() {
        let is_selected = selected == Some(i);
        dropdown.remove_style(&style::DROPDOWN, MAIN);
        if is_selected {
            dropdown.add_style(&style::DROPDOWN, MAIN);
        }
        if look::IS_SMALL {
            dropdown.set_border_color(if is_selected { look::ACCENT } else { look::DROPDOWN });
        }
    }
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
    let [day, time, half_label] = LABELS.get().now;
    day.set_text(&format!("{:04}/{:02}/{:02}", date.year, date.month, date.day));
    time.set_text(&format!("{hour:02}:{:02}:{:02}", date.min, date.sec));
    half_label.set_text(half);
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

/// Let the dropdowns show the time too, but never while the pilot uses them.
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
        for (i, dropdown) in DROPDOWNS.get().into_iter().enumerate() {
            if dropdown.selected_option() as i32 != parts(&date)[i] - FIRST[i] {
                select(dropdown, i, &date);
            }
        }
    }
    DATE.set(date);
}

fn end_setting() {
    LABELS.get().set.set_text(tr("Set Clock"));
    STEP.set(Step::Idle);
}

fn glow() {
    if !IS_CHANGED.load(Relaxed) || STEP.get() != Step::Idle {
        return;
    }
    let (red, change) = RED.get();
    LABELS.get().set.set_text(&format!("#{red:02x}0000 {}#", tr("Set Clock")));
    let change = match red {
        250.. => -20,
        ..=150 => 20,
        _ => change,
    };
    RED.set((red.clamp(150, 250) + change, change));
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
    end_setting();
    IS_CHANGED.store(false, Relaxed);
    if has_battery() {
        LABELS.get().battery.show(false);
    }
}

fn enter() {
    let mut date = now();
    fill(&mut date);
    DATE.set(date);
    show_now();
    mark(Some(0));
}

fn leave() {
    end_setting();
    mark(None);
    for label in LABELS.get().now {
        label.set_text("");
    }
    let mut date = DATE.get();
    fill(&mut date);
    DATE.set(date);
    for dropdown in DROPDOWNS.get() {
        dropdown.close();
    }
    IS_CHANGED.store(false, Relaxed);
    OPEN.set(None);
    SELECTED.store(0, Relaxed);
}

fn turn(key: u8) {
    LAST_INPUT.store(ticks(), Relaxed);
    if STEP.get() == Step::Running {
        return;
    }
    STEP.set(Step::Idle);
    if !IS_CHANGED.load(Relaxed) {
        end_setting();
    }
    let step = app::step(key);
    let selected = SELECTED.load(Relaxed);
    if OPEN.get().is_some() {
        let key = if step == 1 { ffi::LV_KEY_UP } else { ffi::LV_KEY_DOWN };
        DROPDOWNS.get()[selected].send_key(key as _);
    } else {
        // The other way round than in the rest of the menu.
        SELECTED.store((selected as i32 - step).rem_euclid(COUNT as i32) as _, Relaxed);
    }
    mark(Some(SELECTED.load(Relaxed)));
}

fn click(_: usize) {
    LAST_INPUT.store(ticks(), Relaxed);
    if STEP.get() == Step::Running {
        return;
    }
    match SELECTED.load(Relaxed) {
        FORMAT => save_setting!(clock.format = HOURS.select_next()),
        SET if STEP.get() == Step::Asked => {
            LABELS.get().set.set_text(&format!("#FF0000 {} {}...#", tr("Updating"), tr("Clock")));
            Timer::once(1000, set_clock);
            STEP.set(Step::Running);
        }
        SET => {
            LABELS.get().set.set_text(&format!("#FFFF00 {}...#", tr("Click to confirm or Scroll to cancel")));
            STEP.set(Step::Asked);
        }
        BACK => app::leave_page(),
        part => match OPEN.get() {
            None => open(part),
            Some(before) => accept(part, before),
        },
    }
}

fn open(part: usize) {
    let dropdown = DROPDOWNS.get()[part];
    OPEN.set(Some(dropdown.selected_option()));
    widgets::open(dropdown);
}

fn accept(part: usize, before: u32) {
    let dropdown = DROPDOWNS.get()[part];
    dropdown.send(ffi::LV_EVENT_RELEASED);
    OPEN.set(None);
    if dropdown.selected_option() != before {
        IS_CHANGED.store(true, Relaxed);
        if GLOW.get().is_none() {
            GLOW.set(Some(Timer::new(50, glow)));
        }
    }
    // Another month can have fewer days.
    if part < 2 {
        fill(&mut selected_date());
    }
}
