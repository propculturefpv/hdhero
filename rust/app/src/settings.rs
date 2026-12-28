//! The settings, and the file that keeps them.

use std::ffi::{c_char, c_int, c_long, CStr, CString};
use std::ops::RangeInclusive;
use std::path::Path;

use crate::c;
use crate::ffi::*;
use crate::log::{info, warning};
use crate::shared::Shared;

/// The settings file. The desktop build has it in the folder it runs in.
#[cfg(not(feature = "emulator"))]
const INI: &CStr = match CStr::from_bytes_with_nul(SETTING_INI) {
    Ok(path) => path,
    Err(_) => panic!(),
};
#[cfg(feature = "emulator")]
const INI: &CStr = c"setting.ini";
/// An update puts the settings here, as it erases the partition they are on.
const BACKUP: &str = "/mnt/UDISK/setting.ini";

#[no_mangle]
static g_setting: Shared<setting_t> = Shared::new(g_setting_defaults);

/// The bandwidth of the last HDZero signal. It counts if the setting is "Both".
#[no_mangle]
pub static g_hdz_detected_bw: Shared<u8> = Shared::new(SETTING_SOURCES_HDZERO_BW_WIDE as u8);

const fn text<const N: usize>(text: &str) -> [c_char; N] {
    let mut array = [0; N];
    let mut i = 0;
    while i < text.len() {
        array[i] = text.as_bytes()[i] as c_char;
        i += 1;
    }
    array
}

const fn element(show: bool, in_4_3: [c_int; 2], in_16_9: [c_int; 2]) -> setting_osd_goggle_element_t {
    let [x, y] = in_4_3;
    let mode_4_3 = setting_osd_goggle_element_position_t { x, y };
    let [x, y] = in_16_9;
    let mode_16_9 = setting_osd_goggle_element_position_t { x, y };
    setting_osd_goggle_element_t { show, position: setting_osd_goggle_element_positions_t { mode_4_3, mode_16_9 } }
}

const VIDEO: setting_image_video_t = if cfg!(feature = "boxpro") {
    setting_image_video_t { brightness: 39, saturation: 47, contrast: 30 }
} else {
    setting_image_video_t { brightness: 39, saturation: 28, contrast: 25 }
};

const SHARED_PASSWORD: &str = match std::str::from_utf8(WIFI_SHARED_PASSWD.split_last().unwrap().1) {
    Ok(password) => password,
    Err(_) => panic!(),
};

