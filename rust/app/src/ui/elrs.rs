//! The ExpressLRS backpack, which can send our channel to the video transmitter.

use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::app::{self, save_setting, setting};
use super::look;
use super::menu::{self, Page, RightButton};
use super::widgets::{self, Choice, Rows};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Object, Timer};
use crate::shared::Shared;
use crate::util::time_s;

const SEND_ROW: usize = 0;
const CONTROL_ROW: usize = 1;
const AUTO_SEND_ROW: usize = 2;
const SENT_ROW: usize = 3;
const SENT_STYLE_ROW: usize = 4;
const POWER_ROW: usize = 5;
const WIFI_ROW: usize = 6;
const BIND_ROW: usize = 7;
const BACK_ROW: usize = 8;

pub static PAGE: Page =
    Page { hint, enter, turn, click, right_button: RightButton::Own(right_button), ..Page::new("ELRS", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

/// Of the backpack: the answer to each command, and the end of the binding.
const STARTED: u8 = b'P';
const BOUND: u8 = b'O';

/// Whether any command for the transmitter may be sent.
static CONTROL: Choice = Choice::new();
/// Also with a click of the dial, not only when it is held.
static AUTO_SEND: Choice = Choice::new();
/// When the video shows that the channel was sent, and how.
static SENT: Choice = Choice::new();
static SENT_STYLE: Choice = Choice::new();
static POWER: Choice = Choice::new();
static IS_BINDING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct Labels {
    /// What each of them does now.
    wifi: Object,
    bind: Object,
    explanation: Object,
}

static LABELS: Shared<Labels> =
    Shared::new(Labels { wifi: Object::NONE, bind: Object::NONE, explanation: Object::NONE });

fn hint() -> &'static str {
    if IS_BINDING.load(Relaxed) {
        "Right button: cancel binding"
    } else {
        "Hold dial: back. Right button: cancel binding"
    }
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, "ELRS");
    // Room for two lines, whatever they say.
    let explanation = widgets::note(content, "\n");
    ROWS.create(content, BACK_ROW + 1, widgets::space(explanation));
    let on_off = [tr("On"), tr("Off")];

    ROWS.text(SEND_ROW, &format!("{} VTX", tr("Send")));
    CONTROL.create(&ROWS, &format!("VTX {}", tr("Control")), &on_off, CONTROL_ROW);
    CONTROL.select(i32::from(!setting!(elrs.vtx_send_enable)));
    AUTO_SEND.create(&ROWS, &format!("{} VTX", tr("Auto Send")), &on_off, AUTO_SEND_ROW);
    AUTO_SEND.select(i32::from(!setting!(elrs.auto_send_vtx)));
    let sent = tr("VTX Sent");
    SENT.create(&ROWS, &format!("{sent} OSD"), &[tr("On"), tr("Long press"), tr("Off")], SENT_ROW);
    SENT.select(setting!(elrs.vtx_sent_osd) as _);
    let styles = [tr("Normal"), tr("Subtle")];
    SENT_STYLE.create(&ROWS, &format!("{sent} {}", tr("Style")), &styles, SENT_STYLE_ROW);
    SENT_STYLE.select(setting!(elrs.vtx_sent_style) as _);
    POWER.create(&ROWS, tr("Backpack"), &on_off, POWER_ROW);
    POWER.select(i32::from(!setting!(elrs.enable)));
    let wifi = ROWS.text_with_value(WIFI_ROW, "WiFi", tr("Click to start"));
    let bind = ROWS.text_with_value(BIND_ROW, tr("Bind"), tr("Click to start"));
    ROWS.back(BACK_ROW);

    LABELS.set(Labels { wifi, bind, explanation });
    explain();
    update_rows();
    page
}

/// What the video will show, and when.
fn explain() {
    let is_subtle = SENT_STYLE.selected() == ffi::SETTING_VTX_SENT_STYLE_SUBTLE as c_int;
    let when = match SENT.selected() as _ {
        ffi::SETTING_VTX_SENT_OSD_DELIBERATE => "Shown only after a dial long press or an explicit Send VTX",
        ffi::SETTING_VTX_SENT_OSD_OFF => "Never shown",
        _ => "Shown after every send",
    };
    let how = if is_subtle {
        "Subtle: label only, dimmer, no background box, and it clears faster"
    } else {
        "Normal: channel and label in bright green on a black box"
    };
    LABELS.get().explanation.set_text(&format!("{}.\n{}.", tr(when), tr(how)));
}

fn is_on() -> bool {
    POWER.selected() == 0
}

fn update_rows() {
    let is_on = is_on();
    let can_send = is_on && setting!(elrs.vtx_send_enable);
    for row in [SEND_ROW, AUTO_SEND_ROW, SENT_ROW, SENT_STYLE_ROW] {
        ROWS.enable(row, can_send);
    }
    for row in [CONTROL_ROW, WIFI_ROW, BIND_ROW] {
        ROWS.enable(row, is_on);
    }
}

fn reset_states() {
    let Labels { wifi, bind, .. } = LABELS.get();
    for state in [wifi, bind] {
        show(state, look::LIGHT, "Click to start");
    }
}

fn turn(_: u8) {
    reset_states();
}

