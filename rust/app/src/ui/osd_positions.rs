//! Where the elements of the goggles' own OSD are, changed over a preview of
//! them.

use std::ffi::c_int;

use super::app::{self, set_setting, setting};
use super::look::{self, px};
use super::widgets::{Choice, Rows, Slider, Stepper};
use crate::ffi::{self, setting_osd_goggle_element_t, setting_osd_t};
use crate::language::tr;
use crate::lvgl::{Object, Timer};
use crate::settings;
use crate::shared::Shared;

const WIDTH: i32 = px(860);
const EDGE: i32 = px(12);
/// The largest position.
const MOST: (i32, i32) = (1280, 720);
/// The preview can show the elements for HDZero, or those for analog.
const HAS_ANALOG: bool = !cfg!(feature = "goggle");

const MODE_ROW: usize = 0;
/// Only if there is a choice.
const PROTOCOL_ROW: usize = 1;
const ELEMENT_ROW: usize = 1 + HAS_ANALOG as usize;
const SHOW_ROW: usize = ELEMENT_ROW + 1;
const X_ROW: usize = ELEMENT_ROW + 2;
const Y_ROW: usize = ELEMENT_ROW + 3;
const SAVE_ROW: usize = ELEMENT_ROW + 4;
const CANCEL_ROW: usize = ELEMENT_ROW + 5;
const RESET_ROW: usize = ELEMENT_ROW + 6;
const ROW_COUNT: usize = RESET_ROW + 1;

static ROWS: Rows = Rows::new(ROW_COUNT as _);

/// 4x3 or 16x9.
static MODE: Choice = Choice::new();
static PROTOCOL: Choice = Choice::new();
static ELEMENT: Stepper = Stepper::new();
static SHOW: Choice = Choice::new();
static X_POSITION: Slider = Slider::new();
static Y_POSITION: Slider = Slider::new();

#[derive(Clone, Copy)]
struct Parts {
    panel: Object,
    /// What the last three rows want to say.
    save: Object,
    cancel: Object,
    reset: Object,
}
static PARTS: Shared<Parts> =
    Shared::new(Parts { panel: Object::NONE, save: Object::NONE, cancel: Object::NONE, reset: Object::NONE });

#[derive(Clone, Copy)]
struct State {
    is_open: bool,
    /// The dial changes the current row.
    is_changing: bool,
    /// The current row wants a second click.
    is_asking: bool,
    /// For a moment, after which this timer shows the usual text again.
    was_reset: bool,
    reset_timer: Option<Timer>,
    /// When the dial has changed a position the last time.
    last_step: u32,
    /// The settings before, for `cancel`.
    before: Option<setting_osd_t>,
}
static STATE: Shared<State> = Shared::new(State {
    is_open: false,
    is_changing: false,
    is_asking: false,
    was_reset: false,
    reset_timer: None,
    last_step: 0,
    before: None,
});

/// In the order of the settings.
const ELEMENTS: [&str; ffi::OSD_GOGGLE_NUM as usize] = [
    "Top Fan Speed",
    "Latency Lock",
    "VTX Temp",
    "VRX Temp",
    "Battery Low",
    "Battery Voltage",
    "Clock Date",
    "Clock Time",
    "Channel",
    "DVR",
    "VLQ",
    "Antenna 1",
    "Antenna 2",
    "Antenna 3",
    "Antenna 4",
    "Analog RSSI",
    "Temperature Top",
    "Temperature Left",
    "Temperature Right",
];

#[no_mangle]
extern "C" fn ui_osd_element_pos_init() {
    let panel = Object::screen().area();
    panel.show(false);
    panel.set_background(look::BLACK);
    // The preview is behind it.
    panel.set_background_opacity(ffi::LV_OPA_70 as _);
    ROWS.create_small(panel, ROW_COUNT, EDGE, WIDTH);
    panel.set_size(WIDTH, ROWS.end() + EDGE);
    panel.align(ffi::LV_ALIGN_BOTTOM_MID as _, 0, -px(75));

    MODE.create(&ROWS, tr("Mode"), &["4x3", "16x9"], MODE_ROW);
    if HAS_ANALOG {
        PROTOCOL.create(&ROWS, tr("Protocol"), &["HDZero", tr("Analog")], PROTOCOL_ROW);
    }
    let last = if setting!(storage.selftest) {
        ffi::OSD_GOGGLE_TEMP_RIGHT
    } else if HAS_ANALOG {
        ffi::OSD_GOGGLE_ANALOG_RSSI
    } else {
        ffi::OSD_GOGGLE_ANT3
    };
    let names = ELEMENTS[..=last as usize].iter().map(|name| tr(name).to_owned());
    ELEMENT.create(&ROWS, tr("Element"), ELEMENT_ROW);
    ELEMENT.set_options(names.collect());
    SHOW.create(&ROWS, tr("Show"), &[tr("Yes"), tr("No")], SHOW_ROW);
    X_POSITION.create(&ROWS, tr("Pos-X"), MOST.0, 0, X_ROW);
    Y_POSITION.create(&ROWS, tr("Pos-Y"), MOST.1, 0, Y_ROW);
    let [save, cancel, reset] = [(SAVE_ROW, "Save changes"), (CANCEL_ROW, "Cancel"), (RESET_ROW, "Reset all")]
        .map(|(row, name)| ROWS.text_at_end(row, tr(name), ""));
    ROWS.lay_out();
    PARTS.set(Parts { panel, save, cancel, reset });
    update();
    STATE.update(|state| state.last_step = now());
    select(MODE_ROW);
}