#[no_mangle]
static g_setting_defaults: setting_t = setting_t {
    scan: setting_scan_t { channel: 1, analog_channel: 0 },
    fans: setting_fan_t { top_speed: 4, auto_mode: true, left_speed: 5, right_speed: 5 },
    autoscan: setting_autoscan_t {
        status: SETTING_AUTOSCAN_STATUS_ON,
        last_source: SETTING_AUTOSCAN_SOURCE_LAST,
        source: SETTING_AUTOSCAN_SOURCE_HDZERO,
        load_from_boot: false,
    },
    power: setting_power_t {
        voltage: 3500,
        warning_voltage_gradual: 3700,
        display_voltage: true,
        warning_type: SETTING_POWER_WARNING_TYPE_BOTH,
        cell_count_mode: SETTING_POWER_CELL_COUNT_MODE_AUTO,
        cell_count: 2,
        osd_display_mode: SETTING_POWER_OSD_DISPLAY_MODE_TOTAL,
        // True: the analog receiver has power only while it is the source.
        power_ana: true,
        calibration_offset: 0,
    },
    source: setting_sources_t {
        analog_module: SETTING_SOURCES_ANALOG_MODULE_INTERNAL,
        analog_format: SETTING_SOURCES_ANALOG_FORMAT_NTSC,
        analog_auto: true,
        analog_ratio: SETTING_SOURCES_ANALOG_RATIO_4_3,
        hdzero_band: SETTING_SOURCES_HDZERO_BAND_RACEBAND,
        hdzero_bw: SETTING_SOURCES_HDZERO_BW_WIDE,
        analog_channel: 33, // R1
        auto_protocol_detect: false,
        analog_scan_band: 4,  // R
        scan_mode_initial: 2, // Auto
    },
    record: setting_record_t {
        mode_manual: false,
        format_ts: true,
        bitrate_scale: SETTING_RECORD_BITRATE_SCALE_NORMAL,
        osd: true,
        osd_subtitles: true,
        audio: true,
        audio_source: SETTING_RECORD_AUDIO_SOURCE_MIC,
        dvr_audio_volume: 8,
        live_audio_volume: 10,
        mic_gain: 4,
        linein_gain: 3,
        naming: SETTING_NAMING_CONTIGUOUS,
        rc_mode: SETTING_RECORD_RC_CBR,
        vbr_quality: 6,
        vbr_max_qp: VBR_MAX_QP_RECOMMENDED as u8,
        stop_delay_seconds: 0,
        rolling: false,
    },
    image: setting_image_t {
        oled: if cfg!(feature = "boxpro") { 12 } else { 8 },
        auto_off: 1,
        analog: VIDEO,
        hdzero: VIDEO,
    },
    ht: setting_head_tracker_t {
        enable: false,
        max_angle: 120,
        acc_x: 0,
        acc_y: 0,
        acc_z: 0,
        gyr_x: 0,
        gyr_y: 0,
        gyr_z: 0,
        alarm_state: SETTING_HT_ALARM_STATE_OFF,
        alarm_angle: 1300,
        alarm_delay: 5,
        alarm_pattern: SETTING_HT_ALARM_PATTERN_2SHORT,
        alarm_on_arm: false,
        alarm_on_video: false,
    },
    elrs: setting_elrs_t {
        enable: false,
        vtx_send_enable: true,
        auto_send_vtx: false,
        vtx_sent_osd: SETTING_VTX_SENT_OSD_ALWAYS as u8,
        vtx_sent_style: SETTING_VTX_SENT_STYLE_NORMAL as u8,
    },
    wifi: wifi_t {
        enable: false,
        mode: WIFI_MODE_AP as u8,
        clientid: text(""),
        ssid: [text("HDZero"), text("MySSID")],
        passwd: [text(SHARED_PASSWORD), text("MyPassword")],
        dhcp: true,
        ip_addr: text("192.168.2.122"),
        netmask: text("255.255.255.0"),
        gateway: text("192.168.2.1"),
        dns: text("192.168.2.1"),
        rf_channel: 11,
        root_pw: text(SHARED_PASSWORD),
        ssh: false,
    },
    osd: setting_osd_t {
        orbit: 2,
        embedded_mode: EMBEDDED_4x3,
        startup_visibility: SETTING_OSD_SHOW_AT_STARTUP_SHOW,
        is_visible: true,
        element: [
            element(true, [160, 0], [0, 0]),      // OSD_GOGGLE_TOPFAN_SPEED
            element(true, [200, 0], [40, 0]),     // OSD_GOGGLE_LATENCY_LOCK
            element(true, [240, 0], [80, 0]),     // OSD_GOGGLE_VTX_TEMP
            element(true, [280, 0], [120, 0]),    // OSD_GOGGLE_VRX_TEMP
            element(true, [320, 0], [160, 0]),    // OSD_GOGGLE_BATTERY_LOW
            element(true, [360, 0], [200, 0]),    // OSD_GOGGLE_BATTERY_VOLTAGE
            element(false, [360, 24], [200, 24]), // OSD_GOGGLE_CLOCK_DATE
            element(false, [580, 24], [420, 24]), // OSD_GOGGLE_CLOCK_TIME
            element(true, [580, 0], [580, 0]),    // OSD_GOGGLE_CHANNEL
            element(true, [840, 0], [1000, 0]),   // OSD_GOGGLE_SD_REC
            element(true, [880, 0], [1040, 0]),   // OSD_GOGGLE_VLQ
            element(true, [960, 0], [1120, 0]),   // OSD_GOGGLE_ANT0
            element(true, [920, 0], [1080, 0]),   // OSD_GOGGLE_ANT1
            element(true, [1040, 0], [1200, 0]),  // OSD_GOGGLE_ANT2
            element(true, [1000, 0], [1160, 0]),  // OSD_GOGGLE_ANT3
            element(true, [960, 14], [1120, 14]), // OSD_GOGGLE_ANALOG_RSSI
            element(true, [170, 50], [170, 50]),  // OSD_GOGGLE_TEMP_TOP
            element(true, [270, 50], [270, 50]),  // OSD_GOGGLE_TEMP_LEFT
            element(true, [370, 50], [370, 50]),  // OSD_GOGGLE_TEMP_RIGHT
        ],
    },
    clock: setting_clock_t { year: 2023, month: 3, day: 28, hour: 12, min: 30, sec: 30, format: 0 },
    // The numbers are those of the lists in page_input.c.
    inputs: setting_inputs_t {
        roller: 0,
        left_click: 0,
        left_press: 1,
        right_click: 2,
        right_press: 6,
        right_double_click: 3,
    },
    ease: ease_use_t { no_dial: 0 },
    storage: setting_storage_t { logging: false, selftest: false },
    language: language_t { lang: LANG_ENGLISH_DEFAULT as u16 },
    analog_rssi: setting_analog_rssi_t { calib_min: 1600, calib_max: 2100 },
    has_all_features: true,
};

/// The names of the OSD elements in the file, in the order of the list above.
const ELEMENTS: [&str; OSD_GOGGLE_NUM as usize] = [
    "topfan_speed",
    "latency_lock",
    "vtx_temp",
    "vrx_temp",
    "battery_low",
    "battery_voltage",
    "clock_date",
    "clock_time",
    "channel",
    "sd_rec",
    "vlq",
    "ant0",
    "ant1",
    "ant2",
    "ant3",
    "analog_rssi_bar",
    "goggle_temp_top",
    "goggle_temp_left",
    "goggle_temp_right",
];