fn enter() {
    reset_states();
    if is_on() {
        request_id();
    } else {
        ROWS.set_current(POWER_ROW);
    }
}

/// Nobody else may use the backpack for so long.
fn reserve(seconds: u32) {
    // SAFETY: a plain number.
    unsafe { (&raw mut ffi::g_elrs_msp_busy_until).write_volatile((time_s() as u32).wrapping_add(seconds)) };
}

fn ask_for_status() {
    // SAFETY: LVGL's mutex is held, and there is nothing to send.
    unsafe { ffi::msp_send_packet(ffi::MSP_GET_BP_STATUS as _, ffi::MSP_PACKET_COMMAND, 0, std::ptr::null_mut()) };
}

/// Ask which transmitter it is bound to, up to 20 times.
fn request_id() {
    reserve(6);
    ask_for_status();
    Timer::repeat(250, 20, |timer| {
        let mut status = [0u8; 7];
        let mut size = status.len() as u16;
        // SAFETY: room for this many bytes.
        if !unsafe { ffi::msp_read_resposne(ffi::MSP_GET_BP_STATUS as _, &mut size, status.as_mut_ptr()) } {
            ask_for_status();
            return;
        }
        timer.delete();
        let [flags, id @ ..] = status;
        if flags & 4 != 0 {
            LABELS.get().bind.set_text(&format!("UID: {}", id.map(|byte| byte.to_string()).join(",")));
        }
    });
}

/// Start something: 'W' for its Wi-Fi, 'B' to bind.
fn start(mode: u8, state: Object) -> bool {
    state.set_text(&format!("{}...", tr("Starting")));
    reserve(if mode == b'W' { 2 } else { 125 });
    let mut mode = mode;
    // SAFETY: one byte.
    unsafe { ffi::msp_send_packet(ffi::MSP_SET_MODE as _, ffi::MSP_PACKET_COMMAND, 1, &mut mode) };
    app::draw();
    let is_started = await_answer(STARTED, 1000) == ffi::AWAIT_SUCCESS;
    if !is_started {
        show(state, look::BAD, "FAILED");
    }
    is_started
}

fn await_answer(answer: u8, milliseconds: u32) -> ffi::mspAwaitResposne_e {
    let mut answer = answer;
    // SAFETY: one byte.
    unsafe { ffi::msp_await_resposne(ffi::MSP_SET_MODE as _, 1, &mut answer, milliseconds) }
}

fn show(state: Object, color: ffi::lv_color_t, text: &str) {
    state.set_text(tr(text));
    state.set_text_color(color);
}

fn click(row: usize) {
    reset_states();
    match row {
        POWER_ROW => {
            let is_on = POWER.select_next() == 0;
            save_setting!(elrs.enable = is_on);
            // SAFETY: LVGL's mutex is held.
            unsafe {
                if is_on {
                    ffi::enable_esp32();
                } else {
                    ffi::disable_esp32();
                }
            }
            update_rows();
        }
        // SAFETY: as above.
        SEND_ROW => unsafe {
            if ffi::msp_channel_update() {
                ffi::vtx_sent_osd_show(true);
            }
        },
        CONTROL_ROW => {
            save_setting!(elrs.vtx_send_enable = CONTROL.select_next() == 0);
            update_rows();
        }
        AUTO_SEND_ROW => save_setting!(elrs.auto_send_vtx = AUTO_SEND.select_next() == 0),
        SENT_ROW => {
            save_setting!(elrs.vtx_sent_osd = SENT.select_next() as _);
            explain();
        }
        SENT_STYLE_ROW => {
            save_setting!(elrs.vtx_sent_style = SENT_STYLE.select_next() as _);
            explain();
        }
        WIFI_ROW => {
            let state = LABELS.get().wifi;
            if start(b'W', state) {
                show(state, look::GOOD, "Success");
            }
        }
        BIND_ROW => bind(),
        _ => {}
    }
}

/// Waits for the transmitter, up to two minutes. The rest of the app goes on.
fn bind() {
    let state = LABELS.get().bind;
    if !start(b'B', state) {
        return;
    }
    state.set_text(&format!("{}...", tr("Binding")));
    IS_BINDING.store(true, Relaxed);
    menu::show_frame();
    app::draw();
    let answer = app::without_lock(|| await_answer(BOUND, 120_000));
    match answer {
        ffi::AWAIT_SUCCESS => {
            show(state, look::GOOD, "Success");
            request_id();
        }
        ffi::AWAIT_TIMEDOUT => show(state, look::WHITE, "Timeout"),
        ffi::AWAIT_FAILED => show(state, look::BAD, "FAILED"),
        _ => {
            show(state, look::WHITE, "Cancelled");
            // Only turning it off ends the binding.
            // SAFETY: LVGL's mutex is held.
            unsafe { ffi::disable_esp32() };
            if setting!(elrs.enable) {
                Timer::once(100, || {
                    if setting!(elrs.enable) {
                        // SAFETY: as above.
                        unsafe { ffi::enable_esp32() };
                    }
                    request_id();
                });
            }
        }
    }
    IS_BINDING.store(false, Relaxed);
}

fn right_button(is_short: bool) {
    if IS_BINDING.load(Relaxed) && is_short {
        // SAFETY: any thread may call it.
        unsafe { ffi::msp_cancel_await() };
    }
}
