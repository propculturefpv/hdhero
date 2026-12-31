//! What is drawn over the video: the texts of the flight controller, and the
//! goggles' own icons and texts around them.
//!
//! There are two screens, for 720 and for 1080 lines, each with everything on it.
//! Whoever draws holds LVGL's mutex. Another thread draws the characters of the
//! flight controller, because they arrive at any time.

mod font;
mod names;

use std::ffi::{c_char, c_int, c_void, CStr, CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Condvar, Mutex};

use crate::c;
use crate::driver::i2c;
use crate::ffi::{self, g_setting, g_source_info, rx_status};
use crate::lvgl::{rgb, Lock, Object};
use crate::osd_packets::{Cells, COLUMNS, ROWS};
use crate::shared::Shared;
use crate::ui::style;

const WHITE: ffi::lv_color_t = rgb(255, 255, 255);
const RED: ffi::lv_color_t = rgb(255, 32, 32);
/// Not quite black, as black is what the video shines through.
const BLACK: ffi::lv_color_t = rgb(1, 1, 1);
const ELEMENTS: usize = ffi::OSD_GOGGLE_NUM as usize;
const ANTENNAS: [ffi::osd_goggle_element_e; 4] =
    [ffi::OSD_GOGGLE_ANT0, ffi::OSD_GOGGLE_ANT1, ffi::OSD_GOGGLE_ANT2, ffi::OSD_GOGGLE_ANT3];
const TEMPERATURES: [ffi::osd_goggle_element_e; 3] =
    [ffi::OSD_GOGGLE_TEMP_TOP, ffi::OSD_GOGGLE_TEMP_LEFT, ffi::OSD_GOGGLE_TEMP_RIGHT];

/// The channel to show. With bit 7, the one that the dial has selected but not
/// yet switched to. Without, for how long the current one is still shown.
#[no_mangle]
static channel_osd_mode: Shared<u8> = Shared::new(0);
/// For how long to show that the transmitter was told to change its channel.
#[no_mangle]
static channel_osd_sent: Shared<u8> = Shared::new(0);
/// What the selected channel is. 0: the same as now, 1: HDZero, 2: analog, 3: both.
#[no_mangle]
static channel_osd_preview_proto: Shared<u8> = Shared::new(0);
/// And its band, or 0xff for the same as now.
#[no_mangle]
static channel_osd_preview_band: Shared<u8> = Shared::new(0xff);
/// While the pilot moves the elements: show those for analog video.
#[cfg(not(feature = "goggle"))]
#[no_mangle]
static osd_element_preview_analog: AtomicBool = AtomicBool::new(false);

/// Which screen is on: 1 for 1080 lines.
static LARGE: AtomicU8 = AtomicU8::new(0);
/// The app tries to find out what is sent on a channel.
static DETECTING: AtomicBool = AtomicBool::new(false);
static SCREENS: Shared<[Screen; 2]> = Shared::new([NO_SCREEN; 2]);
static CELLS: Mutex<[Vec<Cell>; 2]> = Mutex::new([Vec::new(), Vec::new()]);
static CHANGED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

#[derive(Clone, Copy)]
struct Screen {
    panel: Object,
    /// By the number that the setting has.
    elements: [Object; ELEMENTS],
    clock_format: Object,
    sent: Object,
}

const NO_SCREEN: Screen =
    Screen { panel: Object::NONE, elements: [Object::NONE; ELEMENTS], clock_format: Object::NONE, sent: Object::NONE };

/// A character of the flight controller, and what is there now.
struct Cell {
    object: Object,
    character: u16,
}

fn is_large() -> bool {
    LARGE.load(Relaxed) != 0
}

fn screen() -> Screen {
    SCREENS.get()[usize::from(is_large())]
}

/// Whether the pilot wants to see this one.
fn wanted(element: ffi::osd_goggle_element_e) -> bool {
    // SAFETY: a plain flag.
    unsafe { g_setting.osd.element[element as usize].show }
}

/// Where the pilot's own pictures can be, and those of the app.
fn roots() -> [PathBuf; 2] {
    extern "C" {
        fn path_extsd() -> *const c_char;
        fn path_app() -> *const c_char;
    }
    // SAFETY: C strings that never change.
    unsafe { [c::path(path_extsd()), c::path(path_app())] }
}

/// A file with a picture, for LVGL. One on the card goes first.
pub fn picture(name: &str, large: bool) -> CString {
    let name = format!("resource/OSD/GOGGLE/{}{name}", if large { "FHD/" } else { "" });
    let [card, app] = roots().map(|root| root.join(&name));
    let file = if card.exists() { card } else { app };
    CString::new([b"A:", file.as_os_str().as_bytes()].concat()).unwrap_or_default()
}

/// The same, if there is one.
pub fn existing_picture(name: &str, large: bool) -> Option<CString> {
    let file = picture(name, large);
    let path = Path::new(OsStr::from_bytes(file.as_bytes().get(2..)?));
    path.exists().then_some(file)
}