/// Save a number.
pub fn save(section: &CStr, key: &CStr, value: c_int) -> c_int {
    // SAFETY: C strings. The library writes only to the file.
    unsafe { ini_putl(section.as_ptr(), key.as_ptr(), value.into(), INI.as_ptr()) }
}

fn save_text(section: &CStr, key: &CStr, value: &CStr) -> c_int {
    // SAFETY: as above.
    unsafe { ini_puts(section.as_ptr(), key.as_ptr(), value.as_ptr(), INI.as_ptr()) }
}

pub fn save_bool(section: &CStr, key: &CStr, value: bool) -> c_int {
    save_text(section, key, if value { c"true" } else { c"false" })
}

pub fn read_number(section: &CStr, key: &CStr, default: c_long) -> c_long {
    // SAFETY: C strings. The library only reads.
    unsafe { ini_getl(section.as_ptr(), key.as_ptr(), default, INI.as_ptr()) }
}

/// The text is cut to fit into the array.
fn read_text<const N: usize>(value: &mut [c_char; N], section: &CStr, key: &CStr) {
    let default = *value;
    let (section, key) = (section.as_ptr(), key.as_ptr());
    // SAFETY: C strings, and an array of this length.
    unsafe { ini_gets(section, key, default.as_ptr(), value.as_mut_ptr(), N as c_int, INI.as_ptr()) };
}

/// A field that the file can hold.
trait Field: Copy {
    fn read(self, section: &CStr, key: &CStr) -> Self;
}

impl Field for bool {
    /// Only "true" is true.
    fn read(self, section: &CStr, key: &CStr) -> Self {
        let mut value: [c_char; 128] = text(if self { "true" } else { "false" });
        read_text(&mut value, section, key);
        value.starts_with(&text::<5>("true"))
    }
}

/// A number in the file, which becomes whatever is left of it in the field.
trait Number: Copy + Into<i64> {
    fn from_long(value: c_long) -> Self;
}

macro_rules! numbers {
    ($($type:ty)*) => { $(
        impl Number for $type {
            fn from_long(value: c_long) -> Self {
                value as $type
            }
        }
        impl Field for $type {
            fn read(self, section: &CStr, key: &CStr) -> Self {
                <$type>::from_long(read_number(section, key, self as c_long))
            }
        }
    )* }
}
numbers!(u8 u16 i32 u32);

/// Take the setting from the file, or leave it as it is.
fn load(field: &mut impl Field, section: &CStr, key: &CStr) {
    *field = field.read(section, key);
}

/// Like `load`, but only if the number in the file is in the range.
fn load_within<T: Number>(field: &mut T, section: &CStr, key: &CStr, range: RangeInclusive<c_long>) {
    let value = read_number(section, key, -1);
    if range.contains(&value) {
        *field = T::from_long(value);
    }
}

/// Some numbers are stored as 0 or 1, not as "false" or "true".
fn load_flag(field: &mut bool, section: &CStr, key: &CStr) {
    *field = read_number(section, key, (*field).into()) != 0;
}

fn or_default<T: Number>(field: &mut T, default: T, allowed: bool) {
    if !allowed {
        *field = default;
    }
}

/// The volume had other steps once, and before that it was a value for the chip.
fn volume_from_old(volume: c_int) -> c_int {
    let volume = if volume > 10 { volume - 25 } else { volume };
    match volume {
        ..=0 => 0,
        1 | 2 => 1,
        3 => 2,
        4 => 3,
        5 => 5,
        _ => 8.min(if volume == 6 { 8 } else { volume }),
    }
}

