//! Switches between the menu and the video sources.

use std::ffi::c_int;

use crate::driver::sleep_us;
use crate::ffi::{self, app_state_t, g_hw_stat, g_setting, g_source_info};
use crate::log::info;
use crate::settings::save;
use crate::shared::Shared;

#[no_mangle]
static g_app_state: Shared<app_state_t> = Shared::new(ffi::APP_STATE_MAINMENU);

#[no_mangle]
extern "C" fn app_state_push(state: app_state_t) {
    g_app_state.set(state);
}

/// Whether to wait until the recorder has stopped. It then calls the function.
fn wait_for_recorder(go_on: unsafe extern "C" fn(usize), argument: bool) -> bool {
    // SAFETY: the functions below fit.
    unsafe { ffi::dvr_defer_transition(Some(go_on), argument.into()) }
}

fn analog_power(on: bool, audio: bool) {
    // SAFETY: the driver always has this function.
    unsafe {
        ffi::rtc6715.init.map(|init| init(on, audio));
        #[cfg(not(feature = "goggle"))]
        if on {
            ffi::scan_core_notify_analog_powered_on()
        } else {
            ffi::scan_core_notify_analog_powered_off()
        }
    }
}

/// Power for the module in the bay.
fn use_bay(_on: bool) {
    #[cfg(feature = "goggle2")]
    // SAFETY: a number.
    unsafe {
        ffi::goggle2_set_analog_video_active(_on);
    }
}

/// The radio can switch to video from any page, also from the Spectrum page while
/// it sweeps the receiver.
fn release_tuner() {
    #[cfg(not(feature = "goggle"))]
    // SAFETY: any thread may call it.
    unsafe {
        ffi::spectrum_stop();
    }
}

/// Auto Scan "Last" starts here the next time. If Auto Detect chose the source, it
/// should choose again.
fn remember(source: u32, is_detected: bool) {
    // SAFETY: a plain number.
    let is_auto = cfg!(not(feature = "goggle")) && unsafe { g_setting.source.auto_protocol_detect };
    let source = if is_detected && is_auto { ffi::SETTING_AUTOSCAN_SOURCE_AUTO_DETECT } else { source };
    // SAFETY: as above.
    unsafe { g_setting.autoscan.last_source = source };
    save(c"autoscan", c"last_source", source as i32);
}

/// Shows an empty OSD at once.
fn clear_osd() {
    // SAFETY: all of this runs with the mutex of LVGL held.
    unsafe {
        ffi::osd_clear();
        ffi::osd_show(true);
        ffi::lv_timer_handler();
    }
}

#[no_mangle]
extern "C" fn app_switch_to_menu() {
    unsafe extern "C" fn go_on(_: usize) {
        app_switch_to_menu();
    }
    if wait_for_recorder(go_on, false) {
        return;
    }
    // SAFETY: the caller holds the mutex of LVGL.
    unsafe {
        if g_app_state.get() == ffi::APP_STATE_IMS {
            ffi::ims_save();
            ffi::set_slider_value();
        }
        app_state_push(ffi::APP_STATE_MAINMENU);
        ffi::dvr_update_vi_conf(if cfg!(feature = "boxpro") { ffi::VR_720P60 } else { ffi::VR_1080P30 });
        ffi::Display_UI();
        ffi::image_settings_apply(ffi::SETTING_IMAGE_SOURCE_HDZERO);
        ffi::lvgl_switch_to_1080p();
        ffi::exit_tune_channel();
        ffi::osd_show(false);
        ffi::g_bShowIMS = false;
        ffi::main_menu_show(true);
        ffi::HDZero_Close();
        ffi::g_sdcard_det_req = true;
        if g_source_info.source == ffi::SOURCE_HDMI_IN {
            ffi::IT66121_init();
        }
        use_bay(false);
        analog_power(false, false);
        ffi::dvr_stop_live();
    }
}