fn text(text: &str) -> CString {
    CString::new(text).unwrap_or_default()
}

/// Setting a new source reads the file again and starts the animation anew, and
/// a file that cannot be read crashes LVGL a little later. So only do it when it
/// is another one, for example from the card.
fn animate(object: Object, element: ffi::osd_goggle_element_e, name: &str) {
    static SHOWN: Mutex<[[Option<CString>; 2]; 2]> = Mutex::new([const { [const { None }; 2] }; 2]);
    let large = is_large();
    let file = picture(name, large);
    let mut shown = SHOWN.lock().unwrap();
    let shown = &mut shown[usize::from(large)][usize::from(element == ffi::OSD_GOGGLE_VRX_TEMP)];
    if shown.as_ref() != Some(&file) {
        object.set_animation(&file);
        *shown = Some(file);
    }
}

/// On for 400 ms, off for 400 ms, like the icon in the menu.
fn is_blinked_off() -> bool {
    // SAFETY: a plain number.
    unsafe { ffi::lv_tick_get() / 400 % 2 == 1 }
}

impl Screen {
    fn element(&self, element: ffi::osd_goggle_element_e) -> Object {
        self.elements[element as usize]
    }

    fn show(&self, element: ffi::osd_goggle_element_e, visible: bool) {
        self.element(element).show(visible);
    }

    fn set_picture(&self, element: ffi::osd_goggle_element_e, name: &str) {
        self.element(element).set_image_file(&picture(name, is_large()));
    }

    fn show_latency_lock(&self, visible: bool) {
        // SAFETY: a plain flag.
        let visible = visible && wanted(ffi::OSD_GOGGLE_LATENCY_LOCK) && unsafe { ffi::g_latency_locked };
        if visible {
            self.set_picture(ffi::OSD_GOGGLE_LATENCY_LOCK, "llock.bmp");
        }
        self.show(ffi::OSD_GOGGLE_LATENCY_LOCK, visible);
    }

    fn show_recording(&self, visible: bool) {
        const ELEMENT: ffi::osd_goggle_element_e = ffi::OSD_GOGGLE_SD_REC;
        if !visible || !wanted(ELEMENT) {
            return self.show(ELEMENT, false);
        }
        // SAFETY: plain flags.
        let (card, recording) = unsafe { (ffi::g_sdcard_enable && ffi::g_sdcard_ready, ffi::dvr_is_recording) };
        if !card {
            self.set_picture(ELEMENT, "noSdcard.bmp");
        } else if recording {
            self.set_picture(ELEMENT, "recording.bmp");
        }
        self.show(ELEMENT, !card || recording);
        if cfg!(not(feature = "boxpro")) {
            show_recording_over_hdmi(recording);
        }
    }

    fn show_battery_low(&self) {
        // SAFETY: plain numbers, and sound at any time.
        let visible = unsafe {
            match g_setting.power.warning_type {
                ffi::SETTING_POWER_WARNING_TYPE_BEEP => false,
                ffi::SETTING_POWER_WARNING_TYPE_GRADUAL => {
                    let level = ffi::battery_warn_level();
                    level >= ffi::BATTERY_WARN_SLOW && !(level >= ffi::BATTERY_WARN_RAPID && is_blinked_off())
                }
                _ => ffi::battery_is_low(),
            }
        };
        // SAFETY: as above.
        let visible = visible && wanted(ffi::OSD_GOGGLE_BATTERY_LOW) && unsafe { ffi::battery_alert_active() };
        if visible {
            animate(self.element(ffi::OSD_GOGGLE_BATTERY_LOW), ffi::OSD_GOGGLE_BATTERY_LOW, "lowBattery.gif");
        }
        self.show(ffi::OSD_GOGGLE_BATTERY_LOW, visible);
    }

    /// An almost empty battery is shown even if the pilot has switched all off with
    /// the dial, but not if this element is off in the menu.
    fn show_voltage(&self, visible: bool) {
        const ELEMENT: ffi::osd_goggle_element_e = ffi::OSD_GOGGLE_BATTERY_VOLTAGE;
        // SAFETY: a plain number, and sound at any time.
        let level = unsafe {
            (g_setting.power.warning_type == ffi::SETTING_POWER_WARNING_TYPE_GRADUAL).then(|| ffi::battery_warn_level())
        };
        let critical = level == Some(ffi::BATTERY_WARN_CRITICAL);
        if !wanted(ELEMENT) || !visible && !critical {
            return self.show(ELEMENT, false);
        }
        let object = self.element(ELEMENT);
        let mut voltage = [0; 128];
        // SAFETY: the C side reserves as much.
        unsafe { ffi::battery_get_voltage_str(voltage.as_mut_ptr()) };
        // SAFETY: it ends with a zero.
        object.set_text(unsafe { CStr::from_ptr(voltage.as_ptr()) });
        object.set_text_color(match level {
            Some(ffi::BATTERY_WARN_SUBTLE) => rgb(255, 191, 0),
            Some(ffi::BATTERY_WARN_SLOW) => rgb(255, 128, 0),
            Some(ffi::BATTERY_WARN_RAPID) => rgb(255, 0, 0),
            Some(ffi::BATTERY_WARN_CRITICAL) => rgb(220, 0, 0),
            Some(_) => WHITE,
            // SAFETY: sound at any time.
            None if unsafe { ffi::battery_is_low() } => rgb(255, 0, 0),
            None => WHITE,
        });
        object.show(!(critical && is_blinked_off()));
    }