/// A damaged file, or one that somebody edited, can hold any number. Several of
/// these pick entries of arrays or go to the hardware, so what the menu cannot
/// have set becomes the default. Fields that are checked as they are loaded are
/// not repeated here.
fn sanitize(s: &mut setting_t) {
    macro_rules! keep {
        ($($($part:ident).+ $([$i:ident].$($rest:ident).+)?: $range:expr;)*) => { $(
            let value = i64::from(s.$($part).+$([$i].$($rest).+)?);
            if !$range.contains(&value) {
                warning!("setting {} was {value}, using the default", stringify!($($part).+$([$i].$($rest).+)?));
                s.$($part).+$([$i].$($rest).+)? = g_setting_defaults.$($part).+$([$i].$($rest).+)?;
            }
        )* }
    }
    let to = |last: u32| 0..=i64::from(last);
    let side_fan = MIN_FAN_SIDE.into()..=MAX_FAN_SIDE.into();
    keep! {
        fans.top_speed: (MIN_FAN_TOP.into()..=MAX_FAN_TOP.into());
        fans.left_speed: side_fan;
        fans.right_speed: side_fan;
        source.analog_module: to(SETTING_SOURCES_ANALOG_MODULE_EXTERNAL);
        source.analog_format: to(SETTING_SOURCES_ANALOG_FORMAT_PAL);
        source.analog_ratio: to(SETTING_SOURCES_ANALOG_RATIO_16_9);
        source.hdzero_bw: to(SETTING_SOURCES_HDZERO_BW_BOTH);
        autoscan.status: to(SETTING_AUTOSCAN_STATUS_OFF);
        autoscan.source: to(SETTING_AUTOSCAN_SOURCE_AUTO_DETECT);
        autoscan.last_source: to(SETTING_AUTOSCAN_SOURCE_AUTO_DETECT);
        osd.orbit: to(2);
        osd.embedded_mode: to(EMBEDDED_16x9);
        osd.startup_visibility: to(SETTING_OSD_SHOW_AT_STARTUP_LAST);
        power.voltage: (2800..=4200);
        power.warning_voltage_gradual: (2800..=4200);
        power.warning_type: to(SETTING_POWER_WARNING_TYPE_GRADUAL);
        power.cell_count_mode: to(SETTING_POWER_CELL_COUNT_MODE_MANUAL);
        power.cell_count: (CELL_MIN_COUNT.into()..=CELL_MAX_COUNT.into());
        power.osd_display_mode: to(SETTING_POWER_OSD_DISPLAY_MODE_CELL);
        power.calibration_offset: (-2500..=2500);
        record.bitrate_scale: to(SETTING_RECORD_BITRATE_SCALE_MAX);
        record.audio_source: to(SETTING_RECORD_AUDIO_SOURCE_AV_IN);
        image.oled: to(12);
        image.auto_off: to(4);
        ht.max_angle: to(360);
        ht.alarm_state: to(SETTING_HT_ALARM_STATE_ARM);
        clock.month: (1..=12);
        clock.day: (1..=31);
        clock.hour: to(23);
        clock.min: to(59);
        clock.sec: to(59);
        clock.format: to(1);
        wifi.mode: to(WIFI_MODE_COUNT - 1);
        wifi.rf_channel: (1..=WIFI_RF_CHANNELS.into());
        // An unknown one has no function to call.
        inputs.roller: to(3);
        inputs.left_click: to(11);
        inputs.left_press: to(11);
        inputs.right_click: to(11);
        inputs.right_press: to(11);
        inputs.right_double_click: to(11);
        language.lang: to(LANG_END - 1);
    }
    for i in 0..ELEMENTS.len() {
        keep! {
            osd.element[i].position.mode_4_3.x: to(1920);
            osd.element[i].position.mode_4_3.y: to(1080);
            osd.element[i].position.mode_16_9.x: to(1920);
            osd.element[i].position.mode_16_9.y: to(1080);
        }
    }
}

/// Every goggle used to have the same password, and the app writes it to the file
/// on each boot, so finding it there does not mean that anyone chose it. Give
/// this goggle its own. If the service is switched on, keep the password: a phone
/// or a computer may already use it.
fn replace_shared_password(password: &mut [c_char; WIFI_PASSWD_MAX as usize], in_use: bool, key: &CStr) {
    let mut fresh = [0; WIFI_GENERATED_LEN as usize + 1];
    if in_use || *password != text(SHARED_PASSWORD) || !crate::util::random_password(&mut fresh) {
        return;
    }
    *password = [0; WIFI_PASSWD_MAX as usize];
    password[..fresh.len()].copy_from_slice(&fresh);
    // SAFETY: the password ends with a zero.
    save_text(c"wifi", key, unsafe { CStr::from_ptr(fresh.as_ptr()) });
}

fn load_source(s: &mut setting_t) {
    let source = &mut s.source;
    load(&mut source.analog_module, c"source", c"analog_module");
    load(&mut source.analog_format, c"source", c"analog_format");
    load_flag(&mut source.analog_auto, c"source", c"analog_auto");
    load(&mut source.analog_ratio, c"source", c"analog_ratio");
    load_within(&mut source.hdzero_band, c"source", c"hdzero_band", 0..=SETTING_SOURCES_HDZERO_BAND_LOWBAND as c_long);
    let channels = if source.hdzero_band == SETTING_SOURCES_HDZERO_BAND_RACEBAND { 12 } else { 8 };
    load_within(&mut s.scan.channel, c"scan", c"channel", 1..=channels);
    load(&mut source.hdzero_bw, c"source", c"hdzero_bw");
    load_within(&mut source.analog_channel, c"source", c"analog_channel", 1..=ANALOG_CHANNEL_NUM as c_long);
    load(&mut source.auto_protocol_detect, c"source", c"auto_protocol_detect");
    let defaults = &g_setting_defaults.source;
    load(&mut source.analog_scan_band, c"source", c"analog_scan_band");
    let known = source.analog_scan_band <= 5;
    or_default(&mut source.analog_scan_band, defaults.analog_scan_band, known);
    load(&mut source.scan_mode_initial, c"source", c"scan_mode_initial");
    let known = source.scan_mode_initial <= 2;
    or_default(&mut source.scan_mode_initial, defaults.scan_mode_initial, known);

    let scan = &mut s.autoscan;
    load(&mut scan.status, c"autoscan", c"status");
    load(&mut scan.source, c"autoscan", c"source");
    load(&mut scan.last_source, c"autoscan", c"last_source");
    load(&mut scan.load_from_boot, c"autoscan", c"load_from_boot");
    // The first goggles cannot detect it, but the file may come from others.
    #[cfg(feature = "goggle")]
    for source in [&mut scan.source, &mut scan.last_source] {
        if *source == SETTING_AUTOSCAN_SOURCE_AUTO_DETECT {
            *source = SETTING_AUTOSCAN_SOURCE_HDZERO;
        }
    }
}

