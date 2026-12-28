//! The bar above the menu: SD card, source, backpack, Wi-Fi and battery.

use std::ffi::{c_char, c_int, CStr};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::app::{self, setting};
use super::look;
use super::source::{analog_channel, tagged_channel};
use crate::ffi::{self, lv_color_t, lv_img_dsc_t};
use crate::language::tr;
use crate::lvgl::{rgb, Cells, Grid, Object, CENTER, LAST};
use crate::shared::Shared;

extern "C" {
    static img_bat: lv_img_dsc_t;
    static img_esp: lv_img_dsc_t;
    static img_ic: lv_img_dsc_t;
    static img_lowBattery: lv_img_dsc_t;
    static img_sdcard: lv_img_dsc_t;
    static img_noSdcard: lv_img_dsc_t;
    static img_wifi: lv_img_dsc_t;
}

/// The name, then for each part an icon and a text.
static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[176, 42, 178, 42, 178, 42, 178, 42, 178, 42, 178, LAST], rows: &[32, 32, LAST] }
} else {
    Grid { columns: &[264, 64, 267, 64, 267, 64, 267, 64, 267, 64, 267, LAST], rows: &[48, 96, LAST] }
};
/// Without backpack and Wi-Fi.
static LITE_GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[176, 42, 392, 42, 392, 42, 392, LAST], rows: &[32, 32, LAST] }
} else {
    Grid { ..GRID }
};

#[derive(Clone, Copy)]
struct Parts {
    card_icon: Object,
    card: Object,
    source: Object,
    /// These two are not there without the features.
    backpack: Object,
    wifi: Object,
    battery_icon: Object,
    battery: Object,
}
static PARTS: Shared<Parts> = Shared::new(Parts {
    card_icon: Object::NONE,
    card: Object::NONE,
    source: Object::NONE,
    backpack: Object::NONE,
    wifi: Object::NONE,
    battery_icon: Object::NONE,
    battery: Object::NONE,
});

/// While it looks for HDZero and analog, which takes seconds.
static IS_DETECTING: AtomicBool = AtomicBool::new(false);

fn has_all_features() -> bool {
    setting!(has_all_features)
}

fn source_text() -> String {
    let rf = tr("RF");
    let is_auto = !cfg!(feature = "goggle") && setting!(source.auto_protocol_detect);
    match app::source() {
        ffi::SOURCE_HDZERO if is_auto => format!("{rf}: {}", tagged_channel(false)),
        ffi::SOURCE_HDZERO => {
            let channel = (setting!(scan.channel) & 0x7f) as u8;
            let band = setting!(source.hdzero_band) as u8;
            // SAFETY: LVGL's mutex is held, which also protects the text.
            let channel = unsafe { CStr::from_ptr(ffi::channel2str(1, band, channel)) }.to_string_lossy();
            format!("{rf}: HDZero {channel}")
        }
        ffi::SOURCE_HDMI_IN => format!("HDMI {}", tr("In")),
        ffi::SOURCE_AV_IN => format!("AV {}", tr("In")),
        _ if cfg!(feature = "goggle") => format!("{rf}: {}", tr("Analog")),
        _ if is_auto => format!("{rf}: {}", tagged_channel(true)),
        _ => format!("{rf}: {} {}", tr("Analog"), analog_channel()),
    }
}

pub fn show_detecting(on: bool) {
    IS_DETECTING.store(on, Relaxed);
    let text = if on { format!("{}: {}...", tr("RF"), tr("Detecting")) } else { source_text() };
    PARTS.get().source.set_text(&text);
}

