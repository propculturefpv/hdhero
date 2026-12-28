//! Brightness and colors, changed over the video so that the pilot sees what
//! they do.

use std::ffi::CStr;

use super::app::{self, save_setting, set_setting, setting};
use super::look;
use crate::ffi::{self, lv_color_t, setting_image_source_t, setting_image_video_t};
use crate::language::tr;
use crate::log::{error, info};
use crate::lvgl::{rgb, Object};
use crate::settings;
use crate::shared::Shared;

const WIDTH: usize = 430;
const HEIGHT: usize = 190;
const X: i16 = 30;
const Y: i16 = 5;
const ROW_HEIGHT: i16 = 25;
/// Where the line of a slider starts and ends, how wide its knob is, and where
/// the number starts.
const LINE: (i16, i16) = (170, 350);
const KNOB: i16 = 5;
const NUMBER_X: i16 = X + 340;

const BACKGROUND: lv_color_t = rgb(0x26, 0x26, 0x26);
const OTHER: lv_color_t = rgb(0x80, 0x80, 0x80);
const SELECTED: lv_color_t = rgb(254, 254, 254);
const CHANGING: lv_color_t = rgb(0, 255, 0);

/// It is visible.
#[no_mangle]
pub static g_bShowIMS: Shared<bool> = Shared::new(false);

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Source,
    Panel,
    Brightness,
    Saturation,
    Contrast,
    AutoOff,
    Back,
    Reset,
}
use Item::*;

const ITEMS: [Item; 8] = [Source, Panel, Brightness, Saturation, Contrast, AutoOff, Back, Reset];

impl Item {
    /// The largest value, for a slider.
    fn most(self) -> Option<i16> {
        Some(match self {
            Panel => 12,
            Brightness => 78,
            Saturation | Contrast => 47,
            AutoOff => 4,
            Source | Back | Reset => return None,
        })
    }
}

#[derive(Clone, Copy)]
struct Overlay {
    canvas: Object,
    selected: usize,
    /// The dial changes the selected one.
    is_changing: bool,
    /// By `Item`. Those without a slider have none.
    values: [i16; ITEMS.len()],
    /// `SETTING_IMAGE_SOURCE_*`: whose settings are shown, and what is on the
    /// screen. They differ until the pilot confirms another source.
    source: setting_image_source_t,
    active: setting_image_source_t,
    /// Which of the two analog inputs it was.
    is_av_in: bool,
    /// Until HDZero is there, which takes seconds.
    is_loading: bool,
}

static OVERLAY: Shared<Overlay> = Shared::new(Overlay {
    canvas: Object::NONE,
    selected: 0,
    is_changing: false,
    values: [0; ITEMS.len()],
    source: ffi::SETTING_IMAGE_SOURCE_HDZERO,
    active: ffi::SETTING_IMAGE_SOURCE_HDZERO,
    is_av_in: false,
    is_loading: false,
});
static PIXELS: Shared<[lv_color_t; WIDTH * HEIGHT]> = Shared::new([lv_color_t { full: 0 }; WIDTH * HEIGHT]);

fn video_settings(source: setting_image_source_t) -> setting_image_video_t {
    // SAFETY: a pointer into the settings.
    unsafe { ffi::settings_image_video(source).read_volatile() }
}

#[no_mangle]
extern "C" fn ims_init() {
    let canvas = Object::screen().canvas(&PIXELS, WIDTH, HEIGHT);
    canvas.never_scroll();
    canvas.align(ffi::LV_ALIGN_BOTTOM_MID as _, 0, 0);
    canvas.show(false);
    OVERLAY.update(|overlay| overlay.canvas = canvas);
    g_bShowIMS.set(false);
    set_source(ffi::SETTING_IMAGE_SOURCE_HDZERO);
}

/// Show the settings of this source, with nothing changed yet.
fn show_settings(source: setting_image_source_t) {
    let video = video_settings(source);
    let mut values = [0; ITEMS.len()];
    values[Panel as usize] = setting!(image.oled).into();
    values[Brightness as usize] = video.brightness.into();
    values[Saturation as usize] = video.saturation.into();
    values[Contrast as usize] = video.contrast.into();
    values[AutoOff as usize] = setting!(image.auto_off).into();
    OVERLAY.update(|overlay| {
        overlay.values = values;
        overlay.source = source;
        overlay.selected = Source as _;
    });
}

/// This source is on the screen now.
fn set_source(source: setting_image_source_t) {
    let shown = app::source();
    OVERLAY.update(|overlay| {
        if source == ffi::SETTING_IMAGE_SOURCE_ANALOG && [ffi::SOURCE_AV_IN, ffi::SOURCE_AV_MODULE].contains(&shown) {
            overlay.is_av_in = shown == ffi::SOURCE_AV_IN;
        }
        overlay.active = source;
        overlay.is_changing = false;
    });
    show_settings(source);
    image_settings_apply(source);
}

