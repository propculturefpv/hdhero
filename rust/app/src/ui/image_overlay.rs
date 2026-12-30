//! Brightness and colors, changed over the video so that the pilot sees what
//! they do.

use std::ffi::CStr;

use super::app::{self, save_setting, set_setting, setting};
use super::look::{self, px};
use super::widgets::{Rows, Slider};
use crate::ffi::{self, setting_image_source_t, setting_image_video_t};
use crate::language::tr;
use crate::log::{error, info};
use crate::lvgl::Object;
use crate::settings;
use crate::shared::Shared;

const WIDTH: i32 = px(860);
const ROW_COUNT: usize = ITEMS.len();
const EDGE: i32 = px(12);

static ROWS: Rows = Rows::new(ROW_COUNT as _);
/// Those of the items that have one.
static SLIDERS: [Slider; ROW_COUNT] = [const { Slider::new() }; ROW_COUNT];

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
    panel: Object,
    /// The name of the source.
    label: Object,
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
    panel: Object::NONE,
    label: Object::NONE,
    selected: 0,
    is_changing: false,
    values: [0; ITEMS.len()],
    source: ffi::SETTING_IMAGE_SOURCE_HDZERO,
    active: ffi::SETTING_IMAGE_SOURCE_HDZERO,
    is_av_in: false,
    is_loading: false,
});

fn video_settings(source: setting_image_source_t) -> setting_image_video_t {
    // SAFETY: a pointer into the settings.
    unsafe { ffi::settings_image_video(source).read_volatile() }
}

#[no_mangle]
extern "C" fn ims_init() {
    let panel = Object::screen().area();
    panel.set_background(look::BLACK);
    panel.set_background_opacity(255);
    ROWS.create_small(panel, ROW_COUNT, EDGE, WIDTH);
    let label = ROWS.text_with_value(Source as _, tr("Source"), "");
    for item in ITEMS {
        let name = match item {
            Panel => tr("Panel").to_owned(),
            Brightness => tr("Brightness").to_owned(),
            Saturation => tr("Saturation").to_owned(),
            Contrast => tr("Contrast").to_owned(),
            AutoOff => format!("Panel {}", tr("Auto Off")),
            Source | Back | Reset => continue,
        };
        SLIDERS[item as usize].create(&ROWS, &name, item.most().unwrap_or(0).into(), 0, item as _);
    }
    ROWS.back(Back as _);
    ROWS.text(Reset as _, tr("Reset All"));
    ROWS.lay_out();
    panel.set_size(WIDTH, ROWS.end() + EDGE);
    panel.align(ffi::LV_ALIGN_BOTTOM_MID as _, 0, -px(24));
    panel.show(false);
    OVERLAY.update(|overlay| {
        overlay.panel = panel;
        overlay.label = label;
    });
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
    let Overlay { panel, label, selected, is_changing, values, source, is_loading, .. } = OVERLAY.get();
    if panel.is_shown() != g_bShowIMS.get() {
        panel.show(g_bShowIMS.get());
    }
    if !g_bShowIMS.get() {
        return;
    }
    let name = tr(if source == ffi::SETTING_IMAGE_SOURCE_ANALOG { "Analog" } else { "HDZero" });
    label.say(&match (is_loading, is_changing && selected == Source as usize) {
        (true, _) => format!("{name}, {}...", tr("Loading")),
        (_, true) => format!("<  {name}  >"),
        _ => name.to_owned(),
    });
    for item in ITEMS.into_iter().filter(|item| item.most().is_some()) {
        let (slider, value) = (&SLIDERS[item as usize], values[item as usize]);
        slider.set_active(is_changing && selected == item as usize);
        slider.set(value.into());
        match (item, value) {
            (AutoOff, 4) => slider.set_text(tr("Never")),
            (AutoOff, _) => slider.set_text(&format!("{} {}", value * 2 + 1, tr("min"))),
            _ => {}
        }
    }
    if !ROWS.is_marked() || ROWS.current() != selected {
        ROWS.set_current(selected);
        ROWS.mark_current();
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