/// To the source that was last in use.
#[no_mangle]
extern "C" fn app_exit_menu() {
    unsafe extern "C" fn go_on(_: usize) {
        app_exit_menu();
    }
    if wait_for_recorder(go_on, false) {
        return;
    }
    // SAFETY: plain numbers.
    match unsafe { g_source_info.source } {
        ffi::SOURCE_HDZERO => {
            // SAFETY: as above.
            unsafe { ffi::progress_bar.start = 1 };
            app_switch_to_hdzero(true);
        }
        ffi::SOURCE_HDMI_IN => app_switch_to_hdmi_in(),
        source => app_switch_to_analog(source == ffi::SOURCE_AV_IN),
    }
}

#[no_mangle]
extern "C" fn app_switch_to_analog(is_av_in: bool) {
    unsafe extern "C" fn go_on(is_av_in: usize) {
        app_switch_to_analog(is_av_in != 0);
    }
    release_tuner();
    if wait_for_recorder(go_on, is_av_in) {
        return;
    }
    // SAFETY: the caller holds the mutex of LVGL.
    unsafe {
        let is_module = cfg!(feature = "goggle2")
            && !is_av_in
            && g_setting.source.analog_module == ffi::SETTING_SOURCES_ANALOG_MODULE_EXTERNAL
            && !g_setting.source.auto_protocol_detect;
        if is_module {
            // Both receivers share an input, so this one goes off first.
            analog_power(false, false);
        }
        use_bay(!is_av_in);
        ffi::dvr_update_vi_conf(ffi::VR_720P50);
        ffi::osd_fhd(0);
        ffi::osd_show(true);
        ffi::lvgl_switch_to_720p();
        ffi::osd_clear();
        ffi::lv_timer_handler();
        ffi::Display_Osd(g_setting.record.osd);
        ffi::Source_AV(is_av_in);
        ffi::image_settings_apply(ffi::SETTING_IMAGE_SOURCE_ANALOG);
        if is_av_in {
            analog_power(false, false);
        } else if !is_module {
            let audio = g_setting.record.audio_source == ffi::SETTING_RECORD_AUDIO_SOURCE_AV_IN;
            ffi::rtc6715.init.map(|init| init(true, audio));
            ffi::rtc6715.set_ch.map(|tune| tune(c_int::from(g_setting.source.analog_channel) - 1));
            #[cfg(not(feature = "goggle"))]
            ffi::scan_core_notify_analog_powered_on();
        }
        if is_av_in {
            remember(ffi::SETTING_AUTOSCAN_SOURCE_AV_IN, false);
        } else {
            remember(ffi::SETTING_AUTOSCAN_SOURCE_AV_MODULE, true);
        }
        ffi::dvr_select_audio_source(g_setting.record.audio_source as u8);
        ffi::dvr_enable_line_out(true);
        sleep_us(1_000_000);
        ffi::dvr_stop_live();
    }
}

#[no_mangle]
extern "C" fn app_switch_to_hdmi_in() {
    unsafe extern "C" fn go_on(_: usize) {
        app_switch_to_hdmi_in();
    }
    release_tuner();
    if wait_for_recorder(go_on, false) {
        return;
    }
    // SAFETY: the caller holds the mutex of LVGL.
    unsafe {
        use_bay(false);
        analog_power(false, false);
        ffi::Source_HDMI_in();
        ffi::IT66121_close();
        sleep_us(2_000_000);
        match g_hw_stat.hdmiin_vtmg {
            ffi::HDMIIN_VTMG_1080P60 | ffi::HDMIIN_VTMG_1080P50 | ffi::HDMIIN_VTMG_1080Pother => {
                ffi::lvgl_switch_to_1080p();
            }
            _ => {
                ffi::lvgl_switch_to_720p();
            }
        }
        ffi::osd_show(true);
        ffi::osd_clear();
        ffi::lv_timer_handler();
        app_state_push(ffi::APP_STATE_VIDEO);
        g_source_info.source = ffi::SOURCE_HDMI_IN;
        ffi::dvr_enable_line_out(false);
        remember(ffi::SETTING_AUTOSCAN_SOURCE_HDMI_IN, false);
        ffi::dvr_stop_live();
    }
}

fn tune(channel: c_int) {
    // SAFETY: the channel is from the settings or the scan.
    unsafe {
        ffi::DM6302_SetChannel(g_setting.source.hdzero_band as u8, channel as u8);
        ffi::DM5680_clear_vldflg();
        ffi::DM5680_req_vldflg();
    }
}