    fn show_clock(&self, visible: bool) {
        let clock = Clock::now();
        let date = self.element(ffi::OSD_GOGGLE_CLOCK_DATE);
        let time = self.element(ffi::OSD_GOGGLE_CLOCK_TIME);
        let show = |object: Object, visible: bool, text: &[c_char]| {
            if visible {
                // SAFETY: it ends with a zero.
                object.set_text(unsafe { CStr::from_ptr(text.as_ptr()) });
                object.set_text_color(WHITE);
            }
            object.show(visible);
        };
        show(date, visible && wanted(ffi::OSD_GOGGLE_CLOCK_DATE), &clock.date);
        show(time, visible && wanted(ffi::OSD_GOGGLE_CLOCK_TIME), &clock.time);
        show(self.clock_format, visible && wanted(ffi::OSD_GOGGLE_CLOCK_TIME), &clock.format);
    }

    fn show_fan(&self, visible: bool) {
        let visible = visible && wanted(ffi::OSD_GOGGLE_TOPFAN_SPEED);
        if visible {
            // SAFETY: plain numbers.
            let (setting, speed) = unsafe { (g_setting.fans.top_speed, ffi::fan_speed.top) };
            if setting > 5 {
                return;
            }
            self.set_picture(ffi::OSD_GOGGLE_TOPFAN_SPEED, &format!("fan{speed}.bmp"));
        }
        self.show(ffi::OSD_GOGGLE_TOPFAN_SPEED, visible);
    }

    fn show_overheat(&self) {
        // SAFETY: a plain number.
        let visible = wanted(ffi::OSD_GOGGLE_VRX_TEMP) && unsafe { ffi::g_temperature.is_overheat } != 0;
        if visible {
            animate(self.element(ffi::OSD_GOGGLE_VRX_TEMP), ffi::OSD_GOGGLE_VRX_TEMP, "VrxTemp7.gif");
        }
        self.show(ffi::OSD_GOGGLE_VRX_TEMP, visible);
    }

    fn show_transmitter_heat(&self, visible: bool) {
        if visible {
            // SAFETY: a plain number.
            let heat = unsafe { ffi::vtxTempInfo };
            if heat & 0x80 != 0 {
                let level = (heat & 0xf).clamp(1, 8);
                self.set_picture(ffi::OSD_GOGGLE_VTX_TEMP, &format!("VtxTemp{level}.bmp"));
            } else {
                self.set_picture(ffi::OSD_GOGGLE_VTX_TEMP, "blank36x36.bmp");
            }
        }
        self.show(ffi::OSD_GOGGLE_VTX_TEMP, visible && wanted(ffi::OSD_GOGGLE_VTX_TEMP));
    }

    fn show_link_quality(&self, visible: bool) {
        let visible = visible && wanted(ffi::OSD_GOGGLE_VLQ);
        if visible {
            // SAFETY: plain numbers.
            let (quality, valid) =
                unsafe { (ffi::link_quality, rx_status[0].rx_valid != 0 || rx_status[1].rx_valid != 0) };
            if quality > 8 {
                return;
            }
            self.set_picture(ffi::OSD_GOGGLE_VLQ, &format!("VLQ{}.bmp", if valid { quality + 1 } else { 1 }));
        }
        self.show(ffi::OSD_GOGGLE_VLQ, visible);
    }

    fn show_antennas(&self, visible: bool) {
        for (index, element) in ANTENNAS.into_iter().enumerate() {
            // SAFETY: a plain number.
            let strength = unsafe { rx_status[index / 2].rx_rssi[1 - index % 2] };
            let bars = match strength {
                0..0x10 => 6,
                0x10..0x30 => 5,
                0x30..0x50 => 4,
                0x50..0x70 => 3,
                0x70..0x90 => 2,
                _ => 1,
            };
            self.set_picture(element, &format!("ant{bars}.bmp"));
            self.show(element, visible && wanted(element));
        }
    }