#[no_mangle]
extern "C" fn statusbar_init() -> c_int {
    let bar = Object::screen().panel();
    bar.set_size(look::SCREEN.0, look::STATUS_BAR_HEIGHT);
    bar.set_position(0, 0);
    bar.never_scroll();
    bar.set_background(look::DARK_PANEL);
    bar.set_border_width(0);
    bar.set_corner_radius(0);
    bar.set_row_gap(0);
    bar.set_column_gap(0);
    bar.set_grid(if has_all_features() { &GRID } else { &LITE_GRID });

    let name = bar.label();
    name.set_text(CStr::from_bytes_with_nul(ffi::PRODUCT_NAME).unwrap_or_default());
    name.set_font(look::menu_font());
    name.set_text_color(look::ACCENT);
    name.set_letter_space(2);
    name.place((CENTER, CENTER), Cells(0, 1), Cells(0, 1));

    let icon = |image: &'static lv_img_dsc_t, column| {
        let icon = bar.image();
        icon.set_image(image);
        icon.set_size(image.header.w() as _, image.header.h() as _);
        icon.place((CENTER, CENTER), Cells(column, 1), Cells(0, 1));
        icon
    };
    let text = |text: &str, column, long_mode| {
        let label = bar.label();
        label.set_width(if look::IS_SMALL && !has_all_features() { 392 } else { GRID.columns[2].into() });
        label.align_text(ffi::LV_TEXT_ALIGN_LEFT);
        label.set_text_color(look::TEXT);
        label.set_font(look::menu_font());
        label.set_long_mode(long_mode);
        label.set_text(text);
        label.place((CENTER, CENTER), Cells(column, 1), Cells(0, 1));
        label
    };
    let off = tr("Off");
    let mut parts = PARTS.get();
    // SAFETY: never written to.
    unsafe {
        parts.card_icon = icon(&img_sdcard, 1);
        icon(&img_ic, 3);
        if has_all_features() {
            icon(&img_esp, 5);
            icon(&img_wifi, 7);
        }
        parts.battery_icon = icon(&img_bat, if has_all_features() { 9 } else { 5 });
    }
    parts.card = text(tr("Detecting"), 2, ffi::LV_LABEL_LONG_SCROLL_CIRCULAR);
    parts.card.allow_colors(true);
    parts.source = text(&source_text(), 4, ffi::LV_LABEL_LONG_DOT);
    if has_all_features() {
        parts.backpack = text(&format!("ELRS: {off}"), 6, ffi::LV_LABEL_LONG_DOT);
        parts.wifi = text(&format!("WiFi: {off}"), 8, ffi::LV_LABEL_LONG_DOT);
    }
    parts.battery = text("       ", if has_all_features() { 10 } else { 6 }, ffi::LV_LABEL_LONG_DOT);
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
        parts.backpack.set_text(&format!("ELRS: {} ", tr(state)));
        // SAFETY: a buffer of this size.
        parts.wifi.set_text(&text_from(|buffer, size| unsafe { ffi::page_wifi_get_statusbar_text(buffer, size) }));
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
    let parts = PARTS.get();
    // SAFETY, for all of this: plain values, functions that any thread may call,
    // and pictures that are never written to.
    unsafe {
        if ffi::page_storage_is_sd_repair_active() {
            parts.card_icon.set_image(&img_sdcard);
            parts.card.set_text(tr("Integrity check"));
            return;
        }
        if (&raw const ffi::g_bootup_sdcard_state).cast::<c_int>().read_volatile() != -1 {
            return;
        }
        if !(&raw const ffi::g_sdcard_enable).read_volatile() {
            parts.card_icon.set_image(&img_noSdcard);
            parts.card.set_text(tr(if ffi::sdcard_inserted() { "Unsupported" } else { "No SD Card" }));
            return;
        }
        parts.card_icon.set_image(&img_sdcard);
        let is_full = ffi::sdcard_is_full();
        let free = f64::from(ffi::sdcard_free_size()) / 1024.0;
        let space = if is_full {
            format!("{} {}", tr("SD Card"), tr("full"))
        } else {
            format!("{free:.2}GB {}", tr("available"))
        };
        parts.card.set_text(&match super::playback::clip_count() {
            0 if is_full => format!("#FF0000 {space}#"),
            0 => space,
            count => format!("{count} {}, {space}", tr("clip(s)")),
        });
    }
}

const RED: lv_color_t = rgb(255, 0, 0);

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

fn show_battery() {
    let Parts { battery: voltage, battery_icon: icon, .. } = PARTS.get();
    // SAFETY, for all of this: LVGL's mutex is held. The buffer is large enough.
    voltage.set_text(&text_from(|buffer, _| unsafe { ffi::battery_get_voltage_str(buffer) }));
    let (is_low, may_beep) = unsafe { (ffi::battery_is_low(), ffi::battery_alert_active()) };
    let set_icon = |is_low| {
        icon.set_image(unsafe {
            if is_low {
                &img_lowBattery
            } else {
                &img_bat
            }
        })
    };
    icon.show(true);
    voltage.show(true);

    let kind = setting!(power.warning_type);
    if kind == ffi::SETTING_POWER_WARNING_TYPE_GRADUAL {
        warn_gradually(may_beep);
        return;
    }
    set_icon(is_low);
    let is_colored = kind == ffi::SETTING_POWER_WARNING_TYPE_VISUAL || kind == ffi::SETTING_POWER_WARNING_TYPE_BOTH;
    let beeps = kind == ffi::SETTING_POWER_WARNING_TYPE_BEEP || kind == ffi::SETTING_POWER_WARNING_TYPE_BOTH;
    if is_low && beeps && may_beep {
        beep_every(20);
    }
    if is_colored || beeps && is_low {
        voltage.set_text_color(if is_colored && is_low { RED } else { look::TEXT });
    }
}

/// The emptier the battery, the clearer the warning.
fn warn_gradually(may_beep: bool) {
    let Parts { battery: voltage, battery_icon: icon, .. } = PARTS.get();
    // SAFETY, for all of this: as above.
    let (level, now) = unsafe { (ffi::battery_warn_level(), ffi::lv_tick_get()) };
    icon.set_image(unsafe {
        if level >= ffi::BATTERY_WARN_SLOW {
            &img_lowBattery
        } else {
            &img_bat
        }
    });
    voltage.set_text_color(match level {
        ffi::BATTERY_WARN_SUBTLE => rgb(255, 191, 0),
        ffi::BATTERY_WARN_SLOW => rgb(255, 128, 0),
        ffi::BATTERY_WARN_RAPID => RED,
        ffi::BATTERY_WARN_CRITICAL => rgb(220, 0, 0),
        _ => look::TEXT,
    });
    if now / 400 % 2 == 1 {
        icon.show(level < ffi::BATTERY_WARN_RAPID);
        voltage.show(level != ffi::BATTERY_WARN_CRITICAL);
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
