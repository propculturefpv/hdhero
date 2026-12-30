//! The bar above the menu: SD card, source, backpack, Wi-Fi and battery.

use std::ffi::{c_char, c_int, CStr};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::app::{self, setting};
use super::look::{self, px};
use super::source::{analog_channel, tagged_channel};
use super::{widgets, wifi};
use crate::ffi::{self, lv_color_t};
use crate::language::tr;
use crate::lvgl::{rgb, Object};
use crate::shared::Shared;

#[derive(Clone, Copy)]
struct Parts {
    card: Object,
    source: Object,
    /// These two are not there without the features.
    backpack: Object,
    wifi: Object,
    battery: Object,
}
static PARTS: Shared<Parts> = Shared::new(Parts {
    card: Object::NONE,
    source: Object::NONE,
    backpack: Object::NONE,
    wifi: Object::NONE,
    battery: Object::NONE,
});

/// While it looks for HDZero and analog, which takes seconds.
static IS_DETECTING: AtomicBool = AtomicBool::new(false);

fn has_all_features() -> bool {
    setting!(has_all_features)
}

/// What is being watched, and on which channel.
pub fn source_text() -> String {
    let is_auto = !cfg!(feature = "goggle") && setting!(source.auto_protocol_detect);
    match app::source() {
        ffi::SOURCE_HDZERO if is_auto => tagged_channel(false),
        ffi::SOURCE_HDZERO => {
            let channel = (setting!(scan.channel) & 0x7f) as u8;
            let band = setting!(source.hdzero_band) as u8;
            // SAFETY: LVGL's mutex is held, which also protects the text.
            let channel = unsafe { CStr::from_ptr(ffi::channel2str(1, band, channel)) }.to_string_lossy();
            format!("HDZero {channel}")
        }
        ffi::SOURCE_HDMI_IN => format!("HDMI {}", tr("In")),
        ffi::SOURCE_AV_IN => format!("AV {}", tr("In")),
        _ if cfg!(feature = "goggle") => tr("Analog").to_owned(),
        _ if is_auto => tagged_channel(true),
        _ => format!("{} {}", tr("Analog"), analog_channel()),
    }
}

/// On the card, or nothing without a card.
pub fn free_space() -> String {
    // SAFETY: plain values, and functions that any thread may call.
    unsafe {
        if !(&raw const ffi::g_sdcard_enable).read_volatile() {
            return String::new();
        }
        if ffi::sdcard_is_full() {
            return format!("{} {}", tr("SD Card"), tr("full"));
        }
        let free = f64::from(ffi::sdcard_free_size()) / 1024.0;
        // The other languages have a word for this one already.
        let word = Some(tr("available")).filter(|&word| word != "available").unwrap_or("free");
        format!("{free:.*} GB {word}", usize::from(free < 10.0))
    }
}

/// Of the battery.
pub fn voltage() -> String {
    // SAFETY: LVGL's mutex is held. The buffer is large enough.
    text_from(|buffer, _| unsafe { ffi::battery_get_voltage_str(buffer) })
}

pub fn show_detecting(on: bool) {
    IS_DETECTING.store(on, Relaxed);
    let text = if on { format!("{}...", tr("Detecting")) } else { source_text() };
    PARTS.get().source.set_text(&text);
}

#[no_mangle]
extern "C" fn statusbar_init() -> c_int {
    let bar = Object::screen().area();
    bar.set_position(look::MARGIN, look::STATUS_Y);
    bar.set_size(look::WIDTH, px(40));
    // LVGL keeps the same space between all of them.
    bar.set_flex_flow(ffi::LV_FLEX_FLOW_ROW);
    bar.set_flex_align(ffi::LV_FLEX_ALIGN_SPACE_BETWEEN, ffi::LV_FLEX_ALIGN_CENTER, ffi::LV_FLEX_ALIGN_CENTER);

    let name = CStr::from_bytes_with_nul(ffi::PRODUCT_NAME).unwrap_or_default();
    widgets::text(bar, name, look::small_bold(), look::WHITE);
    let text = |text: &str| widgets::text(bar, text, look::small(), LIGHT);
    let off = tr("Off");
    let mut parts = PARTS.get();
    parts.source = text(&source_text());
    parts.card = text(tr("Detecting"));
    if has_all_features() {
        parts.backpack = text(&format!("ELRS {off}"));
        parts.wifi = text(&format!("WiFi {off}"));
    }
    parts.battery = widgets::text(bar, " ", look::small_bold(), look::WHITE);
    PARTS.set(parts);
    0
}

/// A text that a function of the C side writes into a buffer.
fn text_from(write: impl FnOnce(*mut c_char, c_int)) -> String {
    let mut buffer = [0u8; 128];
    write(buffer.as_mut_ptr().cast(), buffer.len() as _);
    CStr::from_bytes_until_nul(&buffer).unwrap_or_default().to_string_lossy().into_owned()
}

/// About ten times a second while the menu is open.
#[no_mangle]
extern "C" fn statubar_update() {
    show_battery();
    show_source_if_changed();
    show_card();
    if has_all_features() {
        let parts = PARTS.get();
        let state = if setting!(elrs.enable) { "On" } else { "Off" };
        parts.backpack.say(&format!("ELRS {}", tr(state)));
        parts.wifi.say(&wifi::state());
    }
}

/// What the text was made of.
type Shown = (i32, u8, ffi::source_t, ffi::setting_sources_hdzero_band_t, bool);