    fn show_channel(&self, visible: bool) {
        let object = self.element(ffi::OSD_GOGGLE_CHANNEL);
        if DETECTING.load(Relaxed) {
            object.set_text(c"  Detecting...  ");
            object.set_text_color(RED);
            object.set_background_opacity(255);
            return object.show(true);
        }
        // SAFETY: plain numbers.
        let (source, setting, scan) = unsafe { (g_source_info.source, g_setting.source, g_setting.scan.channel) };
        let is_hdzero = source == ffi::SOURCE_HDZERO;
        let band = setting.hdzero_band as u8;
        let name = |is_hdzero: bool, band: u8, channel: u8| {
            if is_hdzero { names::hdzero(band, channel) } else { names::analog(channel) }.to_string_lossy()
        };
        let mode = channel_osd_mode.get();
        if mode & 0x80 != 0 {
            let kind = channel_osd_preview_proto.get();
            let (is_hdzero, tag) = match kind {
                0 => (is_hdzero, ""),
                1 => (true, "/HDZ"),
                2 => (false, "/ANA"),
                3 => (true, "/Dual"), // Both have the same name.
                _ => (is_hdzero, if is_hdzero { "/HDZ" } else { "/ANA" }),
            };
            let band = Some(channel_osd_preview_band.get()).filter(|&band| band != 0xff).unwrap_or(band);
            object.set_background_opacity(255);
            object.set_text(&text(&format!("  To {}{tag}?  ", name(is_hdzero, band, mode & 0x7f))));
            object.set_text_color(RED);
            object.show(true);
        } else {
            let channel = match source {
                ffi::SOURCE_HDZERO => Some(scan as u8),
                // An external module has its own controls, and does not tell its
                // channel. The mode for both protocols uses the receiver inside.
                ffi::SOURCE_AV_MODULE if cfg!(feature = "goggle2") => {
                    (setting.auto_protocol_detect || !is_module_external()).then_some(setting.analog_channel)
                }
                ffi::SOURCE_AV_MODULE if cfg!(feature = "boxpro") => Some(setting.analog_channel),
                _ => None,
            };
            let channel = channel.filter(|_| visible);
            if channel.is_some() {
                object.set_background_opacity(0);
            }
            let channel = channel.filter(|_| mode != 0 && wanted(ffi::OSD_GOGGLE_CHANNEL));
            if let Some(channel) = channel {
                object.set_text(&text(&format!("CH:{}", name(is_hdzero, band, channel & 0x7f))));
                object.set_text_color(WHITE);
            }
            object.show(channel.is_some());
        }
        self.show_sent();
    }

    /// After the transmitter was really told, whether or not channels are shown.
    fn show_sent(&self) {
        if channel_osd_sent.get() != 0 {
            // SAFETY: plain numbers.
            let (source, setting, scan, style) = unsafe {
                (g_source_info.source, g_setting.source, g_setting.scan.channel, g_setting.elrs.vtx_sent_style)
            };
            if u32::from(style) == ffi::SETTING_VTX_SENT_STYLE_SUBTLE {
                self.sent.set_text(c"VTX SENT");
                self.sent.set_background_opacity(0);
                self.sent.set_text_color(rgb(0, 0xb0, 0));
            } else {
                let name = if source == ffi::SOURCE_HDZERO {
                    names::hdzero(setting.hdzero_band as u8, scan as u8 & 0x7f)
                } else {
                    names::analog(setting.analog_channel & 0x7f)
                };
                self.sent.set_text(&text(&format!("  {}  VTX SENT  ", name.to_string_lossy())));
                self.sent.set_background_opacity(255);
                self.sent.set_text_color(rgb(0, 0xff, 0));
            }
        }
        self.sent.show(channel_osd_sent.get() != 0);
    }

    fn show_temperatures(&self) {
        // SAFETY: plain numbers.
        let (fans, heat) = unsafe { (ffi::fan_speed, ffi::g_temperature) };
        let values = [("T", fans.top, heat.top), ("L", fans.left, heat.left), ("R", fans.right, heat.right)];
        for (element, (name, fan, heat)) in TEMPERATURES.into_iter().zip(values) {
            self.element(element).set_text(&text(&format!("{name}:{fan}-{}", heat / 10)));
        }
    }

    /// The pilot moves the elements in the menu: show all of them, with something
    /// in them.
    fn show_for_editing(&self) {
        self.show_voltage(true);
        self.show_clock(true);
        for (element, name) in [
            (ffi::OSD_GOGGLE_VTX_TEMP, "VtxTemp1.bmp"),
            (ffi::OSD_GOGGLE_ANT0, "ant2.bmp"),
            (ffi::OSD_GOGGLE_ANT1, "ant3.bmp"),
            (ffi::OSD_GOGGLE_ANT2, "ant4.bmp"),
            (ffi::OSD_GOGGLE_ANT3, "ant5.bmp"),
            (ffi::OSD_GOGGLE_SD_REC, "recording.bmp"),
            (ffi::OSD_GOGGLE_VLQ, "VLQ9.bmp"),
            (ffi::OSD_GOGGLE_TOPFAN_SPEED, "fan5.bmp"),
        ] {
            self.set_picture(element, name);
        }
        #[cfg(not(feature = "goggle"))]
        let is_analog = osd_element_preview_analog.load(Relaxed);
        #[cfg(feature = "goggle")]
        let is_analog = false;
        for element in 0..ELEMENTS as u32 {
            let applies = match element {
                ffi::OSD_GOGGLE_VTX_TEMP
                | ffi::OSD_GOGGLE_VLQ
                | ffi::OSD_GOGGLE_ANT0
                | ffi::OSD_GOGGLE_ANT1
                | ffi::OSD_GOGGLE_ANT2
                | ffi::OSD_GOGGLE_ANT3 => !is_analog,
                ffi::OSD_GOGGLE_ANALOG_RSSI => continue,
                _ => true,
            };
            self.show(element, applies && wanted(element));
        }
        self.clock_format.show(wanted(ffi::OSD_GOGGLE_CLOCK_TIME));
        let bar = strength_bar();
        if is_analog && wanted(ffi::OSD_GOGGLE_ANALOG_RSSI) {
            bar.set_value(75);
        }
        bar.show(is_analog && wanted(ffi::OSD_GOGGLE_ANALOG_RSSI));
    }