fn load_osd(osd: &mut setting_osd_t) {
    load(&mut osd.orbit, c"osd", c"orbit");
    load(&mut osd.embedded_mode, c"osd", c"embedded_mode");
    load(&mut osd.startup_visibility, c"osd", c"startup_visibility");
    if osd.startup_visibility == SETTING_OSD_SHOW_AT_STARTUP_LAST {
        load(&mut osd.is_visible, c"osd", c"is_visible");
    } else {
        osd.is_visible = osd.startup_visibility != SETTING_OSD_SHOW_AT_STARTUP_HIDE;
        save_bool(c"osd", c"is_visible", osd.is_visible);
    }
    for (element, name) in osd.element.iter_mut().zip(ELEMENTS) {
        let key = |part| element_key(name.as_bytes(), part);
        let setting_osd_goggle_element_positions_t { mode_4_3, mode_16_9 } = &mut element.position;
        load(&mut element.show, c"osd", &key("show"));
        load(&mut mode_4_3.x, c"osd", &key("pos_4_3_x"));
        load(&mut mode_4_3.y, c"osd", &key("pos_4_3_y"));
        load(&mut mode_16_9.x, c"osd", &key("pos_16_9_x"));
        load(&mut mode_16_9.y, c"osd", &key("pos_16_9_y"));
    }
}

fn load_power(power: &mut setting_power_t) {
    load(&mut power.voltage, c"power", c"voltage_mv");
    load(&mut power.warning_voltage_gradual, c"power", c"voltage_gradual_mv");
    load(&mut power.warning_type, c"power", c"warning_type");
    load(&mut power.cell_count_mode, c"power", c"cell_count_mode");
    load(&mut power.cell_count, c"power", c"cell_count");
    load(&mut power.osd_display_mode, c"power", c"osd_display_mode");
    // The first is the name in the official firmware.
    load_flag(&mut power.power_ana, c"power", c"external_analog_power_auto");
    load_flag(&mut power.power_ana, c"power", c"power_ana_rx");
    load(&mut power.calibration_offset, c"power", c"calibration_offset_mv");
}

fn load_record(record: &mut setting_record_t) {
    let defaults = &g_setting_defaults.record;
    load(&mut record.mode_manual, c"record", c"mode_manual");
    load(&mut record.format_ts, c"record", c"format_ts");
    load(&mut record.bitrate_scale, c"record", c"bitrate_scale");
    load(&mut record.rc_mode, c"record", c"rc_mode");
    let known = record.rc_mode <= SETTING_RECORD_RC_VBR;
    or_default(&mut record.rc_mode, defaults.rc_mode, known);
    load(&mut record.vbr_quality, c"record", c"vbr_quality");
    let known = u32::from(record.vbr_quality) <= VBR_QUALITY_MAX;
    or_default(&mut record.vbr_quality, defaults.vbr_quality, known);
    load(&mut record.vbr_max_qp, c"record", c"vbr_max_qp");
    let known = u32::from(record.vbr_max_qp) <= VBR_MAX_QP_MAX;
    or_default(&mut record.vbr_max_qp, defaults.vbr_max_qp, known);
    load(&mut record.osd, c"record", c"osd");
    load(&mut record.osd_subtitles, c"record", c"osd_subtitles");
    load(&mut record.audio, c"record", c"audio");
    load(&mut record.audio_source, c"record", c"audio_source");

    let mut both = 31; // Playback and live had one volume once.
    load(&mut both, c"record", c"audio_volume");
    let mut dvr = -1;
    load(&mut dvr, c"record", c"dvr_audio_volume_v2");
    if dvr < 0 {
        dvr = both;
        load(&mut dvr, c"record", c"dvr_audio_volume");
        dvr = volume_from_old(dvr);
    }
    record.dvr_audio_volume = dvr.clamp(0, 8);
    let mut live = both;
    load(&mut live, c"record", c"live_audio_volume");
    if live > 10 {
        live = (live.min(100) - 25) * 10 / 6;
    }
    record.live_audio_volume = live.clamp(0, 10);

    load(&mut record.mic_gain, c"record", c"mic_gain");
    record.mic_gain = record.mic_gain.clamp(0, 7);
    load(&mut record.linein_gain, c"record", c"linein_gain");
    record.linein_gain = record.linein_gain.clamp(0, 7);
    load(&mut record.naming, c"record", c"naming");
    let known = record.naming <= SETTING_NAMING_ELRS;
    or_default(&mut record.naming, defaults.naming, known);
    load(&mut record.stop_delay_seconds, c"record", c"stop_delay_seconds");
    record.stop_delay_seconds = record.stop_delay_seconds.min(30);
    load(&mut record.rolling, c"record", c"rolling");
}