/// Enter with this source.
pub fn open(source: setting_image_source_t) {
    set_source(source);
}

fn set_panel(brightness: i16) {
    // SAFETY: LVGL's mutex is held.
    unsafe {
        if let Some(set) = (&raw const ffi::screen.brightness).read() {
            set(brightness as _);
        }
    }
}

#[no_mangle]
extern "C" fn image_settings_apply(source: setting_image_source_t) {
    let video = video_settings(source);
    set_panel(setting!(image.oled).into());
    // SAFETY: as above.
    unsafe {
        ffi::Set_Brightness(video.brightness);
        ffi::Set_Saturation(video.saturation);
        ffi::Set_Contrast(video.contrast);
    }
}

fn save_video(source: setting_image_source_t, video: setting_image_video_t) {
    let names = if source == ffi::SETTING_IMAGE_SOURCE_ANALOG {
        [c"analog_brightness", c"analog_saturation", c"analog_contrast"]
    } else {
        [c"hdzero_brightness", c"hdzero_saturation", c"hdzero_contrast"]
    };
    // Older firmware has only one setting for both.
    let old_names: [&CStr; 3] = [c"brightness", c"saturation", c"contrast"];
    for names in [names, old_names] {
        for (name, value) in names.into_iter().zip([video.brightness, video.saturation, video.contrast]) {
            settings::save(c"image", name, value.into());
        }
    }
}

#[no_mangle]
extern "C" fn ims_save() {
    let Overlay { values, source, .. } = OVERLAY.get();
    let value = |item: Item| values[item as usize] as u8;
    save_setting!(image.oled = value(Panel));
    save_setting!(image.auto_off = value(AutoOff));
    let video = setting_image_video_t {
        brightness: value(Brightness),
        saturation: value(Saturation),
        contrast: value(Contrast),
    };
    // SAFETY: a pointer into the settings.
    unsafe { ffi::settings_image_video(source).write_volatile(video) };
    save_video(source, video);
    image_settings_apply(source);
    // SAFETY: LVGL's mutex is held.
    unsafe { ffi::osd_update_element_positions() };
}

/// The main loop calls it all the time.
#[no_mangle]
extern "C" fn ims_update() {
    let overlay = OVERLAY.get();
    overlay.canvas.show(g_bShowIMS.get());
    if g_bShowIMS.get() {
        overlay.canvas.fill_canvas(BACKGROUND);
        for item in ITEMS {
            overlay.draw(item);
        }
    }
}

impl Overlay {
    fn draw(&self, item: Item) {
        let is_selected = item as usize == self.selected;
        let color = match (is_selected, self.is_changing) {
            (false, _) => OTHER,
            (true, false) => SELECTED,
            (true, true) => CHANGING,
        };
        // Reset is next to Back.
        let (x, row) = if item == Reset { (X + 200, Back as i16) } else { (X, item as i16) };
        let y = Y + row * ROW_HEIGHT;
        let text = |x, text: &str, color| self.canvas.draw_text((x, y), text, look::note_font(), color);
        let title = match item {
            Source if self.source == ffi::SETTING_IMAGE_SOURCE_ANALOG => format!("{}: {}", tr("Source"), tr("Analog")),
            Source => format!("{}: {}", tr("Source"), tr("HDZero")),
            Panel => format!("{}:", tr("Panel")),
            Brightness => format!("{}:", tr("Brightness")),
            Saturation => format!("{}:", tr("Saturation")),
            Contrast => format!("{}:", tr("Contrast")),
            AutoOff => format!("Panel {}:", tr("Auto Off")),
            Back => format!("< {}", tr("Back")),
            Reset => tr("Reset All").to_string(),
        };
        let Some(most) = item.most() else {
            text(x, &title, color);
            if item == Source && self.is_loading {
                text(x + 190, "Loading...", CHANGING);
            }
            return;
        };

        let text_color = if is_selected { SELECTED } else { OTHER };
        text(x, &title, text_color);
        let value = self.values[item as usize];
        let number = match (item, value) {
            (AutoOff, 4) => tr("Never").to_string(),
            (AutoOff, _) => format!("{} {}", value * 2 + 1, tr("min")),
            _ => value.to_string(),
        };
        text(NUMBER_X, &number, text_color);
        let line = |from, to, width| self.canvas.draw_line((from, to), y + 6, width, color);
        line(LINE.0, LINE.1, 3);
        let knob = LINE.0 + value * (LINE.1 - LINE.0 - KNOB) / most;
        line(knob, knob + KNOB, 12);
    }
}