    fn place(&self, large: bool) {
        for element in 0..ELEMENTS as u32 {
            if element != ffi::OSD_GOGGLE_ANALOG_RSSI {
                place(self.element(element), element, large, 0);
            }
        }
        place(self.clock_format, ffi::OSD_GOGGLE_CLOCK_TIME, large, font::clock_format_offset(large));
        place(strength_bar(), ffi::OSD_GOGGLE_ANALOG_RSSI, false, 0);
    }
}

fn is_module_external() -> bool {
    // SAFETY: a plain number.
    unsafe { g_setting.source.analog_module == ffi::SETTING_SOURCES_ANALOG_MODULE_EXTERNAL }
}

/// Move something to where the setting wants it. Settings are for 720 lines.
fn place(object: Object, element: ffi::osd_goggle_element_e, large: bool, right: i32) {
    // SAFETY: plain numbers.
    let (position, mode) = unsafe { (g_setting.osd.element[element as usize].position, g_setting.osd.embedded_mode) };
    let position = if mode == ffi::EMBEDDED_16x9 { position.mode_16_9 } else { position.mode_4_3 };
    let scale = |length: i32| if large { length + (length >> 1) } else { length };
    object.set_position(scale(position.x + right), scale(position.y));
}

struct Clock {
    date: [c_char; 32],
    time: [c_char; 32],
    format: [c_char; 8],
}

impl Clock {
    fn now() -> Self {
        let mut clock = Self { date: [0; 32], time: [0; 32], format: [0; 8] };
        let Self { date, time, format } = &mut clock;
        // SAFETY: with the sizes of the buffers.
        unsafe {
            ffi::rtc_get_clock_osd_str(
                date.as_mut_ptr(),
                date.len() as _,
                time.as_mut_ptr(),
                time.len() as _,
                format.as_mut_ptr(),
                format.len() as _,
            );
        }
        clock
    }
}

/// How strong the analog signal is. There is one, on the screen with 720 lines.
fn strength_bar() -> Object {
    SCREENS.get()[0].element(ffi::OSD_GOGGLE_ANALOG_RSSI)
}

fn show_strength(visible: bool) {
    let bar = strength_bar();
    let visible = visible && wanted(ffi::OSD_GOGGLE_ANALOG_RSSI);
    #[cfg(not(feature = "goggle"))]
    if visible {
        // SAFETY: plain numbers.
        let (strength, range) = unsafe { (ffi::rtc6715.rssi, g_setting.analog_rssi) };
        let (low, high) = (i32::from(range.calib_min), i32::from(range.calib_max));
        bar.set_value(match strength {
            _ if low == high => 0,
            _ if strength <= low => 0,
            _ if strength >= high => 100,
            _ => (strength - low) * 100 / (high - low),
        });
    }
    bar.show(visible);
}

/// With HDMI in there is no overlay. But the FPGA can draw a small square.
fn show_recording_over_hdmi(recording: bool) {
    static SHOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: a plain number.
    let recording = recording && unsafe { g_source_info.source } == ffi::SOURCE_HDMI_IN;
    if SHOWN.swap(recording, Relaxed) != recording {
        let register = i2c::FPGA.read(0x8d);
        i2c::FPGA.write(0x8d, register & 0xfe | u8::from(recording));
    }
}

fn create(root: Object) {
    let mut screens = [NO_SCREEN; 2];
    root.never_scroll();
    let small = (ffi::DRAW_HOR_RES_HD, ffi::DRAW_VER_RES_HD);
    // The BoxPro has no screen with 1080 lines.
    let large = if cfg!(feature = "boxpro") { small } else { (ffi::DRAW_HOR_RES_FHD, ffi::DRAW_VER_RES_FHD) };
    for (screen, (width, height)) in screens.iter_mut().zip([small, large]) {
        screen.panel = root.panel();
        screen.panel.never_scroll();
        screen.panel.set_size(width as i32, height as i32);
        screen.panel.show(false);
        screen.panel.add_style(&style::OSD, 0);
    }
    for (large, screen) in [false, true].into_iter().zip(&mut screens) {
        CELLS.lock().unwrap()[usize::from(large)] = create_cells(screen.panel, large);
        if cfg!(not(feature = "goggle")) && !large {
            screen.elements[ffi::OSD_GOGGLE_ANALOG_RSSI as usize] = create_strength_bar(screen.panel);
        }
        create_elements(screen, large);
    }
    SCREENS.set(screens);
}

