//! What the dial and the buttons do during video.

use super::app::{self, save_setting, setting};
use super::look;
use super::menu::Page;
use super::style;
use super::widgets::{self, Dropdown, Rows};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{rgb, Cells, Grid, Object, LAST, MAIN, START};
use crate::shared::Shared;

const DIAL_ROW: usize = 0;
const BACK_ROW: usize = 6;

pub static PAGE: Page = Page { enter, leave, turn, click, ..Page::new("Input", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 130, 106, 106, 106, 80, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 40, 40, LAST] }
} else {
    Grid { columns: &[160, 200, 160, 160, 160, 120, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 80, LAST] }
};

/// One for each control, in the order of the rows.
static DROPDOWNS: Shared<[Object; BACK_ROW]> = Shared::new([Object::NONE; BACK_ROW]);
/// The one that is open, and what was selected in it.
static OPEN: Shared<Option<(usize, u32)>> = Shared::new(None);

/// The number that is saved, the name, and the function.
type Action<F> = (u16, &'static str, F);
type OnButton = unsafe extern "C" fn();
type OnDial = unsafe extern "C" fn(u8);

unsafe extern "C" fn nothing() {}
unsafe extern "C" fn nothing_for_dial(_: u8) {}

const BUTTON_ACTIONS: [Action<OnButton>; 12] = [
    (10, "None", nothing),
    (0, "Toggle OSD", ffi::osd_toggle),
    (1, "Main menu", ffi::app_switch_to_menu),
    (2, "Toggle DVR", ffi::dvr_toggle),
    (3, "Center HT", ffi::ht_set_center_position),
    (4, "Calibrate HT", ffi::ht_calibrate),
    (5, "Go Sleep!", ffi::go_sleep),
    (6, "Toggle fan speed", ffi::step_topfan),
    (7, "Star DVR", ffi::dvr_star),
    (8, "Toggle source", ffi::source_toggle),
    (9, "Cycle source", ffi::source_cycle),
    (11, "Send VTX", ffi::elrs_send_vtx),
];

const DIAL_ACTIONS: [Action<OnDial>; 4] = [
    (3, "None", nothing_for_dial),
    (0, "Switch channel", ffi::tune_channel),
    (1, "Change fan speed", ffi::change_topfan),
    (2, "Panel Brightness", ffi::change_oled_brightness),
];

/// The action with this number, or the first one, which does nothing.
fn position<F>(actions: &[Action<F>], number: u16) -> usize {
    actions.iter().position(|action| action.0 == number).unwrap_or(0)
}

fn names<F>(actions: &[Action<F>]) -> String {
    actions.iter().map(|action| tr(action.1)).collect::<Vec<_>>().join("\n")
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
    let (page, section) = widgets::page(menu, tr("Input"));
    let content = widgets::content(section, &GRID, &ROWS);

    let mut dropdowns = [Object::NONE; BACK_ROW];
    let names = [names(&DIAL_ACTIONS), names(&BUTTON_ACTIONS)];
    let labels = ["Roller", "Left short", "Left long", "Right short", "Right long", "Right double"];
    for (row, (dropdown, label)) in dropdowns.iter_mut().zip(labels).enumerate() {
        widgets::label(content, &format!("{}:", tr(label)), 1, row as _, 1);
        let look = Dropdown {
            columns: Cells(2, 2),
            row: row as _,
            size: (if look::IS_SMALL { 210 } else { 320 }, GRID.rows[row].into()),
            padding_top: 10,
            align: START,
            font: look::text_font(),
        };
        *dropdown = widgets::dropdown(content, &names[usize::from(row != DIAL_ROW)], &look);
        dropdown.select_option(match row {
            DIAL_ROW => position(&DIAL_ACTIONS, setting!(inputs.roller)),
            _ => position(&BUTTON_ACTIONS, buttons()[row - 1]),
        } as _);
    }
    DROPDOWNS.set(dropdowns);
    widgets::back(content, BACK_ROW);

    let video = tr("Settings apply to video mode only");
    let toggle = tr("'Toggle source' will switch between HDZero and Expansion module");
    let note = widgets::note(content, &format!("*{video}\n{toggle}"), BACK_ROW + 1);
    note.align_text(ffi::LV_TEXT_ALIGN_AUTO);
    note.place((START, START), Cells(1, 2), Cells(BACK_ROW as u32 + 1, 1));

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

/// Show which row the dial is on, if any.
fn mark(current: Option<usize>) {
    for (row, dropdown) in DROPDOWNS.get().into_iter().enumerate() {
        let is_current = current == Some(row);
        dropdown.remove_style(&style::DROPDOWN, MAIN);
        if is_current {
            dropdown.add_style(&style::DROPDOWN, MAIN);
        }
        if look::IS_SMALL {
            dropdown.set_border_color(if is_current { look::ACCENT } else { look::DROPDOWN });
        }
    }
}

fn enter() {
    mark(Some(DIAL_ROW));
}

fn leave() {
    if let Some((row, before)) = OPEN.get() {
        DROPDOWNS.get()[row].select_option(before);
        accept(row);
    }
    mark(None);
}

fn turn(key: u8) {
    match OPEN.get() {
        Some((row, _)) => {
            let key = if app::step(key) == 1 { ffi::LV_KEY_UP } else { ffi::LV_KEY_DOWN };
            DROPDOWNS.get()[row].send_key(key as _);
        }
        None => mark(Some(ROWS.current())),
    }
}

/// Save what is selected in the dropdown, and close it.
fn accept(row: usize) {
    let dropdown = DROPDOWNS.get()[row];
    let selected = dropdown.selected_option() as usize;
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
    dropdown.send(ffi::LV_EVENT_RELEASED);
    dropdown.close();
    OPEN.set(None);
    app::select_row();
}

fn click(row: usize) {
    if let Some((row, _)) = OPEN.get() {
        accept(row);
    } else if row < BACK_ROW {
        let dropdown = DROPDOWNS.get()[row];
        dropdown.open();
        let list = dropdown.option_list();
        list.add_style(&style::DROPDOWN, MAIN);
        let selected = ffi::LV_PART_SELECTED | ffi::LV_STATE_CHECKED;
        list.set_text_color_of(rgb(0, 0, 0), selected);
        if look::IS_SMALL {
            list.set_background_of(look::TEXT, selected);
            list.set_background_of(rgb(0, 0, 0), ffi::LV_PART_SCROLLBAR);
        }
        OPEN.set(Some((row, dropdown.selected_option())));
        app::change_value();
    }
}