fn load_image(image: &mut setting_image_t) {
    load(&mut image.oled, c"image", c"oled");
    load(&mut image.auto_off, c"image", c"auto_off");
    // All sources had the same values once. They still count if there are no others.
    let defaults = g_setting_defaults.image.hdzero;
    let old = |key, default: u8| read_number(c"image", key, default.into());
    let brightness = old(c"brightness", defaults.brightness);
    let saturation = old(c"saturation", defaults.saturation);
    let contrast = old(c"contrast", defaults.contrast);
    let new = |key, old| read_number(c"image", key, old) as u8;
    image.analog = setting_image_video_t {
        brightness: new(c"analog_brightness", brightness),
        saturation: new(c"analog_saturation", saturation),
        contrast: new(c"analog_contrast", contrast),
    };
    image.hdzero = setting_image_video_t {
        brightness: new(c"hdzero_brightness", brightness),
        saturation: new(c"hdzero_saturation", saturation),
        contrast: new(c"hdzero_contrast", contrast),
    };
}

fn load_head_tracker(ht: &mut setting_head_tracker_t) {
    load(&mut ht.enable, c"ht", c"enable");
    load(&mut ht.max_angle, c"ht", c"max_angle");
    load(&mut ht.acc_x, c"ht", c"acc_x");
    load(&mut ht.acc_y, c"ht", c"acc_y");
    load(&mut ht.acc_z, c"ht", c"acc_z");
    // The gyroscope measured up to 2000 degrees a second once, and now up to
    // 1000, so numbers from then count twice. The key says which it was: 0 or 1.
    let is_old = read_number(c"ht", c"gyr_cal_range_idx", 0) == 0;
    for (zero, key) in [(&mut ht.gyr_x, c"gyr_x"), (&mut ht.gyr_y, c"gyr_y"), (&mut ht.gyr_z, c"gyr_z")] {
        load(zero, c"ht", key);
        if is_old {
            *zero = zero.wrapping_mul(2);
            save(c"ht", key, *zero);
        }
    }
    if is_old {
        save(c"ht", c"gyr_cal_range_idx", 1);
    }
    load(&mut ht.alarm_state, c"ht", c"alarm_state");
    load(&mut ht.alarm_angle, c"ht", c"alarm_angle");
}

fn load_elrs(elrs: &mut setting_elrs_t) {
    let defaults = &g_setting_defaults.elrs;
    load(&mut elrs.enable, c"elrs", c"enable");
    load(&mut elrs.vtx_send_enable, c"elrs", c"vtx_send_enable");
    load(&mut elrs.auto_send_vtx, c"elrs", c"auto_send_vtx");
    load(&mut elrs.vtx_sent_osd, c"elrs", c"vtx_sent_osd");
    let known = u32::from(elrs.vtx_sent_osd) <= SETTING_VTX_SENT_OSD_OFF;
    or_default(&mut elrs.vtx_sent_osd, defaults.vtx_sent_osd, known);
    load(&mut elrs.vtx_sent_style, c"elrs", c"vtx_sent_style");
    let known = u32::from(elrs.vtx_sent_style) <= SETTING_VTX_SENT_STYLE_SUBTLE;
    or_default(&mut elrs.vtx_sent_style, defaults.vtx_sent_style, known);
}

fn load_wifi(wifi: &mut wifi_t) {
    load(&mut wifi.enable, c"wifi", c"enable");
    load(&mut wifi.mode, c"wifi", c"mode");
    read_text(&mut wifi.clientid, c"wifi", c"clientid");
    let ([ap_ssid, sta_ssid], [ap_password, sta_password]) = (&mut wifi.ssid, &mut wifi.passwd);
    read_text(ap_ssid, c"wifi", c"ap_ssid");
    read_text(ap_password, c"wifi", c"ap_passwd");
    read_text(sta_ssid, c"wifi", c"sta_ssid");
    read_text(sta_password, c"wifi", c"sta_passwd");
    load(&mut wifi.dhcp, c"wifi", c"dhcp");
    read_text(&mut wifi.ip_addr, c"wifi", c"ip_addr");
    read_text(&mut wifi.netmask, c"wifi", c"netmask");
    read_text(&mut wifi.gateway, c"wifi", c"gateway");
    read_text(&mut wifi.dns, c"wifi", c"dns");
    load(&mut wifi.rf_channel, c"wifi", c"rf_channel");
    read_text(&mut wifi.root_pw, c"wifi", c"root_pw");
    load(&mut wifi.ssh, c"wifi", c"ssh");
}

/// Sweeps divide by the difference of the two.
fn load_rssi(rssi: &mut setting_analog_rssi_t) {
    load(&mut rssi.calib_min, c"analog_rssi", c"calib_min");
    load(&mut rssi.calib_max, c"analog_rssi", c"calib_max");
    if cfg!(not(feature = "goggle")) && rssi.calib_max <= rssi.calib_min {
        warning!("analog_rssi calibration {}-{} is not valid, using the default", rssi.calib_min, rssi.calib_max);
        *rssi = g_setting_defaults.analog_rssi;
        save(c"analog_rssi", c"calib_min", rssi.calib_min.into());
        save(c"analog_rssi", c"calib_max", rssi.calib_max.into());
    }
}