fn create_cells(panel: Object, large: bool) -> Vec<Cell> {
    let (width, height) = font::SIZES[usize::from(large)];
    let (width, height) = (width as i32, height as i32);
    let (left, top) = if large && cfg!(not(feature = "boxpro")) { (30, 60) } else { (20, 40) };
    let create = |index: usize| {
        let (row, column) = ((index / COLUMNS) as i32, (index % COLUMNS) as i32);
        let object = panel.image();
        object.set_size(width, height);
        object.set_position(left + column * width, top + row * height);
        Cell { object, character: 0 }
    };
    (0..ROWS * COLUMNS).map(create).collect()
}

fn create_strength_bar(panel: Object) -> Object {
    let bar = panel.bar();
    bar.set_size(128, 16);
    place(bar, ffi::OSD_GOGGLE_ANALOG_RSSI, false, 0);
    bar.set_value(75);
    bar.set_border(2, rgb(0x20, 0x20, 0x20));
    bar.set_padding(2);
    bar.set_corner_radius(0);
    bar.set_background(rgb(0x40, 0x40, 0x40));
    bar.set_background_opacity(255);
    bar.set_filling(rgb(0, 0xff, 0));
    bar.show(false);
    bar
}

fn create_elements(screen: &mut Screen, large: bool) {
    let panel = screen.panel;
    let size = if large { 54 } else { 36 };
    // The first pictures are the small ones on both screens.
    let image = |element, name: &str| {
        let object = panel.image();
        object.set_image_file(&picture(name, false));
        object.set_size(size, size);
        place(object, element, large, 0);
        object
    };
    let animation = |element, name: &str| {
        let object = panel.animation();
        object.set_animation(&picture(name, false));
        object.set_size(size, size);
        place(object, element, large, 0);
        object
    };
    let label = |element, text: &CStr, right| {
        let object = panel.label();
        object.set_text(text);
        place(object, element, large, right);
        object.set_text_color(WHITE);
        object.set_font(font::for_labels());
        object
    };
    let boxed = |element, text: &CStr, right| {
        let object = label(element, text, right);
        object.set_background(BLACK);
        object
    };
    let clock = Clock::now();
    // SAFETY: they end with a zero.
    let [date, time, format] =
        unsafe { [clock.date.as_ptr(), clock.time.as_ptr(), clock.format.as_ptr()].map(|text| CStr::from_ptr(text)) };

    let mut add = |element: ffi::osd_goggle_element_e, object| screen.elements[element as usize] = object;
    add(ffi::OSD_GOGGLE_TOPFAN_SPEED, image(ffi::OSD_GOGGLE_TOPFAN_SPEED, "fan1.bmp"));
    add(ffi::OSD_GOGGLE_VTX_TEMP, image(ffi::OSD_GOGGLE_VTX_TEMP, "VtxTemp1.bmp"));
    add(ffi::OSD_GOGGLE_BATTERY_LOW, animation(ffi::OSD_GOGGLE_BATTERY_LOW, "lowBattery.gif"));
    add(ffi::OSD_GOGGLE_BATTERY_VOLTAGE, boxed(ffi::OSD_GOGGLE_BATTERY_VOLTAGE, c"1S 0.0V", 0));
    add(ffi::OSD_GOGGLE_VRX_TEMP, animation(ffi::OSD_GOGGLE_VRX_TEMP, "VrxTemp7.gif"));
    add(ffi::OSD_GOGGLE_LATENCY_LOCK, image(ffi::OSD_GOGGLE_LATENCY_LOCK, "llock.bmp"));
    add(ffi::OSD_GOGGLE_CLOCK_DATE, boxed(ffi::OSD_GOGGLE_CLOCK_DATE, date, 0));
    add(ffi::OSD_GOGGLE_CLOCK_TIME, boxed(ffi::OSD_GOGGLE_CLOCK_TIME, time, 0));
    let clock_format = boxed(ffi::OSD_GOGGLE_CLOCK_TIME, format, font::clock_format_offset(false));
    let channel = boxed(ffi::OSD_GOGGLE_CHANNEL, c"CH:-- ", 0);
    channel.set_corner_radius(50);
    channel_osd_mode.set(0);
    add(ffi::OSD_GOGGLE_CHANNEL, channel);
    let sent = boxed(ffi::OSD_GOGGLE_CHANNEL, c"", 0);
    sent.set_background_opacity(255);
    sent.set_corner_radius(50);
    sent.set_text_color(rgb(0, 0xff, 0));
    sent.center_top(if large { 90 } else { 60 });
    sent.show(false);
    add(ffi::OSD_GOGGLE_SD_REC, image(ffi::OSD_GOGGLE_SD_REC, "noSdcard.bmp"));
    add(ffi::OSD_GOGGLE_VLQ, image(ffi::OSD_GOGGLE_VLQ, "VLQ1.bmp"));
    for element in ANTENNAS {
        add(element, image(element, "ant1.bmp"));
    }
    // SAFETY: a plain flag.
    if unsafe { g_setting.storage.selftest } {
        add(ffi::OSD_GOGGLE_TEMP_TOP, label(ffi::OSD_GOGGLE_TEMP_TOP, c"TOP:-.- oC", 0));
        if cfg!(not(feature = "boxpro")) {
            add(ffi::OSD_GOGGLE_TEMP_LEFT, label(ffi::OSD_GOGGLE_TEMP_LEFT, c"LEFT:-.- oC", 0));
            add(ffi::OSD_GOGGLE_TEMP_RIGHT, label(ffi::OSD_GOGGLE_TEMP_RIGHT, c"RIGHT:-.- oC", 0));
        }
    }
    screen.clock_format = clock_format;
    screen.sent = sent;
}

