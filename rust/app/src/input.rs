//! What the dial and the buttons do. The goggles or the emulator tell which one
//! was used.

use std::ffi::c_int;

use crate::ffi::{self, g_app_state, g_init_done, g_setting};
use crate::log::info;
use crate::lvgl::Lock;
use crate::shared::Shared;
use crate::startup_screen;

mod tuner;

type Action = Option<unsafe extern "C" fn()>;

/// These six can be chosen in the menu.
#[no_mangle]
static btn_click_callback: Shared<Action> = Shared::new(Some(ffi::osd_toggle));
#[no_mangle]
static btn_press_callback: Shared<Action> = Shared::new(Some(ffi::app_switch_to_menu));
#[no_mangle]
static rbtn_click_callback: Shared<Action> = Shared::new(Some(ffi::dvr_toggle));
#[no_mangle]
static rbtn_press_callback: Shared<Action> = Shared::new(Some(ffi::step_topfan));
#[no_mangle]
static rbtn_double_click_callback: Shared<Action> = Shared::new(Some(ffi::ht_set_center_position));
#[no_mangle]
static roller_callback: Shared<Option<unsafe extern "C" fn(u8)>> = Shared::new(Some(ffi::tune_channel));

/// Whether the right button is held down.
#[no_mangle]
static btn_value: Shared<c_int> = Shared::new(0);
/// For pilots who cannot turn the dial: the right button turns it. The driver
/// repeats the last turn while the button is held.
#[no_mangle]
static scroll_sim_mode: Shared<bool> = Shared::new(false);
#[no_mangle]
static scroll_sim_mode_pending: Shared<bool> = Shared::new(false);
#[no_mangle]
static scroll_sim_mode_repeat: Shared<c_int> = Shared::new(ffi::SCROLL_REPEAT_NONE as c_int);

fn run(action: &Shared<Action>) {
    if let Some(action) = action.get() {
        // SAFETY: C stores only functions without arguments. The mutex is held.
        unsafe { action() };
    }
}

fn state() -> ffi::app_state_t {
    // SAFETY: a plain number.
    unsafe { g_app_state }
}

fn is_scanning() -> bool {
    // SAFETY: a plain number.
    unsafe { ffi::g_scanning }
}

/// 1 after the start, and less before.
fn progress_of_start() -> c_int {
    // SAFETY: atomic in C.
    unsafe { g_init_done }
}

/// Whether nobody should notice the input: the recorder is busy, or a notice about
/// the firmware takes it.
fn is_taken(key: ffi::fw_notice_key_t) -> bool {
    startup_screen::leave();
    // SAFETY: the input thread is the one that calls them.
    unsafe { ffi::dvr_input_blocked() || ffi::fw_notice_popup_active() && ffi::fw_notice_handle_key(key) }
}

fn beep() {
    // SAFETY: any thread may call it.
    unsafe { ffi::beep_dur(ffi::BEEP_SHORT as c_int) };
}

/// Call it with the mutex of LVGL held.
fn leave_menu() {
    // SAFETY: the mutex is held.
    unsafe {
        ffi::g_autoscan_exit = true;
        ffi::app_exit_menu();
        ffi::app_state_push(ffi::APP_STATE_VIDEO);
    }
}

/// A long press of the left button.
#[no_mangle]
extern "C" fn btn_press() {
    unsafe extern "C" fn go_on(_: usize) {
        if state() == ffi::APP_STATE_MAINMENU && !is_scanning() {
            leave_menu();
        }
    }
    if is_taken(ffi::FW_NOTICE_KEY_BACK) {
        return;
    }
    info!("left button held in state {}", state());
    if is_scanning() || progress_of_start() != 1 || state() == ffi::APP_STATE_USER_INPUT_DISABLED {
        return;
    }
    // SAFETY: the function fits.
    if state() == ffi::APP_STATE_MAINMENU && unsafe { ffi::dvr_defer_transition(Some(go_on), 0) } {
        return;
    }

    let _lock = Lock::new();
    // SAFETY: the mutex is held.
    unsafe {
        ffi::g_autoscan_exit = true;
        match state() {
            ffi::APP_STATE_MAINMENU => leave_menu(),
            ffi::APP_STATE_VIDEO | ffi::APP_STATE_IMS => {
                if tuner::is_choosing() && tuner::is_tunable() {
                    ffi::tune_channel(ffi::DIAL_KEY_PRESS as u8);
                } else {
                    run(&btn_press_callback);
                }
            }
            ffi::APP_STATE_OSD_ELEMENT_PREV => {
                ffi::ui_osd_element_pos_cancel_and_hide();
                ffi::app_switch_to_menu();
            }
            ffi::APP_STATE_PLAYBACK => ffi::pb_key(ffi::DIAL_KEY_PRESS as u8),
            ffi::APP_STATE_SLEEP => ffi::wake_up(),
            // The page may have a use for it.
            _ if ffi::submenu_back() => {}
            _ => {
                ffi::app_state_push(ffi::APP_STATE_MAINMENU);
                ffi::main_menu_show(true);
            }
        }
    }
}

