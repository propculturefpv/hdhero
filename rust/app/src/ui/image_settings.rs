//! Brightness and colors. The page only shows them: they are changed over the
//! video, see `image_overlay.rs`.

use super::app::{self, setting};
use super::image_overlay;
use super::menu::Page;
use super::widgets::{self, Rows, Slider};
use crate::ffi;
use crate::language::tr;
use crate::lvgl::Object;

pub static PAGE: Page = Page { about, enter, ..Page::new("Image Setting", &ROWS, create) };
static ROWS: Rows = Rows::new(6);

static PANEL: Slider = Slider::new();
static BRIGHTNESS: Slider = Slider::new();
static SATURATION: Slider = Slider::new();
static CONTRAST: Slider = Slider::new();
static AUTO_OFF: Slider = Slider::new();

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Image Setting"));
    let rest = widgets::space(widgets::note(content, &about()));
    ROWS.create(content, 6, rest);

    PANEL.create(&ROWS, "Panel", 12, 0, 0);
    BRIGHTNESS.create(&ROWS, tr("Brightness"), 78, 0, 1);
    SATURATION.create(&ROWS, tr("Saturation"), 47, 0, 2);
    CONTRAST.create(&ROWS, tr("Contrast"), 47, 0, 3);
    AUTO_OFF.create(&ROWS, &format!("Panel {}", tr("Auto Off")), 3, 0, 4);
    ROWS.back(5);

    update();
    page
}

fn about() -> String {
    format!("{}.", tr("Make sure a HDZero VTX or analog VTX is active for live video"))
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
        image_overlay::open(kind);
        update();
    }
    image_overlay::g_bShowIMS.set(has_settings);
}