/// Before the other threads.
fn load_fonts() {
    font::load_fc_osd_font(0);
    font::load_fc_osd_font(1);
}

static FONTS: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// Read them while the goggles do something else. `osd_init` waits for it.
#[no_mangle]
extern "C" fn osd_load_fonts() {
    *FONTS.lock().unwrap() = Some(std::thread::spawn(load_fonts));
}

#[no_mangle]
extern "C" fn osd_init() -> c_int {
    LARGE.store(0, Relaxed);
    if let Some(fonts) = FONTS.lock().unwrap().take() {
        let _ = fonts.join();
    } else {
        load_fonts();
    }
    let _lock = Lock::new();
    create(Object::screen());
    0
}

/// Which of the screens is on. `osd_show` shows it.
#[no_mangle]
extern "C" fn osd_fhd(large: u8) {
    LARGE.store(u8::from(large != 0), Relaxed);
}

static IS_SHOWN: AtomicBool = AtomicBool::new(false);

/// Whether it covers the menu, as it does over a video.
pub fn is_shown() -> bool {
    IS_SHOWN.load(Relaxed)
}

#[no_mangle]
extern "C" fn osd_show(visible: bool) {
    IS_SHOWN.store(visible, Relaxed);
    if visible {
        screen().panel.show(true);
    } else {
        SCREENS.get().iter().for_each(|screen| screen.panel.show(false));
    }
}

#[no_mangle]
extern "C" fn osd_toggle() {
    // SAFETY: a plain flag, and C strings.
    unsafe {
        let visible = !g_setting.osd.is_visible;
        g_setting.osd.is_visible = visible;
        if visible {
            channel_osd_mode.set(ffi::CHANNEL_SHOWTIME as u8);
        }
        ffi::settings_put_bool(c"osd".as_ptr().cast_mut(), c"is_visible".as_ptr().cast_mut(), visible);
    }
}

/// After a change of the settings.
#[no_mangle]
extern "C" fn osd_update_element_positions() {
    screen().place(is_large());
}

/// Forget the texts of the flight controller and of the backpack.
#[no_mangle]
extern "C" fn osd_clear() -> c_int {
    // SAFETY: any thread may call them.
    unsafe {
        ffi::clear_screen();
        ffi::elrs_clear_osd();
    }
    osd_signal_update();
    0
}

#[no_mangle]
extern "C" fn osd_is_detecting() -> bool {
    DETECTING.load(Relaxed)
}

/// Say that the app looks for a signal. The dial does nothing meanwhile. It is on
/// the screen when this returns, as the caller may then be busy for long. Call it
/// with LVGL's mutex.
#[no_mangle]
extern "C" fn osd_detecting_show(on: bool) {
    DETECTING.store(on, Relaxed);
    screen().show_channel(true);
    // SAFETY: with LVGL's mutex, as was promised.
    unsafe { ffi::lv_refr_now(std::ptr::null_mut()) };
}

/// A new camera has another size than the last.
fn change_size() -> bool {
    // SAFETY: a plain number, and all this belongs to the main thread.
    unsafe {
        if ffi::fhd_req == 0 {
            return false;
        }
        osd_show(false);
        if ffi::fhd_req == 1 && cfg!(not(feature = "boxpro")) {
            ffi::lvgl_switch_to_1080p();
            osd_fhd(1);
        } else {
            ffi::lvgl_switch_to_720p();
            osd_fhd(0);
        }
        osd_clear();
        osd_show(true);
        ffi::lv_timer_handler();
        ffi::fhd_req = 0;
    }
    true
}

/// How many rounds of the main loop without a packet before old texts go away.
const PACKET_WAIT: c_int = 200;