fn now() -> u32 {
    // SAFETY: a plain number.
    unsafe { ffi::lv_tick_get() }
}

fn select(row: usize) {
    ROWS.set_current(row);
    ROWS.mark(Some(row));
}

/// The settings of the selected element.
fn element() -> *mut setting_osd_goggle_element_t {
    let element = ELEMENT.selected();
    // SAFETY: only makes a pointer, to one that exists.
    unsafe { &raw mut (*(&raw mut ffi::g_setting)).osd.element[element] }
}

/// Its position in the current mode, x or y.
fn position(row: usize) -> *mut c_int {
    let is_narrow = setting!(osd.embedded_mode) == ffi::EMBEDDED_4x3;
    // SAFETY: as above.
    unsafe {
        let position = &raw mut (*element()).position;
        let position = if is_narrow { &raw mut (*position).mode_4_3 } else { &raw mut (*position).mode_16_9 };
        if row == X_ROW {
            &raw mut (*position).x
        } else {
            &raw mut (*position).y
        }
    }
}

/// Show the settings of the selected element.
fn update() {
    MODE.select(setting!(osd.embedded_mode) as _);
    // SAFETY, for all three: plain values.
    SHOW.select(i32::from(unsafe { !(*element()).show }));
    X_POSITION.set(unsafe { position(X_ROW).read_volatile() });
    Y_POSITION.set(unsafe { position(Y_ROW).read_volatile() });
}

fn update_preview() {
    // SAFETY: LVGL's mutex is held.
    unsafe { ffi::osd_update_element_positions() };
}

/// What one of the last three rows says next to its name.
fn say(row: usize, text: &str, color: ffi::lv_color_t) {
    let Parts { save, cancel, reset, .. } = PARTS.get();
    let label = match row {
        SAVE_ROW => save,
        CANCEL_ROW => cancel,
        RESET_ROW => reset,
        _ => return,
    };
    label.set_text(text);
    label.set_text_color(color);
}

fn show_usual_text(row: usize) {
    say(row, "", look::LIGHT);
}

/// The first click only asks. True for the second one.
fn is_confirmed(row: usize) -> bool {
    if STATE.get().is_asking {
        return true;
    }
    say(row, tr("Press again, or turn to cancel"), look::WHITE);
    STATE.update(|state| state.is_asking = true);
    false
}

fn reset() {
    if STATE.get().was_reset || !is_confirmed(RESET_ROW) {
        return;
    }
    // SAFETY: a table.
    let elements = unsafe { ffi::g_setting_defaults.osd.element };
    set_setting!(osd.element = elements);
    update();
    update_preview();
    say(RESET_ROW, tr("Elements reset"), look::GOOD);
    STATE.update(|state| {
        state.is_asking = false;
        state.was_reset = true;
        if let Some(timer) = state.reset_timer.take() {
            timer.delete();
        }
        state.reset_timer = Some(Timer::once(3000, || {
            STATE.update(|state| {
                state.was_reset = false;
                state.reset_timer = None;
            });
            show_usual_text(RESET_ROW);
        }));
    });
}

/// How far a step of the dial goes: the faster it is turned, the farther.
fn speed() -> i32 {
    let mut passed = 0;
    STATE.update(|state| {
        let now = now();
        passed = now.wrapping_sub(state.last_step);
        state.last_step = now;
    });
    speed_after(passed)
}

/// From 10 after 10 ms to 1 after 100 ms.
fn speed_after(milliseconds: u32) -> i32 {
    match milliseconds {
        0..=10 => 10,
        100.. => 1,
        _ => {
            let slowness = (milliseconds - 10) as f32 / 90.0;
            (((1.0 - f64::from(slowness)) * 9.0) as i32).max(1)
        }
    }
}

