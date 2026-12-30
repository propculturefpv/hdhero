//! What the dial and the buttons do during video.

use super::app::{self, save_setting, setting};
use super::menu::Page;
use super::widgets::{self, Rows, Stepper};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::Object;
use crate::shared::Shared;

const DIAL_ROW: usize = 0;
const BACK_ROW: usize = 6;

pub static PAGE: Page = Page { back: cancel, leave, turn, click, ..Page::new("Input", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

/// One for each control, in the order of the rows.
static ACTIONS: [Stepper; BACK_ROW] = [const { Stepper::new() }; BACK_ROW];
/// The one that the dial changes.
static OPEN: Shared<Option<usize>> = Shared::new(None);

/// The number that is saved, the name, and the function.
type Action<F> = (u16, &'static str, F);
type OnButton = unsafe extern "C" fn();
type OnDial = unsafe extern "C" fn(u8);

unsafe extern "C" fn nothing() {}
unsafe extern "C" fn nothing_for_dial(_: u8) {}

const BUTTON_ACTIONS: [Action<OnButton>; 12] = [
    (10, "None", nothing),
    (0, "Show or hide OSD", ffi::osd_toggle),
    (1, "Main menu", ffi::app_switch_to_menu),
    (2, "Start or stop recording", ffi::dvr_toggle),
    (3, "Center head tracker", ffi::ht_set_center_position),
    (4, "Calibrate head tracker", ffi::ht_calibrate),
    (5, "Go Sleep!", ffi::go_sleep),
    (6, "Change fan speed", ffi::step_topfan),
    (7, "Star DVR", ffi::dvr_star),
    (8, "Toggle source", ffi::source_toggle),
    (9, "Cycle source", ffi::source_cycle),
    (11, "Send VTX", ffi::elrs_send_vtx),
];

const DIAL_ACTIONS: [Action<OnDial>; 4] = [
    (3, "None", nothing_for_dial),
    (0, "Change channel", ffi::tune_channel),
    (1, "Change fan speed", ffi::change_topfan),
    (2, "Panel Brightness", super::image_overlay::change_oled_brightness),
];

/// The action with this number, or the first one, which does nothing.
fn position<F>(actions: &[Action<F>], number: u16) -> usize {
    actions.iter().position(|action| action.0 == number).unwrap_or(0)
}

fn names<F>(actions: &[Action<F>]) -> Vec<String> {
    actions.iter().map(|action| tr(action.1).to_owned()).collect()
}

/// The numbers of the buttons, in the order of the rows after the dial.
fn buttons() -> [u16; 5] {
    [
        setting!(inputs.left_click),
        setting!(inputs.left_press),
        setting!(inputs.right_click),
        setting!(inputs.right_press),
        setting!(inputs.right_double_click),
    ]
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Input"));
    let note =
        widgets::note(content, &format!("{}.", tr("These work while you watch video. The menu has its own controls")));
    ROWS.create(content, BACK_ROW + 1, widgets::space(note));

    let labels = [
        "Turn the dial",
        "Left button",
        "Hold left button",
        "Right button",
        "Hold right button",
        "Double right button",
    ];
    for (row, (action, label)) in ACTIONS.iter().zip(labels).enumerate() {
        action.create(&ROWS, tr(label), row);
        if row == DIAL_ROW {
            action.set_options(names(&DIAL_ACTIONS));
            action.select(position(&DIAL_ACTIONS, setting!(inputs.roller)));
        } else {
            action.set_options(names(&BUTTON_ACTIONS));
            action.select(position(&BUTTON_ACTIONS, buttons()[row - 1]));
        }
    }
    ROWS.back(BACK_ROW);

    use_settings();
    page
}

/// Tell the buttons and the dial what to do.
fn use_settings() {
    let dial = DIAL_ACTIONS[position(&DIAL_ACTIONS, setting!(inputs.roller))].2;
    let buttons = buttons().map(|number| Some(BUTTON_ACTIONS[position(&BUTTON_ACTIONS, number)].2));
    // SAFETY: one pointer each, which the thread for the buttons reads.
    unsafe {
        ffi::roller_callback = Some(dial);
        ffi::btn_click_callback = buttons[0];
        ffi::btn_press_callback = buttons[1];
        ffi::rbtn_click_callback = buttons[2];
        ffi::rbtn_press_callback = buttons[3];
        ffi::rbtn_double_click_callback = buttons[4];
    }
}

/// Without a change.
fn cancel() -> bool {
    let Some(row) = OPEN.get() else { return false };
    ACTIONS[row].cancel();
    OPEN.set(None);
    app::select_row();
    true
}

fn leave() {
    cancel();
}

fn turn(key: u8) {
    if let Some(row) = OPEN.get() {
        ACTIONS[row].turn(key);
    }
}

/// Save what is selected.
fn accept(row: usize) {
    ACTIONS[row].accept();
    let selected = ACTIONS[row].selected();
    if row == DIAL_ROW {
        save_setting!(inputs.roller = DIAL_ACTIONS[selected].0);
    } else {
        let number = BUTTON_ACTIONS[selected].0;
        match row {
            1 => save_setting!(inputs.left_click = number),
            2 => save_setting!(inputs.left_press = number),
            3 => save_setting!(inputs.right_click = number),
            4 => save_setting!(inputs.right_press = number),
            _ => save_setting!(inputs.right_double_click = number),
        }
    }
    use_settings();
    OPEN.set(None);
    app::select_row();
}

fn click(row: usize) {
    if let Some(row) = OPEN.get() {
        accept(row);
    } else if row < BACK_ROW {
        ACTIONS[row].open();
        OPEN.set(Some(row));
        app::change_value();
    }
}