/// Called in each round of the main loop.
#[no_mangle]
extern "C" fn osd_hdzero_update() {
    use std::sync::atomic::AtomicI32;
    extern "C" {
        static g_osd_update_cnt: AtomicI32;
        /// Counts the rounds of the main loop.
        static mut gif_cnt: c_int;
    }
    // SAFETY: the driver sets it to 0 for each packet.
    let rounds = unsafe { &g_osd_update_cnt };
    let waited = rounds.load(Relaxed);
    if waited == PACKET_WAIT {
        osd_clear();
    }
    if waited <= PACKET_WAIT {
        rounds.fetch_add(1, Relaxed);
    }
    if change_size() {
        return;
    }

    let screen = screen();
    // SAFETY: plain numbers.
    let (state, visible, source, selftest, sometimes) = unsafe {
        (
            ffi::g_app_state,
            g_setting.osd.is_visible,
            g_source_info.source,
            g_setting.storage.selftest,
            gif_cnt % 10 == 0,
        )
    };
    if state == ffi::APP_STATE_OSD_ELEMENT_PREV {
        return screen.show_for_editing();
    }
    let is_hdzero = visible && source == ffi::SOURCE_HDZERO;
    let is_analog = visible && source == ffi::SOURCE_AV_MODULE && cfg!(not(feature = "goggle"));
    screen.show_recording(visible);
    screen.show_latency_lock(visible);
    screen.show_fan(visible);
    screen.show_voltage(visible);
    screen.show_clock(visible);
    if sometimes {
        screen.show_overheat();
        screen.show_battery_low();
    }
    screen.show_transmitter_heat(is_hdzero);
    screen.show_channel(is_hdzero || is_analog);
    screen.show_link_quality(is_hdzero);
    // SAFETY: a plain flag.
    let both = unsafe { g_setting.source.auto_protocol_detect };
    // The receiver inside does not know how strong the signal of a module is.
    show_strength(is_analog && (both || !is_module_external()));
    screen.show_antennas(is_hdzero);
    if selftest {
        screen.show_temperatures();
    }
}

/// # Safety
/// `buffer` must have room for 128 bytes, and `name` must be a C string.
#[no_mangle]
unsafe extern "C" fn osd_resource_path(buffer: *mut c_char, name: *const c_char, size: ffi::osd_resource_t) {
    // SAFETY: promised by the caller.
    unsafe {
        let name = CStr::from_ptr(name).to_string_lossy();
        let file = picture(&name, size == ffi::OSD_RESOURCE_1080);
        c::put(buffer, 128, &file.to_string_lossy());
    }
}

/// There are new texts of the flight controller or the backpack.
#[no_mangle]
extern "C" fn osd_signal_update() {
    *CHANGED.0.lock().unwrap() = true;
    CHANGED.1.notify_one();
}

/// Draws those texts.
#[no_mangle]
extern "C" fn thread_osd(_: *mut c_void) -> *mut c_void {
    loop {
        {
            let mut changed = CHANGED.0.lock().unwrap();
            while !std::mem::take(&mut *changed) {
                changed = CHANGED.1.wait(changed).unwrap();
            }
        }
        // SAFETY: tables of plain numbers.
        let [flight, backpack]: [Cells; 2] = unsafe { [ffi::fc_osd, ffi::elrs_osd] };
        let characters = flight.as_flattened().iter().zip(backpack.as_flattened());
        let characters = characters.map(|(&flight, &backpack)| if flight == b' '.into() { backpack } else { flight });
        let _lock = Lock::new();
        let large = is_large();
        for (cell, character) in CELLS.lock().unwrap()[usize::from(large)].iter_mut().zip(characters) {
            if cell.character != character {
                cell.character = character;
                if let Some(glyph) = font::glyph(large, character) {
                    cell.object.set_image(glyph);
                }
            }
        }
    }
}

/// Some texts as from Betaflight, to see the overlay without a flight controller.
#[cfg(feature = "emulator")]
pub fn show_example() {
    let mut screen = crate::osd_packets::NO_CELLS;
    for (row, column, text) in [
        (0, 1, "16.8V"),
        (0, 22, "05:23"),
        (0, 43, "RSSI 98"),
        (1, 1, "12.4A"),
        (1, 45, "LQ 99"),
        (8, 1, "ALT  42M"),
        (8, 24, "-+-"),
        (8, 44, "58 KMH"),
        (16, 1, "THR  42%"),
        (16, 23, "ACRO"),
        (16, 42, "1250MAH"),
        (17, 1, "GPS 12"),
        (17, 20, "HOME  128M"),
        (17, 46, "REC"),
    ] {
        for (cell, character) in screen[row][column..].iter_mut().zip(text.bytes()) {
            *cell = character.into();
        }
    }
    // SAFETY: a table of plain numbers.
    unsafe {
        ffi::fc_osd = screen;
        ffi::link_quality = 8;
    }
    osd_signal_update();
}
