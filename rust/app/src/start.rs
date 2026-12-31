//! Where the app starts: turn everything on in the right order, go to the video
//! source or the menu, and then keep the screen up to date.

use std::ffi::{c_char, c_int, CStr};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::time::Duration;

use crate::ffi::{self, g_hw_stat, g_setting, g_source_info};
use crate::lvgl::{percent, rgb, Lock, Object};
use crate::util::time_s;

/// Counts the rounds of the main loop.
#[no_mangle]
static gif_cnt: AtomicI32 = AtomicI32::new(0);
/// The emulator's window belongs to whoever holds this.
#[cfg(feature = "emulator")]
#[no_mangle]
pub static global_sdl_mutex: crate::shared::Shared<*mut std::ffi::c_void> =
    crate::shared::Shared::new(std::ptr::null_mut());

/// The scan at the start still has the menu.
static SCANNING: AtomicBool = AtomicBool::new(false);

/// How long to wait before the backpack is turned on, in seconds. Turning it on
/// while the goggles are still busy starting makes the ESP32 hang.
const BACKPACK_WAIT: u32 = 5;
/// But a scan that waits for the pilot does not hold it back for longer.
const BACKPACK_WAIT_MOST: u32 = 15;

/// What the scan at the start looks for, as `page_scannow` numbers it.
#[derive(Clone, Copy)]
enum Scan {
    HdZero = 0,
    #[cfg(not(feature = "goggle"))]
    Analog = 1,
    #[cfg(not(feature = "goggle"))]
    Both = 2,
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Start a scan as if the pilot had opened that page, and again until it finds
/// something or the pilot leaves it.
fn scan(what: Scan) {
    // SAFETY: plain values, set before the thread that reads them.
    unsafe {
        ffi::g_autoscan_exit = false;
        ffi::page_scannow_set_boot_scan_mode(what as c_int);
    }
    std::thread::spawn(|| {
        // SAFETY: a plain flag that others set.
        let is_over = || unsafe { (&raw const ffi::g_autoscan_exit).read_volatile() };
        SCANNING.store(true, Relaxed);
        loop {
            let lock = Lock::new();
            // SAFETY: with LVGL's mutex.
            unsafe {
                ffi::main_menu_show(true);
                ffi::app_state_push(ffi::APP_STATE_SUBMENU);
                ffi::submenu_enter();
            }
            drop(lock);
            if is_over() {
                break;
            }
            sleep_ms(5000);
            if is_over() {
                break;
            }
        }
        SCANNING.store(false, Relaxed);
    });
}

/// Turning on a source takes 5 to 10 seconds. The thread that moves the bar in the
/// menu does not run yet, so do it here until the main loop starts.
fn show_progress() {
    // SAFETY: plain numbers, and only this thread moves the bar for now.
    unsafe {
        ffi::progress_bar.start = 1;
        std::thread::spawn(|| {
            let is_starting = || (&raw const ffi::g_init_done).read_volatile() == 0;
            while (&raw const ffi::progress_bar.start).read_volatile() != 0 && is_starting() {
                ffi::progress_bar_update();
                sleep_ms(100);
            }
            if is_starting() {
                ffi::progress_bar_update(); // It is full: let it go away.
            }
        });
    }
}

/// The source that the settings name.
fn first_source() -> ffi::setting_autoscan_source_t {
    // SAFETY: plain numbers.
    let setting = unsafe { g_setting.autoscan };
    if setting.source == ffi::SETTING_AUTOSCAN_SOURCE_LAST {
        setting.last_source
    } else {
        setting.source
    }
}

/// Whether `open_source` goes to the video at once: without the menu, a scan, or the
/// HDMI input, which first has to find out what arrives.
#[cfg(feature = "goggle2")]
fn opens_video(source: ffi::setting_autoscan_source_t) -> bool {
    // SAFETY: plain numbers.
    let setting = unsafe { g_setting.autoscan };
    let scans = setting.status == ffi::SETTING_AUTOSCAN_STATUS_ON && !setting.load_from_boot;
    match source {
        ffi::SETTING_AUTOSCAN_SOURCE_HDZERO => !scans && setting.status != ffi::SETTING_AUTOSCAN_STATUS_OFF,
        ffi::SETTING_AUTOSCAN_SOURCE_AUTO_DETECT | ffi::SETTING_AUTOSCAN_SOURCE_AV_MODULE => !scans,
        ffi::SETTING_AUTOSCAN_SOURCE_AV_IN => true,
        _ => false,
    }
}

/// Go where the settings say. `in_menu`: the pilot sees the menu until then.
///
/// # Safety
/// Everything is initialized, and the main loop does not run yet.
unsafe fn open_source(in_menu: bool) {
    // SAFETY: promised by the caller. The settings are plain numbers.
    unsafe {
        let setting = g_setting.autoscan;
        let source = first_source();

        // The mode for both protocols is only for the source of that name, not
        // left over from the last time.
        if cfg!(not(feature = "goggle"))
            && source != ffi::SETTING_AUTOSCAN_SOURCE_AUTO_DETECT
            && g_setting.source.auto_protocol_detect
        {
            g_setting.source.auto_protocol_detect = false;
            ffi::settings_put_bool(c"source".as_ptr().cast_mut(), c"auto_protocol_detect".as_ptr().cast_mut(), false);
        }

        // Turning the dial while the goggles start skips the scan. There is nothing
        // to scan at the inputs, nor with the analog module of the first goggles.
        let is_on = setting.status == ffi::SETTING_AUTOSCAN_STATUS_ON;
        let scans = is_on && !setting.load_from_boot && ffi::g_init_done == 0;
        match source {
            ffi::SETTING_AUTOSCAN_SOURCE_HDZERO => {
                g_source_info.source = ffi::SOURCE_HDZERO;
                if scans {
                    scan(Scan::HdZero);
                } else if setting.status == ffi::SETTING_AUTOSCAN_STATUS_LAST || is_on && setting.load_from_boot {
                    ffi::app_state_push(ffi::APP_STATE_VIDEO);
                    if in_menu {
                        show_progress();
                    }
                    ffi::app_switch_to_hdzero(true);
                } else {
                    ffi::app_state_push(ffi::APP_STATE_MAINMENU);
                }
            }
            #[cfg(not(feature = "goggle"))]
            ffi::SETTING_AUTOSCAN_SOURCE_AUTO_DETECT if scans => scan(Scan::Both),
            #[cfg(not(feature = "goggle"))]
            ffi::SETTING_AUTOSCAN_SOURCE_AUTO_DETECT => {
                if in_menu {
                    show_progress();
                }
                // Finds out what is sent, and sets the state and the source.
                ffi::page_source_select_auto_detect();
            }
            #[cfg(not(feature = "goggle"))]
            ffi::SETTING_AUTOSCAN_SOURCE_AV_MODULE if scans => scan(Scan::Analog),
            _ => {
                ffi::app_state_push(ffi::APP_STATE_VIDEO);
                let format = g_setting.source.analog_format;
                g_source_info.source = match source {
                    ffi::SETTING_AUTOSCAN_SOURCE_AV_MODULE => {
                        g_hw_stat.av_pal[1] = format as _;
                        ffi::app_switch_to_analog(false);
                        ffi::SOURCE_AV_MODULE
                    }
                    ffi::SETTING_AUTOSCAN_SOURCE_AV_IN => {
                        g_hw_stat.av_pal[0] = format as _;
                        ffi::app_switch_to_analog(true);
                        ffi::SOURCE_AV_IN
                    }
                    _ => {
                        sleep_ms(2000);
                        ffi::app_switch_to_hdmi_in();
                        ffi::SOURCE_HDMI_IN
                    }
                };
            }
        }
    }
}

/// # Safety
/// Once, before anything else uses LVGL.
unsafe fn start_lvgl() {
    // SAFETY: promised by the caller. The fonts are tables.
    unsafe {
        ffi::lv_init();
        ffi::style_init();
        ffi::lvgl_init_porting();
        let display = ffi::lv_disp_get_default();
        #[cfg(feature = "boxpro")]
        let font = &raw const ffi::lv_font_montserrat_16;
        #[cfg(not(feature = "boxpro"))]
        let font = &raw const ffi::lv_font_montserrat_26;
        let theme = ffi::lv_theme_default_init(display, rgb(255, 255, 255), rgb(255, 255, 255), false, font);
        ffi::lv_disp_set_theme(display, theme);
    }
    Object::screen().set_background(rgb(64, 64, 64));
}

/// One line over menus and video alike.
#[derive(Default)]
struct Notice {
    label: Option<Object>,
    /// The text that is shown. Those who give it always give the same pointer.
    shown: Option<*const c_char>,
    /// Where it is now.
    in_menu: bool,
}

impl Notice {
    /// Call it with LVGL's mutex.
    fn update(&mut self) {
        let some = |text: *const c_char| (!text.is_null()).then_some(text);
        // SAFETY: with LVGL's mutex, as was promised.
        let urgent = unsafe { some(ffi::dvr_transition_status()).or_else(|| some(ffi::display_sleep_notice())) };
        // SAFETY: as above.
        let notice = urgent.or_else(|| unsafe { some(ffi::battery_alert_notice()) });
        let in_menu = is_in_menu();
        if notice == self.shown && (in_menu == self.in_menu || notice.is_none()) {
            return;
        }
        let is_new = notice != self.shown;
        self.shown = notice;
        self.in_menu = in_menu;
        let label = *self.label.get_or_insert_with(|| {
            let label = Object::top_layer().label();
            label.align_text(ffi::LV_TEXT_ALIGN_CENTER);
            label
        });
        if let Some(text) = notice {
            place_notice(label, in_menu);
            // SAFETY: a C string that never changes.
            label.set_text(unsafe { CStr::from_ptr(ffi::translate_string(text, g_setting.language.lang as _)) });
            label.show(true);
            if is_new && urgent.is_some() {
                // SAFETY: any thread may beep.
                unsafe { ffi::beep_dur(ffi::BEEP_SHORT as c_int) };
            }
        } else {
            label.set_text(c"");
            label.show(false);
        }
    }
}

/// The pilot sees the menu, and not the video.
fn is_in_menu() -> bool {
    let menu_states = [
        ffi::APP_STATE_MAINMENU,
        ffi::APP_STATE_SUBMENU,
        ffi::APP_STATE_SUBMENU_ITEM_FOCUSED,
        ffi::APP_STATE_WIFI,
        ffi::APP_STATE_USER_INPUT_DISABLED,
    ];
    // SAFETY: a plain value.
    menu_states.contains(&unsafe { (&raw const ffi::g_app_state).read_volatile() })
}

/// In the menu, a strip above everything else, so that it covers no text. Over the
/// video, a box near the top.
fn place_notice(label: Object, in_menu: bool) {
    use crate::ui::look;
    label.set_background(if in_menu { look::WHITE } else { rgb(0, 0, 0) });
    label.set_background_opacity(if in_menu { 255 } else { ffi::LV_OPA_90 as u8 });
    label.set_text_color(if in_menu { look::BLACK } else { rgb(0xff, 0xff, 0x70) });
    if in_menu {
        label.set_font(look::small_bold());
        label.set_padding(look::px(2));
        label.set_width(look::SCREEN.0);
        label.center_top(0);
    } else {
        // SAFETY: a table.
        label.set_font(unsafe {
            if look::IS_SMALL {
                &ffi::lv_font_montserrat_16
            } else {
                &ffi::lv_font_montserrat_26
            }
        });
        label.set_padding(12);
        label.set_width(crate::lvgl::FIT);
        // Clear of the icons and the first rows of the flight controller.
        label.center_top(percent(22));
    }
}

/// # Safety
/// Called by the system, once.
#[cfg(not(test))]
#[cfg_attr(windows, export_name = "SDL_main")]
#[cfg_attr(not(windows), no_mangle)]
unsafe extern "C" fn main(_: c_int, _: *mut *mut c_char) -> c_int {
    // SAFETY: promised by the system.
    unsafe { start() }
}

/// Set up everything, one after the other, and open the source.
///
/// # Safety
/// Once, on the main thread, with the settings loaded.
unsafe fn set_up() {
    // SAFETY: nothing else runs yet, and this is the order that each part needs.
    unsafe {
        ffi::language_init();
        #[cfg(feature = "goggle2")]
        ffi::vclk_phase_init();
        ffi::pclk_phase_init();

        ffi::rtc_init();
        ffi::iic_init();
        ffi::gpio_init();
        ffi::uart_init();
        #[cfg(not(feature = "goggle"))]
        ffi::gpadc_init();

        ffi::mcp3021_init();
        ffi::input_device_init();
        ffi::hw_stat_init();
        ffi::self_test();
        ffi::enable_bmi270();
        ffi::IT66021_init();
        ffi::IT66121_init();
        ffi::TP2825_init(true, g_setting.source.analog_format as c_int != 0);
        ffi::DM5680_req_ver();
        ffi::fans_top_setspeed(g_setting.fans.top_speed as _);
        ffi::elrs_init();
        ffi::ht_init();
        ffi::beep_init();

        start_lvgl();
        ffi::startup_screen_show();
        ffi::main_menu_init();
        ffi::statusbar_init();
        ffi::lv_timer_handler();

        light_menu();
        ffi::osd_init();
        ffi::ims_init();
        ffi::ui_osd_element_pos_init();
        use_head_tracker();

        ffi::g_bootup_sdcard_state = ffi::sdcard_mounted().into();
        open_source(true);
    }
}

/// # Safety
/// As for `set_up`. LVGL has drawn the menu.
unsafe fn light_menu() {
    // SAFETY: promised by the caller.
    unsafe {
        if let Some(start_up) = ffi::screen.start_up {
            start_up();
        }
        ffi::Display_UI_init();
        ffi::startup_screen_lit();
        if let Some(pattern) = ffi::screen.pattern {
            pattern(false, 0, 0);
        }
    }
}

/// # Safety
/// After `ht_init`.
unsafe fn use_head_tracker() {
    // SAFETY: promised by the caller.
    unsafe {
        if g_setting.ht.enable {
            ffi::ht_enable();
        } else {
            ffi::ht_disable();
        }
    }
}

/// The receiver that a source needs. It takes 3 s to start HDZero, and 0.2 s until
/// analog has a picture. Opening the source later finds it running.
#[cfg(feature = "goggle2")]
unsafe fn start_receiver(source: ffi::setting_autoscan_source_t) {
    // SAFETY: the buses and ports are open, and nothing else uses the receivers yet.
    unsafe {
        match source {
            ffi::SETTING_AUTOSCAN_SOURCE_HDZERO | ffi::SETTING_AUTOSCAN_SOURCE_AUTO_DETECT => {
                ffi::HDZero_open(ffi::hdzero_effective_bw().into());
            }
            ffi::SETTING_AUTOSCAN_SOURCE_AV_MODULE
                if g_setting.source.analog_module != ffi::SETTING_SOURCES_ANALOG_MODULE_EXTERNAL =>
            {
                let audio = g_setting.record.audio_source == ffi::SETTING_RECORD_AUDIO_SOURCE_AV_IN;
                ffi::rtc6715.init.map(|init| init(true, audio));
                ffi::rtc6715.set_ch.map(|tune| tune(c_int::from(g_setting.source.analog_channel) - 1));
            }
            _ => {}
        }
    }
}

/// The same as `set_up`, but side by side. Setting the output takes 1.1 s, and stock
/// does it three times until there is a video, with all else in between. Here it is
/// set once, and all else happens meanwhile. If a video comes first, nobody sees the
/// menu, so it is not drawn, and there is no startup screen.
///
/// # Safety
/// As for `set_up`.
#[cfg(feature = "goggle2")]
unsafe fn set_up_quickly() {
    let wait = |work: std::thread::JoinHandle<()>| {
        let _ = work.join();
    };
    // SAFETY: as for `set_up`. Each thread has chips of its own, and the buses and
    // ports let one command after the other through.
    unsafe {
        let source = first_source();
        let is_video = opens_video(source);
        // What the threads need. The framebuffer is opened before its size changes.
        ffi::language_init();
        ffi::iic_init();
        ffi::gpio_init();
        ffi::uart_init();
        ffi::gpadc_init();
        // Finds out the revision of the goggles from what the FPGA answers.
        ffi::mcp3021_init();
        start_lvgl();

        let pal = g_setting.source.analog_format as c_int != 0;
        let first = match source {
            _ if !is_video => ffi::SOURCE_MODE_UI,
            ffi::SETTING_AUTOSCAN_SOURCE_AV_MODULE | ffi::SETTING_AUTOSCAN_SOURCE_AV_IN => ffi::SOURCE_MODE_AV,
            _ => ffi::SOURCE_MODE_HDZERO,
        };
        display_start(first, pal);
        let receiver = is_video.then(|| std::thread::spawn(move || start_receiver(source)));
        osd_load_fonts();
        let motion_sensor = std::thread::spawn(|| ffi::enable_bmi270());
        let hdmi = std::thread::spawn(|| {
            ffi::IT66021_init();
            ffi::IT66121_init();
        });

        ffi::vclk_phase_init();
        ffi::pclk_phase_init();
        ffi::rtc_init();
        ffi::input_device_init();
        ffi::hw_stat_init();
        ffi::TP2825_init(true, pal);
        ffi::DM5680_req_ver();
        ffi::fans_top_setspeed(g_setting.fans.top_speed as _);
        ffi::elrs_init();
        ffi::beep_init();

        if !is_video {
            ffi::startup_screen_show();
        }
        ffi::main_menu_init();
        ffi::statusbar_init();
        display_start_done();
        if !is_video {
            ffi::lv_timer_handler();
            light_menu();
        }
        ffi::osd_init();
        ffi::ims_init();
        ffi::ui_osd_element_pos_init();

        ffi::g_bootup_sdcard_state = ffi::sdcard_mounted().into();
        if let Some(receiver) = receiver {
            wait(receiver);
            open_source(false);
            log_time("the source is open");
        }
        wait(motion_sensor);
        wait(hdmi);
        ffi::ht_init();
        use_head_tracker();
        if !is_video {
            open_source(true);
        }
    }
}

/// With this, the log tells how long the pilot waits: since the kernel started.
#[cfg(feature = "goggle2")]
fn log_time(what: &str) {
    crate::log::info!("start: {what}, {} ms after the kernel", hdhero_common::time::monotonic_ms());
}

/// # Safety
/// Once, on the main thread.
#[cfg_attr(test, expect(dead_code))]
unsafe fn start() -> ! {
    #[cfg(feature = "goggle2")]
    log_time("the app runs");
    // SAFETY: nothing else runs yet.
    unsafe {
        ffi::dvr_trace_init();
        ffi::dvr_init();
        #[cfg(feature = "emulator")]
        create_window_mutex();
        // The emulator has its files elsewhere. The settings are among them.
        paths_init();
        ffi::settings_init();
        ffi::settings_load();

        // The self-test resets the chips that the others would set up.
        #[cfg(feature = "goggle2")]
        if g_setting.storage.selftest {
            set_up();
        } else {
            set_up_quickly();
        }
        #[cfg(not(feature = "goggle2"))]
        set_up();
        ffi::create_threads();
        ffi::Analog_Module_Power(false);
        ffi::head_alarm_init();
        ffi::g_init_done = 1;
    }
    #[cfg(feature = "emulator")]
    crate::emulator::keys::print_help();

    let started = time_s();
    let mut has_backpack = false;
    let mut notice = Notice::default();
    loop {
        let lock = Lock::new();
        // SAFETY: with LVGL's mutex.
        unsafe {
            ffi::dvr_poll();
            notice.update();
            ffi::main_menu_update();
            ffi::rtc_persist_tick();
            ffi::sleep_reminder();
            ffi::statubar_update();
            ffi::osd_hdzero_update();
            #[cfg(feature = "emulator")]
            if gif_cnt.load(Relaxed) % 200 == 0 {
                crate::osd::show_example();
            }
            ffi::ims_update();
            ffi::ui_osd_element_pos_update();
            ffi::ht_detect_motion();
            ffi::lv_timer_handler();
            ffi::source_status_timer();
        }
        drop(lock);

        let elapsed = time_s().wrapping_sub(started);
        let has_settled = !SCANNING.load(Relaxed) && elapsed >= BACKPACK_WAIT;
        if !has_backpack && (has_settled || elapsed >= BACKPACK_WAIT_MOST) {
            has_backpack = true;
            // SAFETY: a plain flag, and nothing else uses the ESP32 yet.
            unsafe {
                if g_setting.elrs.enable {
                    ffi::enable_esp32();
                    ffi::elrs_watchdog_start();
                }
            }
        }

        // These two only give events to the main thread.
        #[cfg(all(feature = "emulator", any(target_os = "macos", windows)))]
        crate::emulator::keys::pump();
        sleep_ms(5);
        gif_cnt.fetch_add(1, Relaxed);
    }
}

extern "C" {
    fn paths_init();
}
#[cfg(feature = "goggle2")]
extern "C" {
    fn display_start(source: ffi::source_mode_t, pal: bool);
    fn display_start_done();
    fn osd_load_fonts();
}

#[cfg(feature = "emulator")]
fn create_window_mutex() {
    extern "C" {
        fn SDL_CreateMutex() -> *mut std::ffi::c_void;
    }
    // SAFETY: sound at any time.
    let mutex = unsafe { SDL_CreateMutex() };
    if mutex.is_null() {
        crate::log::error!("Failed to create an SDL mutex!");
    }
    global_sdl_mutex.set(mutex);
}