/// A click of the left button, or of the dial.
#[no_mangle]
extern "C" fn btn_click() {
    const CLICK: u32 = ffi::DIAL_KEY_CLICK;
    if is_taken(ffi::FW_NOTICE_KEY_CLICK) {
        return;
    }
    info!("click in state {}", state());
    if progress_of_start() != 1 {
        return;
    }
    // SAFETY: the mutex is held where LVGL is used.
    unsafe {
        match state() {
            ffi::APP_STATE_USER_INPUT_DISABLED => {}
            ffi::APP_STATE_VIDEO => {
                let _lock = Lock::new();
                if tuner::is_tuning() {
                    ffi::tune_channel_confirm();
                } else if !ffi::battery_alert_ack() {
                    // The first click silences a battery warning.
                    run(&btn_click_callback);
                }
            }
            ffi::APP_STATE_IMS => {
                let _lock = Lock::new();
                if ffi::ims_key(CLICK as u8) != 0 {
                    ffi::app_switch_to_menu();
                }
            }
            ffi::APP_STATE_OSD_ELEMENT_PREV => {
                let _lock = Lock::new();
                if ffi::ui_osd_element_pos_handle_input(CLICK as c_int) != 0 {
                    ffi::app_switch_to_menu();
                }
            }
            _ if !ffi::main_menu_is_shown() || is_scanning() => {}
            _ => {
                let _lock = Lock::new();
                ffi::autoscan_exit();
                match state() {
                    ffi::APP_STATE_MAINMENU => {
                        ffi::app_state_push(ffi::APP_STATE_SUBMENU);
                        ffi::submenu_enter();
                    }
                    ffi::APP_STATE_SUBMENU
                    | ffi::APP_STATE_PLAYBACK
                    | ffi::APP_STATE_SUBMENU_ITEM_FOCUSED
                    | ffi::APP_STATE_WIFI => ffi::submenu_click(),
                    ffi::APP_STATE_SLEEP => ffi::wake_up(),
                    _ => {}
                }
            }
        }
    }
}

#[no_mangle]
extern "C" fn rbtn_click(click: ffi::right_button_t) {
    // SAFETY: any thread may call it.
    if unsafe { ffi::dvr_input_blocked() } || progress_of_start() != 1 || state() == ffi::APP_STATE_USER_INPUT_DISABLED
    {
        return;
    }
    let is_held = btn_value.get() != 0;
    if scroll_sim_mode.get() {
        return turn_with_button(click, is_held);
    }
    // SAFETY: a plain number.
    if is_held && unsafe { g_setting.ease.no_dial != 0 } {
        scroll_sim_mode.set(true);
        scroll_sim_mode_pending.set(true);
        return beep();
    }

    let _lock = Lock::new();
    // SAFETY: the mutex is held.
    unsafe {
        match (state(), click) {
            (ffi::APP_STATE_SUBMENU | ffi::APP_STATE_SUBMENU_ITEM_FOCUSED | ffi::APP_STATE_WIFI, ffi::RIGHT_CLICK) => {
                ffi::submenu_right_button(true)
            }
            (ffi::APP_STATE_SUBMENU | ffi::APP_STATE_WIFI, ffi::RIGHT_LONG_PRESS) => ffi::submenu_right_button(false),
            // A page of the menu as well, only that it lies over the video.
            (ffi::APP_STATE_IMS, ffi::RIGHT_CLICK) => ffi::app_switch_to_menu(),
            (ffi::APP_STATE_PLAYBACK, ffi::RIGHT_CLICK) => ffi::pb_key(ffi::RIGHT_KEY_CLICK as u8),
            (ffi::APP_STATE_PLAYBACK, ffi::RIGHT_LONG_PRESS) => ffi::pb_key(ffi::RIGHT_KEY_PRESS as u8),
            (ffi::APP_STATE_VIDEO, ffi::RIGHT_CLICK) => run(&rbtn_click_callback),
            (ffi::APP_STATE_VIDEO, ffi::RIGHT_LONG_PRESS) => run(&rbtn_press_callback),
            // While the source changes, clicks wait and then arrive all at once.
            // Two of them look like a double click that the pilot never made.
            (ffi::APP_STATE_VIDEO, ffi::RIGHT_DOUBLE_CLICK) => {
                if !ffi::source_switch_settling() || !changes_source(&rbtn_click_callback) {
                    run(&rbtn_double_click_callback);
                }
            }
            (ffi::APP_STATE_SLEEP, _) => ffi::wake_up(),
            _ => {}
        }
    }
}