fn show_source_if_changed() {
    static SHOWN: Shared<Shown> =
        Shared::new((0, 0, ffi::SOURCE_HDZERO, ffi::SETTING_SOURCES_HDZERO_BAND_RACEBAND, false));
    let now = (
        setting!(scan.channel),
        setting!(source.analog_channel),
        app::source(),
        setting!(source.hdzero_band),
        setting!(source.auto_protocol_detect),
    );
    if now != SHOWN.get() && !IS_DETECTING.load(Relaxed) {
        PARTS.get().source.set_text(&source_text());
    }
    SHOWN.set(now);
}

fn show_card() {
    let label = PARTS.get().card;
    // SAFETY, for all of this: plain values, and functions that any thread may call.
    let (is_repairing, is_starting, is_there, is_full) = unsafe {
        (
            ffi::page_storage_is_sd_repair_active(),
            (&raw const ffi::g_bootup_sdcard_state).cast::<c_int>().read_volatile() != -1,
            (&raw const ffi::g_sdcard_enable).read_volatile(),
            ffi::sdcard_is_full(),
        )
    };
    if is_repairing {
        label.say(tr("Integrity check"));
    } else if is_starting {
        // It says that it looks for the card.
    } else if !is_there {
        label.say(tr(if unsafe { ffi::sdcard_inserted() } { "Unsupported" } else { "No SD Card" }));
    } else {
        let space = free_space();
        label.say(&if is_full { space } else { format!("SD {space}") });
    }
    label.set_text_color(if is_there && is_full && !is_repairing { look::BAD } else { LIGHT });
}

/// A little lighter than on the pages, as in the design.
const LIGHT: lv_color_t = rgb(0xd0, 0xd0, 0xd0);

/// What the warning about an empty battery has done so far.
#[derive(Clone, Copy)]
struct Warning {
    /// Updates since the last beep.
    updates: u8,
    /// Since when the battery is low, and the last beep of the two slower
    /// stages, all in ms. 0: not yet.
    since: u32,
    slow_beep: u32,
    rapid_beep: u32,
}
static WARNING: Shared<Warning> = Shared::new(Warning { updates: 0, since: 0, slow_beep: 0, rapid_beep: 0 });

fn beep() {
    // SAFETY: any thread may call it.
    unsafe { ffi::beep_dur(ffi::BEEP_SHORT as _) };
}

/// Beep once in so many updates.
fn beep_every(updates: u8) {
    WARNING.update(|warning| {
        if warning.updates >= updates {
            beep();
            warning.updates = 0;
        } else {
            warning.updates += 1;
        }
    });
}

/// The voltage. If it is low and the pilot wants to see that, red and with a word.
fn show_voltage(is_red: bool, has_word: bool) {
    let label = PARTS.get().battery;
    label.say(&if has_word { format!("{} {}", voltage(), tr("low")) } else { voltage() });
    label.set_text_color(if is_red { look::BAD } else { look::WHITE });
}

fn show_battery() {
    // SAFETY, for all of this: LVGL's mutex is held.
    let (is_low, may_beep) = unsafe { (ffi::battery_is_low(), ffi::battery_alert_active()) };
    let kind = setting!(power.warning_type);
    if kind == ffi::SETTING_POWER_WARNING_TYPE_GRADUAL {
        warn_gradually(may_beep);
        return;
    }
    let is_colored = kind == ffi::SETTING_POWER_WARNING_TYPE_VISUAL || kind == ffi::SETTING_POWER_WARNING_TYPE_BOTH;
    let beeps = kind == ffi::SETTING_POWER_WARNING_TYPE_BEEP || kind == ffi::SETTING_POWER_WARNING_TYPE_BOTH;
    if is_low && beeps && may_beep {
        beep_every(20);
    }
    show_voltage(is_colored && is_low, is_low);
}

/// The emptier the battery, the clearer the warning.
fn warn_gradually(may_beep: bool) {
    // SAFETY, for all of this: as above.
    let (level, now) = unsafe { (ffi::battery_warn_level(), ffi::lv_tick_get()) };
    // The word blinks, and in the end all of it.
    let is_dark = now / 400 % 2 == 1;
    show_voltage(
        level >= ffi::BATTERY_WARN_SLOW,
        level >= ffi::BATTERY_WARN_SUBTLE && !(is_dark && level >= ffi::BATTERY_WARN_RAPID),
    );
    if is_dark && level == ffi::BATTERY_WARN_CRITICAL {
        PARTS.get().battery.set_text_color(look::BLACK);
    }

    let mut warning = WARNING.get();
    if level < ffi::BATTERY_WARN_SLOW {
        warning.since = 0;
    } else if warning.since == 0 {
        warning.since = now;
    }
    if may_beep && level == ffi::BATTERY_WARN_SLOW {
        // The voltage varies. Ignore it if it was low only for a moment.
        let is_sure = warning.since != 0 && now.wrapping_sub(warning.since) >= 3000;
        if is_sure && now.wrapping_sub(warning.slow_beep) >= 20_000 {
            beep();
            warning.slow_beep = now;
        }
    } else if may_beep && level == ffi::BATTERY_WARN_RAPID && now.wrapping_sub(warning.rapid_beep) >= 1000 {
        beep();
        warning.rapid_beep = now;
    }
    WARNING.set(warning);
    if may_beep && level == ffi::BATTERY_WARN_CRITICAL {
        beep_every(10);
    }
}