fn show_channel() {
    // SAFETY: a plain number.
    unsafe { ffi::channel_osd_mode = ffi::CHANNEL_SHOWTIME as u8 };
}

/// To the channel of the settings, or to the one that was chosen after a scan.
#[no_mangle]
extern "C" fn app_switch_to_hdzero(is_default: bool) {
    unsafe extern "C" fn go_on(is_default: usize) {
        app_switch_to_hdzero(is_default != 0);
    }
    release_tuner();
    if wait_for_recorder(go_on, is_default) {
        return;
    }
    // SAFETY: the caller holds the mutex of LVGL.
    unsafe {
        use_bay(false);
        analog_power(false, false);
        if !is_default {
            g_setting.scan.channel =
                *(&raw const ffi::valid_channel_tb).cast::<c_int>().add(ffi::user_select_index as usize) + 1;
            save(c"scan", c"channel", g_setting.scan.channel);
        }
        if g_setting.source.hdzero_bw == ffi::SETTING_SOURCES_HDZERO_BW_BOTH {
            ffi::osd_detecting_show(true);
        }
        let bandwidth = ffi::hdzero_effective_bw();
        ffi::HDZero_open(bandwidth.into());
        if g_hw_stat.hdzero_open != 0 {
            tune(g_setting.scan.channel - 1 & 0x7f);
        }
        ffi::progress_bar.start = 0;

        let camera = ffi::camera_video_snapshot();
        let (band, channel) = (g_setting.source.hdzero_band, g_setting.scan.channel);
        info!("HDZero: bandwidth {bandwidth}, band {band}, channel {channel}, camera {} {}", camera.mode, camera.is_43);
        display(camera);
        ffi::image_settings_apply(ffi::SETTING_IMAGE_SOURCE_HDZERO);
        clear_osd();
        ffi::Display_Osd(g_setting.record.osd);
        remember(ffi::SETTING_AUTOSCAN_SOURCE_HDZERO, true);
        // The camera may have changed its mode since.
        ffi::dvr_update_vi_conf(ffi::camera_video_snapshot().mode as ffi::video_resolution_t);
        ffi::dvr_stop_live();
        ffi::osd_detecting_show(false);
    }
}

/// Call it with the mutex of LVGL held.
#[cfg(not(feature = "boxpro"))]
unsafe fn display(camera: ffi::camera_video_t) {
    let mode = camera.mode as ffi::video_resolution_t;
    let is_1080 = matches!(mode, ffi::VR_1080P30 | ffi::VR_1080P24);
    // SAFETY: promised by the caller.
    unsafe {
        match mode {
            ffi::VR_720P50 | ffi::VR_720P60 | ffi::VR_960x720P60 | ffi::VR_540P60 => {
                ffi::Display_720P60_50(camera.mode as c_int, camera.is_43);
            }
            ffi::VR_540P90 | ffi::VR_540P90_CROP => ffi::Display_720P90(camera.mode as c_int),
            ffi::VR_1080P30 => ffi::Display_1080P30(camera.mode as c_int),
            ffi::VR_1080P24 => ffi::Display_1080P24(camera.mode as c_int),
            _ => crate::log::error!("unknown camera mode {mode}"),
        }
        show_channel();
        if is_1080 {
            ffi::lvgl_switch_to_1080p();
        } else {
            ffi::lvgl_switch_to_720p();
        }
        ffi::osd_fhd(is_1080.into());
    }
}

/// Call it with the mutex of LVGL held.
#[cfg(feature = "boxpro")]
unsafe fn display(camera: ffi::camera_video_t) {
    // SAFETY: promised by the caller.
    unsafe {
        ffi::Display_HDZ(camera.mode as c_int, camera.is_43.into());
        show_channel();
        ffi::lvgl_switch_to_720p();
    }
}

/// Counts from 0.
#[no_mangle]
extern "C" fn hdzero_switch_channel(channel: c_int) {
    let channel = channel & 0x7f;
    info!("HDZero: channel {}", channel + 1);
    tune(channel);
    show_channel();
    clear_osd();
    // SAFETY: any thread may call it.
    unsafe { ffi::dvr_stop_live() };
}