/// Look at the settings of the other source, before switching to it.
fn show_other_source() {
    let Overlay { source, active, .. } = OVERLAY.get();
    if source == active {
        ims_save();
    }
    show_settings(if source == ffi::SETTING_IMAGE_SOURCE_HDZERO {
        ffi::SETTING_IMAGE_SOURCE_ANALOG
    } else {
        ffi::SETTING_IMAGE_SOURCE_HDZERO
    });
}

fn show_loading(is_loading: bool) {
    OVERLAY.update(|overlay| overlay.is_loading = is_loading);
    ims_update();
    app::draw();
}

/// The dial was pressed on the source: switch to it.
fn confirm_source() {
    let Overlay { source, active, is_av_in, .. } = OVERLAY.get();
    if source != active {
        let is_hdzero = source == ffi::SETTING_IMAGE_SOURCE_HDZERO;
        if is_hdzero {
            show_loading(true);
        }
        // SAFETY: LVGL's mutex is held.
        unsafe {
            let shown = if is_hdzero {
                ffi::app_switch_to_hdzero(true);
                ffi::SOURCE_HDZERO
            } else {
                ffi::app_switch_to_analog(is_av_in);
                if is_av_in {
                    ffi::SOURCE_AV_IN
                } else {
                    ffi::SOURCE_AV_MODULE
                }
            };
            (&raw mut ffi::g_source_info.source).write_volatile(shown);
        }
        app::go_to(ffi::APP_STATE_IMS);
        set_source(source);
        if is_hdzero {
            show_loading(false);
        }
    }
    OVERLAY.update(|overlay| overlay.is_changing = false);
}

/// Of both sources.
fn reset() {
    // SAFETY: a table.
    let new = unsafe { ffi::g_setting_defaults.image };
    set_setting!(image.analog = new.analog);
    set_setting!(image.hdzero = new.hdzero);
    save_video(ffi::SETTING_IMAGE_SOURCE_ANALOG, new.analog);
    save_video(ffi::SETTING_IMAGE_SOURCE_HDZERO, new.hdzero);
    OVERLAY.update(|overlay| {
        let video = if overlay.source == ffi::SETTING_IMAGE_SOURCE_ANALOG { new.analog } else { new.hdzero };
        let numbers = [new.oled, video.brightness, video.saturation, video.contrast, new.auto_off];
        for (value, number) in overlay.values[Panel as usize..].iter_mut().zip(numbers) {
            *value = number.into();
        }
    });
    ims_save();
}

/// The dial was turned or pressed. 1 if the pilot is done.
#[no_mangle]
extern "C" fn ims_key(key: u8) -> u8 {
    let Overlay { selected, is_changing, .. } = OVERLAY.get();
    info!("ims_key key: {key} state: {} selection: {selected}", 1 + u8::from(is_changing));
    let item = ITEMS[selected];
    let is_click = u32::from(key) == ffi::DIAL_KEY_CLICK;
    let step = app::step(key);
    if !is_click && step == 0 {
        error!("ims_key unhandled key {key}");
        return 0;
    }
    g_bShowIMS.set(true);

    if is_changing {
        match item {
            Source if is_click => confirm_source(),
            Source => show_other_source(),
            _ => change(item, step as _),
        }
        return 0;
    }
    match item {
        // Up goes down the list.
        _ if !is_click => OVERLAY.update(|overlay| {
            overlay.selected = (selected as i32 - step).rem_euclid(ITEMS.len() as _) as _;
        }),
        Back => {
            g_bShowIMS.set(false);
            ims_save();
            return 1;
        }
        Reset => reset(),
        _ => OVERLAY.update(|overlay| overlay.is_changing = true),
    }
    0
}

/// By one step, or not at all if the dial was pressed: then this is the value.
fn change(item: Item, step: i16) {
    let mut value = 0;
    OVERLAY.update(|overlay| {
        let place = &mut overlay.values[item as usize];
        *place = (*place + step).clamp(0, item.most().unwrap_or(0));
        value = *place;
        overlay.is_changing = step != 0;
    });
    // SAFETY, for all three: LVGL's mutex is held.
    match item {
        Panel => set_panel(value),
        Brightness => unsafe { ffi::Set_Brightness(value as _) },
        Saturation => unsafe { ffi::Set_Saturation(value as _) },
        Contrast => unsafe { ffi::Set_Contrast(value as _) },
        _ => save_setting!(image.auto_off = value as u8),
    }
}

/// For the dial while there is video, if the pilot wants that.
#[no_mangle]
pub extern "C" fn change_oled_brightness(key: u8) {
    let old = setting!(image.oled);
    // Up is brighter here.
    let new = (i32::from(old) - app::step(key)).clamp(ffi::MIN_SCREEN_BRIGHTNESS as _, ffi::MAX_SCREEN_BRIGHTNESS as _);
    if new != i32::from(old) {
        save_setting!(image.oled = new as u8);
        set_panel(new as _);
    }
}
