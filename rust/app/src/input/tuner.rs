//! Changing the channel with the dial, in flight. Turning shows where it would go
//! to, and a click goes there. After three seconds without one, nothing happens.
//!
//! The mutex of LVGL is held, except in the timer, so these are plain variables.

use std::ffi::c_int;

use crate::ffi::{self, g_setting, g_source_info};
use crate::settings::save;
use crate::shared::Shared;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Idle,
    /// Turned before. The channel that was chosen is the one in use.
    Ready,
    Tuning,
}

/// In rounds of the thread that watches the signals, ten a second.
const TIMEOUT: u16 = 30;

static STATE: Shared<State> = Shared::new(State::Idle);
/// Rounds until the choice is forgotten.
static LEFT: Shared<u16> = Shared::new(0);
/// The one that the dial is at. It counts from 1, over both bands of HDZero.
static CHOICE: Shared<u8> = Shared::new(0);

const RACE_BAND: u8 = ffi::BASE_CH_NUM as u8;
const HDZERO_CHANNELS: u8 = RACE_BAND + 8;

const UP: u32 = ffi::DIAL_KEY_UP;
const DOWN: u32 = ffi::DIAL_KEY_DOWN;
const CLICK: u32 = ffi::DIAL_KEY_CLICK;
const PRESS: u32 = ffi::DIAL_KEY_PRESS;

/// What the channel in the OSD stands for, if it is not the one in use.
#[derive(Clone, Copy)]
enum Kind {
    Plain = 0,
    #[cfg_attr(feature = "goggle", allow(dead_code))]
    HdZero = 1,
    #[cfg_attr(feature = "goggle", allow(dead_code))]
    Analog = 2,
    #[cfg_attr(feature = "goggle", allow(dead_code))]
    Dual = 3,
}

/// Shows the channel that a click would go to. It counts from 1.
fn preview(channel: u8, kind: Kind, band: Option<u8>) {
    // SAFETY: plain numbers.
    unsafe {
        ffi::channel_osd_mode = 0x80 | channel;
        ffi::channel_osd_preview_proto = kind as u8;
        ffi::channel_osd_preview_band = band.unwrap_or(0xff);
    }
}

/// Shows the channel in use, for some rounds.
fn show_channel(rounds: u32) {
    // SAFETY: plain numbers.
    unsafe {
        ffi::channel_osd_mode = rounds as u8;
        ffi::channel_osd_preview_proto = Kind::Plain as u8;
        ffi::channel_osd_preview_band = 0xff;
    }
}

pub fn is_choosing() -> bool {
    LEFT.get() != 0
}

pub fn is_tuning() -> bool {
    STATE.get() == State::Tuning
}

#[no_mangle]
extern "C" fn exit_tune_channel() {
    STATE.set(State::Idle);
    LEFT.set(0);
    show_channel(0);
    #[cfg(not(feature = "goggle"))]
    detect::forget();
}

fn start_waiting() {
    LEFT.set(TIMEOUT);
    STATE.set(State::Tuning);
}

fn finish() {
    LEFT.set(0);
    STATE.set(State::Ready);
    show_channel(ffi::CHANNEL_SHOWTIME);
}

/// Tells the video transmitter about the channel. A press always does; a click
/// only if the pilot wants that.
fn send(key: u32) {
    let is_deliberate = key == PRESS;
    // SAFETY: a plain number, and functions for any thread.
    unsafe {
        if (is_deliberate || g_setting.elrs.auto_send_vtx) && ffi::msp_channel_update() {
            ffi::vtx_sent_osd_show(is_deliberate);
        }
    }
}

/// Whether the source is one with channels.
pub fn is_tunable() -> bool {
    // SAFETY: plain numbers.
    unsafe {
        g_source_info.source == ffi::SOURCE_HDZERO
            || cfg!(not(feature = "goggle")) && g_source_info.source == ffi::SOURCE_AV_MODULE
    }
}

fn is_dual() -> bool {
    // SAFETY: a plain number.
    cfg!(not(feature = "goggle")) && unsafe { g_setting.source.auto_protocol_detect }
}

/// The module in the bay has controls of its own. "Dual" does not use it.
fn is_module_in_use() -> bool {
    // SAFETY: plain numbers.
    unsafe {
        cfg!(feature = "goggle2")
            && g_source_info.source == ffi::SOURCE_AV_MODULE
            && g_setting.source.analog_module == ffi::SETTING_SOURCES_ANALOG_MODULE_EXTERNAL
            && !is_dual()
    }
}

/// Call it with the mutex of LVGL held.
#[no_mangle]
extern "C" fn tune_channel(key: u8) {
    unsafe extern "C" fn go_on(key: usize) {
        tune_channel(key as u8);
    }
    // SAFETY: plain numbers, and a function that fits.
    unsafe {
        if g_setting.ease.no_dial != 0 || ffi::osd_is_detecting() || !is_tunable() || is_module_in_use() {
            return;
        }
        let key = u32::from(key);
        let may_switch = is_tuning() && matches!(key, CLICK | PRESS) || g_setting.source.auto_protocol_detect;
        if may_switch && ffi::dvr_defer_transition(Some(go_on), key as usize) {
            return;
        }
        #[cfg(not(feature = "goggle"))]
        if is_dual() {
            return detect::tune(key);
        }
        tune(key);
    }
}