#[test]
fn faster_is_farther() {
    assert_eq!([0, 10, 11, 20, 55, 89, 99, 100, 5000].map(speed_after), [10, 10, 8, 7, 4, 1, 1, 1, 1]);
}

fn turn(step: i32) {
    let State { is_asking, is_changing, .. } = STATE.get();
    let row = ROWS.current();
    if is_asking {
        STATE.update(|state| state.is_asking = false);
        show_usual_text(row);
    }
    if !is_changing {
        // Up goes down the list.
        select((row as i32 - step).rem_euclid(ROW_COUNT as _) as _);
        return;
    }
    if row == ELEMENT_ROW {
        ELEMENT.select((ELEMENT.selected() as i32 - step).max(0) as _);
        update();
        return;
    }
    let most = if row == X_ROW { MOST.0 } else { MOST.1 };
    let position = position(row);
    // SAFETY: a plain number.
    unsafe { position.write_volatile((position.read_volatile() + step * speed()).clamp(0, most)) };
    update();
    update_preview();
}

/// Start or stop changing the current row.
fn set_changing(is_changing: bool) {
    match ROWS.current() {
        ELEMENT_ROW if is_changing => ELEMENT.open(),
        ELEMENT_ROW => {
            ELEMENT.accept();
        }
        X_ROW => X_POSITION.set_active(is_changing),
        Y_ROW => Y_POSITION.set_active(is_changing),
        _ => {}
    }
    STATE.update(|state| state.is_changing = is_changing);
}

/// True if the pilot is done.
fn click() -> bool {
    match ROWS.current() {
        MODE_ROW => {
            set_setting!(osd.embedded_mode = MODE.select_next() as _);
            update();
            update_preview();
        }
        // SAFETY: a plain value.
        PROTOCOL_ROW if HAS_ANALOG => unsafe {
            (&raw mut ffi::osd_element_preview_analog).write_volatile(PROTOCOL.select_next() == 1);
        },
        // SAFETY: as above.
        SHOW_ROW => unsafe { (*element()).show = SHOW.select_next() == 0 },
        ELEMENT_ROW | X_ROW | Y_ROW => set_changing(!STATE.get().is_changing),
        CANCEL_ROW if is_confirmed(CANCEL_ROW) => {
            cancel();
            return true;
        }
        SAVE_ROW if is_confirmed(SAVE_ROW) => {
            settings::save_osd_elements(&setting!(osd));
            STATE.update(|state| {
                state.is_open = false;
                state.is_asking = false;
            });
            show_usual_text(SAVE_ROW);
            super::osd::update_mode();
            return true;
        }
        RESET_ROW => reset(),
        _ => {}
    }
    false
}

/// As if it had just been opened.
fn start_again() {
    if STATE.get().is_changing {
        set_changing(false);
    }
    select(MODE_ROW);
    ELEMENT.select(0);
    if HAS_ANALOG {
        let is_analog = app::source() == ffi::SOURCE_AV_MODULE;
        // SAFETY: a plain value.
        unsafe { (&raw mut ffi::osd_element_preview_analog).write_volatile(is_analog) };
        PROTOCOL.select(is_analog.into());
    }
    STATE.update(|state| {
        state.is_asking = false;
        state.was_reset = false;
        if let Some(timer) = state.reset_timer.take() {
            timer.delete();
        }
    });
    for row in [SAVE_ROW, CANCEL_ROW, RESET_ROW] {
        show_usual_text(row);
    }
    update();
}

pub fn open() {
    STATE.update(|state| state.before = Some(setting!(osd)));
    start_again();
    STATE.update(|state| state.is_open = true);
}

/// Forget what was changed.
fn cancel() {
    STATE.update(|state| state.is_open = false);
    if let Some(before) = STATE.get().before {
        // SAFETY: a plain value.
        unsafe { (&raw mut ffi::g_setting.osd).write_volatile(before) };
    }
    start_again();
    update_preview();
}

#[no_mangle]
extern "C" fn ui_osd_element_pos_cancel_and_hide() {
    cancel();
}

/// The main loop calls it all the time.
#[no_mangle]
extern "C" fn ui_osd_element_pos_update() {
    PARTS.get().panel.show(STATE.get().is_open);
}

/// The dial was turned or pressed. 1 if the pilot is done.
#[no_mangle]
extern "C" fn ui_osd_element_pos_handle_input(key: c_int) -> c_int {
    match key as u32 {
        ffi::DIAL_KEY_CLICK => return click().into(),
        ffi::DIAL_KEY_UP | ffi::DIAL_KEY_DOWN => turn(app::step(key as _)),
        _ => {}
    }
    0
}