/// A path that comes from C with its zero at the end.
fn path(path: &[u8]) -> &Path {
    c::os(CStr::from_bytes_until_nul(path).unwrap_or_default())
}

/// Opens the log on the card, if the pilot wants one or asked for a self test.
fn load_storage(storage: &mut setting_storage_t) {
    load(&mut storage.logging, c"storage", c"logging");
    if path(SELF_TEST_FILE).exists() {
        // SAFETY: a C string.
        let opened = unsafe {
            libc::unlink(SELF_TEST_FILE.as_ptr().cast());
            log_file_open(SELF_TEST_FILE.as_ptr().cast())
        };
        if opened {
            storage.logging = true;
            storage.selftest = true;
        }
    } else if storage.logging {
        storage.logging = settings_open_app_log();
        if storage.logging {
            info!("---- boot ----");
        }
    }
    // SAFETY: sound at any time.
    unsafe { dvr_trace_set_enabled(storage.logging) };
}

/// The log goes on after a boot, so that losing power does not lose it. Once it
/// is too large it becomes the old log.
#[no_mangle]
extern "C" fn settings_open_app_log() -> bool {
    let size = std::fs::metadata(path(APP_LOG_FILE)).map_or(0, |file| file.len());
    if size >= APP_LOG_MAX_BYTES.into() {
        let _ = std::fs::rename(path(APP_LOG_FILE), path(APP_LOG_PREV));
    }
    // SAFETY: a C string.
    unsafe { log_file_open(APP_LOG_FILE.as_ptr().cast()) }
}

#[no_mangle]
extern "C" fn settings_load() {
    let mut s = g_setting_defaults;
    load(&mut s.fans.auto_mode, c"fans", c"auto");
    load(&mut s.fans.top_speed, c"fans", c"top_speed");
    load(&mut s.fans.left_speed, c"fans", c"left_speed");
    load(&mut s.fans.right_speed, c"fans", c"right_speed");
    load_source(&mut s);
    load_osd(&mut s.osd);
    load_power(&mut s.power);
    load_record(&mut s.record);
    load_image(&mut s.image);
    load_head_tracker(&mut s.ht);
    load_elrs(&mut s.elrs);
    load(&mut s.clock.year, c"clock", c"year");
    load(&mut s.clock.month, c"clock", c"month");
    load(&mut s.clock.day, c"clock", c"day");
    load(&mut s.clock.hour, c"clock", c"hour");
    load(&mut s.clock.min, c"clock", c"min");
    load(&mut s.clock.sec, c"clock", c"sec");
    load(&mut s.clock.format, c"clock", c"format");
    load(&mut s.inputs.roller, c"inputs", c"roller");
    load(&mut s.inputs.left_click, c"inputs", c"left_click");
    load(&mut s.inputs.left_press, c"inputs", c"left_press");
    load(&mut s.inputs.right_click, c"inputs", c"right_click");
    load(&mut s.inputs.right_press, c"inputs", c"right_press");
    load(&mut s.inputs.right_double_click, c"inputs", c"right_double_click");
    load_wifi(&mut s.wifi);
    s.ease.no_dial = path(NO_DIAL_FILE).exists().into();
    load_rssi(&mut s.analog_rssi);
    match crate::language::on_card() {
        Some(language) => {
            save(c"language", c"lang", language.into());
            s.language.lang = language;
        }
        None => load(&mut s.language.lang, c"language", c"lang"),
    }
    load_storage(&mut s.storage);
    sanitize(&mut s);
    replace_shared_password(&mut s.wifi.passwd[WIFI_MODE_AP as usize], s.wifi.enable, c"ap_passwd");
    replace_shared_password(&mut s.wifi.root_pw, s.wifi.ssh, c"root_pw");
    // The same goggles are sold with and without all features.
    #[cfg(all(feature = "boxpro", not(feature = "emulator")))]
    {
        s.has_all_features = crate::driver::gpio::read(GPIO_IS_PRO) != Some(true);
        info!("all features: {}", s.has_all_features);
    }
    g_setting.set(s);
}

#[no_mangle]
extern "C" fn settings_reset() {
    if let Err(error) = std::fs::write(c::os(INI), "") {
        warning!("emptying the settings: {error}");
    }
    save(c"settings", c"file_version", SETTING_INI_VERSION as c_int);
}

/// Puts back the settings from before an update. If that fails the backup stays,
/// and the next boot tries again.
fn restore(backup: &Path, file: &Path) {
    if backup.exists() {
        match std::fs::copy(backup, file).and_then(|_| std::fs::remove_file(backup)) {
            Ok(()) => info!("settings are back after an update"),
            Err(error) => warning!("settings from before the update: {error}"),
        }
    }
}

#[no_mangle]
extern "C" fn settings_init() {
    restore(BACKUP.as_ref(), c::os(INI));
    let version = read_number(c"settings", c"file_version", 0);
    if version != SETTING_INI_VERSION as c_long {
        warning!("settings version {version}, expected {SETTING_INI_VERSION}: starting from defaults");
        settings_reset();
    }
}