fn changes_source(action: &Shared<Action>) -> bool {
    let address = action.get().map(|action| action as usize);
    [ffi::source_cycle as unsafe extern "C" fn(), ffi::source_toggle].map(|f| Some(f as usize)).contains(&address)
}

/// A click turns the dial up, and a double click down. If the button is still held
/// the driver goes on turning.
fn turn_with_button(click: ffi::right_button_t, is_held: bool) {
    let (turn, repeat): (extern "C" fn(), _) = match click {
        ffi::RIGHT_CLICK => (roller_up, ffi::SCROLL_REPEAT_UP),
        ffi::RIGHT_DOUBLE_CLICK => (roller_down, ffi::SCROLL_REPEAT_DOWN),
        ffi::RIGHT_LONG_PRESS if is_held => {
            scroll_sim_mode.set(false);
            scroll_sim_mode_pending.set(true);
            return beep();
        }
        _ => return,
    };
    if scroll_sim_mode_repeat.get() == ffi::SCROLL_REPEAT_NONE as c_int {
        turn();
    }
    scroll_sim_mode_repeat.set(if is_held { repeat } else { ffi::SCROLL_REPEAT_NONE } as c_int);
}

fn turn(key: u32) {
    if is_scanning() || progress_of_start() == 0 || state() == ffi::APP_STATE_USER_INPUT_DISABLED {
        return;
    }
    let _lock = Lock::new();
    // SAFETY: the mutex is held.
    unsafe {
        ffi::autoscan_exit();
        match state() {
            ffi::APP_STATE_MAINMENU => ffi::menu_nav(key as u8),
            ffi::APP_STATE_SUBMENU | ffi::APP_STATE_PLAYBACK | ffi::APP_STATE_WIFI => ffi::submenu_roller(key as u8),
            ffi::APP_STATE_SUBMENU_ITEM_FOCUSED => ffi::submenu_roller_no_selection_change(key as u8),
            ffi::APP_STATE_VIDEO => {
                if let Some(action) = roller_callback.get() {
                    action(key as u8);
                }
            }
            ffi::APP_STATE_IMS => {
                ffi::ims_key(key as u8);
            }
            ffi::APP_STATE_OSD_ELEMENT_PREV => {
                ffi::ui_osd_element_pos_handle_input(key as c_int);
            }
            ffi::APP_STATE_SLEEP => ffi::wake_up(),
            _ => {}
        }
    }
}

#[no_mangle]
extern "C" fn roller_up() {
    if !is_taken(ffi::FW_NOTICE_KEY_UP) {
        turn(ffi::DIAL_KEY_UP);
    }
}

#[no_mangle]
extern "C" fn roller_down() {
    if !is_taken(ffi::FW_NOTICE_KEY_DOWN) {
        turn(ffi::DIAL_KEY_DOWN);
    }
}

#[no_mangle]
extern "C" fn input_device_init() {
    // SAFETY: the driver expects a thread of its own, and uses no argument.
    unsafe { ffi::input_backend_init() };
    std::thread::spawn(|| {
        let _ = unsafe { ffi::input_backend_thread(std::ptr::null_mut()) };
    });
}