fn is_hdzero() -> bool {
    // SAFETY: a plain number.
    unsafe { g_source_info.source == ffi::SOURCE_HDZERO }
}

/// The channel in use, counted like the choice.
fn current() -> u8 {
    // SAFETY: plain numbers.
    unsafe {
        if !is_hdzero() {
            return g_setting.source.analog_channel;
        }
        let channel = (g_setting.scan.channel as u8).max(1);
        if g_setting.source.hdzero_band == ffi::LOW_BAND {
            RACE_BAND + channel
        } else {
            channel
        }
    }
}

/// Band and channel. The channel counts from 1.
fn split(choice: u8) -> (u8, u8) {
    match choice.clamp(1, HDZERO_CHANNELS) {
        channel @ 1..=RACE_BAND => (0, channel),
        channel => (1, channel - RACE_BAND),
    }
}

/// With one kind of video, HDZero or analog.
fn tune(key: u32) {
    if STATE.get() == State::Idle {
        // SAFETY: a plain number.
        unsafe { ffi::channel_osd_mode = 0 };
        STATE.set(State::Ready);
    }
    if !is_tuning() {
        if !matches!(key, UP | DOWN) {
            return;
        }
        start_waiting();
        CHOICE.set(current());
    }

    let count = if is_hdzero() { HDZERO_CHANNELS } else { ffi::ANALOG_CHANNEL_NUM as u8 };
    let choice = CHOICE.get();
    match key {
        UP if choice == count => CHOICE.set(1),
        UP => CHOICE.set(choice.wrapping_add(1)),
        DOWN if choice == 1 => CHOICE.set(count),
        DOWN => CHOICE.set(choice.wrapping_sub(1)),
        CLICK | PRESS => {
            confirm(choice, key);
            return finish();
        }
        _ => {}
    }
    if is_hdzero() {
        let (band, channel) = split(CHOICE.get());
        preview(channel, Kind::Plain, Some(band));
    } else {
        preview(CHOICE.get(), Kind::Plain, None);
    }
    LEFT.set(TIMEOUT);
}

fn confirm(choice: u8, key: u32) {
    // SAFETY: plain numbers, and the mutex is held.
    unsafe {
        let has_changed = if is_hdzero() {
            let (band, channel) = split(choice);
            let has_changed =
                g_setting.scan.channel != channel.into() || g_setting.source.hdzero_band != u32::from(band);
            if has_changed {
                g_setting.source.hdzero_band = band.into();
                save(c"source", c"hdzero_band", band.into());
                g_setting.scan.channel = channel.into();
                save(c"scan", c"channel", channel.into());
                // If this one needs the other bandwidth, `scan` finds out.
                ffi::hdzero_switch_channel(c_int::from(channel) - 1);
            }
            has_changed
        } else {
            let has_changed = g_setting.source.analog_channel != choice;
            if has_changed {
                g_setting.source.analog_channel = choice;
                save(c"source", c"analog_channel", choice.into());
                ffi::rtc6715.set_ch.map(|tune| tune(c_int::from(choice) - 1));
            }
            has_changed
        };
        // A press on the channel in use sends it again.
        if has_changed || key == PRESS {
            send(key);
        }
    }
}

#[no_mangle]
extern "C" fn tune_channel_confirm() {
    if is_tunable() {
        // SAFETY: the caller holds the mutex of LVGL.
        unsafe { ffi::tune_channel(CLICK as u8) };
    }
}

/// Called ten times a second in video.
#[no_mangle]
extern "C" fn tune_channel_timer() {
    // SAFETY: plain numbers.
    unsafe {
        ffi::channel_osd_sent = ffi::channel_osd_sent.saturating_sub(1);
        if !is_tuning() {
            ffi::channel_osd_mode = ffi::channel_osd_mode.saturating_sub(1);
            return;
        }
        match LEFT.get() {
            0 => return,
            1 => {
                STATE.set(State::Ready);
                ffi::channel_osd_mode = ffi::CHANNEL_SHOWTIME as u8;
            }
            _ => {}
        }
        LEFT.update(|left| *left -= 1);
    }
}

/// Auto Detect: the dial goes through the channels of both kinds, and a click
/// looks which of them has a signal.
#[cfg(not(feature = "goggle"))]
mod detect {
    use super::*;
    use crate::ffi::scan_freq_entry_t;

    /// The band in this order is the one of the radio: A, B, E, F, R, L.
    const COUNT: usize = ffi::SCAN_BAND_ORDER_COUNT as usize;
    static INDEX: Shared<Option<usize>> = Shared::new(None);

    pub fn forget() {
        INDEX.set(None);
    }

