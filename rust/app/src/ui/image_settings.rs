//! Brightness and colors. The page only shows them: they are changed over the
//! video, see `ui_image_setting.c`.

use super::app::{self, setting};
use super::look;
use super::menu::Page;
use super::widgets::{self, Rows, Slider};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{Grid, Object, LAST};

pub static PAGE: Page = Page { enter, ..Page::new("Image Setting", &ROWS, create) };
static ROWS: Rows = Rows::new(6);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 106, 92, 146, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 40, 40, 40, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 160, 140, 220, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST] }
};

static PANEL: Slider = Slider::new();
static BRIGHTNESS: Slider = Slider::new();
static SATURATION: Slider = Slider::new();
static CONTRAST: Slider = Slider::new();
static AUTO_OFF: Slider = Slider::new();

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Image Setting"));
    let content = widgets::content(section, &GRID, &ROWS);

    PANEL.create(content, "Panel", 12, 0, 0);
    BRIGHTNESS.create(content, tr("Brightness"), 78, 0, 1);
    SATURATION.create(content, tr("Saturation"), 47, 0, 2);
    CONTRAST.create(content, tr("Contrast"), 47, 0, 3);
    AUTO_OFF.create(content, &format!("Panel {}", tr("Auto Off")), 3, 0, 4);
    widgets::back(content, 5);
    let how = tr("To change image settings, click the Enter button to enter video mode");
    let video = tr("Make sure a HDZero VTX or analog VTX is active for live video");
    widgets::note(content, &format!("{how}.\n {video}."), 6);

    update();
    page
}

/// Show the values that are set now.
#[export_name = "set_slider_value"]
pub extern "C" fn update() {
    // SAFETY: a pointer into the settings.
    let video = unsafe { ffi::settings_image_video(ffi::SETTING_IMAGE_SOURCE_HDZERO).read_volatile() };
    PANEL.set(setting!(image.oled).into());
    BRIGHTNESS.set(video.brightness.into());
    SATURATION.set(video.saturation.into());
    CONTRAST.set(video.contrast.into());
    let auto_off = setting!(image.auto_off).into();
    AUTO_OFF.set(auto_off);
    match auto_off {
        4 => AUTO_OFF.set_text(tr("Never")),
        _ => AUTO_OFF.set_text(&format!("{} {}", auto_off * 2 + 1, tr("min"))),
    }
}

fn enter() {
    let has_settings = app::source() != ffi::SOURCE_HDMI_IN;
    if has_settings {
        let kind = match app::source() {
            ffi::SOURCE_AV_IN | ffi::SOURCE_AV_MODULE => ffi::SETTING_IMAGE_SOURCE_ANALOG,
            _ => ffi::SETTING_IMAGE_SOURCE_HDZERO,
        };
        app::show_source();
        app::go_to(ffi::APP_STATE_IMS);
        // SAFETY: LVGL's mutex is held.
        unsafe { ffi::ims_set_source(kind) };
        update();
    }
    // SAFETY: as above.
    unsafe { ffi::g_bShowIMS = has_settings };
}