#[no_mangle]
extern "C" fn hdzero_effective_bw() -> u8 {
    match g_setting.get().source.hdzero_bw {
        SETTING_SOURCES_HDZERO_BW_BOTH => g_hdz_detected_bw.get(),
        bandwidth => bandwidth as u8,
    }
}

#[no_mangle]
extern "C" fn settings_image_video(source: setting_image_source_t) -> *mut setting_image_video_t {
    let settings = g_setting.as_ptr();
    // SAFETY: the address of a field, nothing is read.
    unsafe {
        match source {
            SETTING_IMAGE_SOURCE_ANALOG => &raw mut (*settings).image.analog,
            _ => &raw mut (*settings).image.hdzero,
        }
    }
}

#[no_mangle]
extern "C" fn settings_image_video_defaults(source: setting_image_source_t) -> *const setting_image_video_t {
    match source {
        SETTING_IMAGE_SOURCE_ANALOG => &g_setting_defaults.image.analog,
        _ => &g_setting_defaults.image.hdzero,
    }
}

pub fn read_bool(section: &CStr, key: &CStr, default: bool) -> bool {
    default.read(section, key)
}

/// # Safety
/// `section` and `key` must be C strings.
#[no_mangle]
unsafe extern "C" fn settings_get_bool(section: *mut c_char, key: *mut c_char, default: bool) -> bool {
    // SAFETY: promised by the caller.
    unsafe { default.read(CStr::from_ptr(section), CStr::from_ptr(key)) }
}

/// # Safety
/// `section` and `key` must be C strings.
#[no_mangle]
unsafe extern "C" fn settings_put_bool(section: *mut c_char, key: *mut c_char, value: bool) -> c_int {
    // SAFETY: promised by the caller.
    unsafe { save_bool(CStr::from_ptr(section), CStr::from_ptr(key), value) }
}

fn element_key(name: &[u8], part: &str) -> CString {
    CString::new([b"element_", name, b"_", part.as_bytes()].concat()).unwrap_or_default()
}

/// # Safety
/// `name` must be a C string.
#[no_mangle]
unsafe extern "C" fn settings_put_osd_element_shown(show: bool, name: *mut c_char) -> c_int {
    // SAFETY: promised by the caller.
    save_bool(c"osd", &element_key(unsafe { c::bytes(name) }, "show"), show)
}

/// # Safety
/// `position` must be valid and `name` a C string.
#[no_mangle]
unsafe extern "C" fn settings_put_osd_element_pos_x(
    position: *const setting_osd_goggle_element_positions_t,
    name: *mut c_char,
) -> c_int {
    // SAFETY: promised by the caller.
    let (position, name) = unsafe { (*position, c::bytes(name)) };
    save(c"osd", &element_key(name, "pos_4_3_x"), position.mode_4_3.x)
        & save(c"osd", &element_key(name, "pos_16_9_x"), position.mode_16_9.x)
}

/// # Safety
/// `position` must be valid and `name` a C string.
#[no_mangle]
unsafe extern "C" fn settings_put_osd_element_pos_y(
    position: *const setting_osd_goggle_element_positions_t,
    name: *mut c_char,
) -> c_int {
    // SAFETY: promised by the caller.
    let (position, name) = unsafe { (*position, c::bytes(name)) };
    save(c"osd", &element_key(name, "pos_4_3_y"), position.mode_4_3.y)
        & save(c"osd", &element_key(name, "pos_16_9_y"), position.mode_16_9.y)
}

/// # Safety
/// `element` must be valid and `name` a C string.
#[no_mangle]
unsafe extern "C" fn settings_put_osd_element(
    element: *const setting_osd_goggle_element_t,
    name: *mut c_char,
) -> c_int {
    // SAFETY: promised by the caller.
    unsafe {
        settings_put_osd_element_shown((*element).show, name)
            & settings_put_osd_element_pos_x(&raw const (*element).position, name)
            & settings_put_osd_element_pos_y(&raw const (*element).position, name)
    }
}

#[test]
fn old_volumes() {
    let new = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 25, 26, 28, 31, 32, 63].map(volume_from_old);
    assert_eq!(new, [0, 1, 1, 2, 3, 5, 8, 7, 8, 8, 8, 0, 0, 1, 2, 8, 7, 8]);
    assert_eq!(volume_from_old(-5), 0);
}

#[test]
fn settings_survive_an_update() {
    let folder = std::env::temp_dir().join(format!("settings-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (backup, file) = (folder.join("backup.ini"), folder.join("setting.ini"));
    restore(&backup, &file);
    assert!(!file.exists());
    std::fs::write(&backup, "mine").unwrap();
    restore(&backup, &folder.join("not mounted/setting.ini"));
    assert!(backup.exists());
    std::fs::write(&file, "from the package").unwrap();
    restore(&backup, &file);
    assert_eq!(std::fs::read(&file).unwrap(), b"mine");
    assert!(!backup.exists());
    std::fs::remove_dir_all(folder).unwrap();
}