    fn entry(index: usize) -> Option<&'static scan_freq_entry_t> {
        // SAFETY: NULL or a row of a constant table.
        unsafe { ffi::scan_band_order_entry(index as c_int).as_ref() }
    }

    /// The channel in use.
    fn current() -> usize {
        // SAFETY: plain numbers.
        unsafe {
            if is_hdzero() {
                let channel = (g_setting.scan.channel - 1 & 0x7f) as i32;
                let is_it = |entry: &scan_freq_entry_t| {
                    g_setting.source.hdzero_band as i32 == entry.hdz_band.into() && channel == entry.hdz_channel.into()
                };
                (0..COUNT).find(|&index| entry(index).is_some_and(is_it)).unwrap_or(0)
            } else {
                let index = usize::from(g_setting.source.analog_channel.wrapping_sub(1) & 0x7f);
                if index < COUNT {
                    index
                } else {
                    0
                }
            }
        }
    }

    pub fn tune(key: u32) {
        let index = INDEX.get().unwrap_or_else(current);
        INDEX.set(Some(index));
        let index = match key {
            UP => (index + 1) % COUNT,
            DOWN => (index + COUNT - 1) % COUNT,
            CLICK | PRESS => {
                if let Some(entry) = entry(index) {
                    confirm(entry, index, key);
                }
                return;
            }
            _ => return,
        };
        INDEX.set(Some(index));
        if let Some(entry) = entry(index) {
            show(entry, index);
            start_waiting();
        }
    }

    fn show(entry: &scan_freq_entry_t, index: usize) {
        let analog = entry.analog().map(|_| index as u8 + 1);
        // F8 and R7 share a frequency and its row, which is about R7. At the place
        // of F8 only the analog channel has the right name.
        let is_alias = index < 40 && usize::try_from(entry.analog_channel) != Ok(index);
        let hdzero = entry.hdzero().filter(|_| !is_alias).map(|(band, channel)| (Some(band), channel + 1));
        match (hdzero, analog) {
            (Some((band, channel)), Some(_)) => preview(channel, Kind::Dual, band),
            (Some((band, channel)), None) => preview(channel, Kind::HdZero, band),
            (None, Some(channel)) => preview(channel, Kind::Analog, None),
            (None, None) => show_channel(0),
        }
    }

    fn confirm(entry: &scan_freq_entry_t, index: usize, key: u32) {
        // SAFETY: the mutex is held.
        unsafe { ffi::osd_detecting_show(true) };
        let is_analog = match (entry.hdzero(), entry.analog()) {
            // Only one kind is possible, so the pilot knows that it is there.
            (_, None) => false,
            (None, _) => true,
            // SAFETY: a row of the table.
            _ => match unsafe { ffi::scan_probe_both(entry) }.protocol {
                ffi::PROTOCOL_NONE => !is_hdzero(),
                protocol => protocol == ffi::PROTOCOL_ANALOG,
            },
        };
        if is_analog {
            go_to_analog(index as u8 + 1);
        } else if let Some((band, channel)) = entry.hdzero() {
            go_to_hdzero(band, channel + 1);
        }
        send(key);
        finish();
        // SAFETY: the mutex is held.
        unsafe { ffi::osd_detecting_show(false) };
    }

    fn show_video(source: ffi::source_t) {
        // SAFETY: the mutex is held.
        unsafe {
            ffi::app_state_push(ffi::APP_STATE_VIDEO);
            g_source_info.source = source;
            ffi::dvr_select_audio_source(g_setting.record.audio_source as u8);
            ffi::dvr_enable_line_out(true);
        }
    }

    fn go_to_hdzero(band: u8, channel: u8) {
        // SAFETY: plain numbers, and the mutex is held.
        unsafe {
            let mut has_changed = false;
            if g_setting.source.hdzero_band != u32::from(band) {
                g_setting.source.hdzero_band = band.into();
                save(c"source", c"hdzero_band", band.into());
                has_changed = true;
            }
            if g_setting.scan.channel != channel.into() {
                g_setting.scan.channel = channel.into();
                save(c"scan", c"channel", channel.into());
                has_changed = true;
            }
            if !is_hdzero() {
                ffi::app_switch_to_hdzero(true);
                show_video(ffi::SOURCE_HDZERO);
            } else if has_changed {
                // The signal may have been found with the other bandwidth.
                ffi::HDZero_open(ffi::hdzero_effective_bw().into());
                ffi::hdzero_switch_channel(c_int::from(channel) - 1);
            }
        }
    }

    fn go_to_analog(channel: u8) {
        // SAFETY: plain numbers, and the mutex is held.
        unsafe {
            let has_changed = g_setting.source.analog_channel != channel;
            if has_changed {
                g_setting.source.analog_channel = channel;
                save(c"source", c"analog_channel", channel.into());
            }
            if is_hdzero() {
                ffi::app_switch_to_analog(false);
                show_video(ffi::SOURCE_AV_MODULE);
            } else if has_changed {
                ffi::rtc6715.set_ch.map(|tune| tune(c_int::from(channel) - 1));
            }
        }
    }
}
