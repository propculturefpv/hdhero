//! Where the picture on the screens comes from: the menu, the HDZero receivers,
//! the analog input or the HDMI input. See `src/driver/hardware.h`.
//!
//! The processor draws the menu and the OSD. The FPGA puts them together with
//! the video, and both have to run at the video's rate.

mod analog;
mod hdmi_in;
mod hdzero;
mod phase;

pub use hdzero::HDZero_Close;

use std::ffi::c_int;
use std::sync::{Mutex, MutexGuard};

use super::i2c::FPGA;
use super::{dm6302, screen};
#[cfg(not(feature = "boxpro"))]
use crate::ffi::g_setting;
use crate::ffi::{self, hdmiin_vtmg_t, source_mode_t, vdpo_tmg_t, video_source_t};
use crate::shared::Shared;
use crate::util::execute;

#[cfg(not(feature = "boxpro"))]
use screen::Timing;

/// `hw_status_t`. The C side reads and writes single fields at any time.
#[repr(C)]
struct Status {
    source_mode: Shared<source_mode_t>,
    vdpo_tmg: Shared<vdpo_tmg_t>,
    hdz_bw: Shared<c_int>,
    hdzero_open: Shared<c_int>,
    m0_open: Shared<c_int>,
    /// The camera mode that was set last.
    hdz_mode: Shared<c_int>,
    is_av_in: Shared<c_int>,
    av_pal: [Shared<c_int>; 2],
    av_pal_w: Shared<c_int>,
    av_valid: [Shared<c_int>; 2],
    av_reinit_req: Shared<c_int>,
    hdmiin_valid: Shared<c_int>,
    hdmiin_vtmg: Shared<hdmiin_vtmg_t>,
    is_tp2825_l: Shared<c_int>,
}

const _: () = {
    use std::mem::offset_of;
    assert!(size_of::<Status>() == size_of::<ffi::hw_status_t>());
    assert!(offset_of!(Status, hdz_mode) == offset_of!(ffi::hw_status_t, hdz_mode));
    assert!(offset_of!(Status, av_valid) == offset_of!(ffi::hw_status_t, av_valid));
    assert!(offset_of!(Status, is_tp2825_l) == offset_of!(ffi::hw_status_t, IS_TP2825_L));
};

const START_TIMING: vdpo_tmg_t = if cfg!(feature = "boxpro") { ffi::VDPO_TMG_720P60 } else { ffi::VDPO_TMG_1080P50 };

#[no_mangle]
static g_hw_stat: Status = Status {
    source_mode: Shared::new(ffi::SOURCE_MODE_UI),
    vdpo_tmg: Shared::new(START_TIMING),
    hdz_bw: Shared::new(0),
    hdzero_open: Shared::new(0),
    m0_open: Shared::new(0),
    hdz_mode: Shared::new(ffi::VR_720P60 as c_int),
    is_av_in: Shared::new(1),
    av_pal: [Shared::new(0), Shared::new(0)],
    av_pal_w: Shared::new(0),
    av_valid: [Shared::new(0), Shared::new(0)],
    av_reinit_req: Shared::new(0),
    hdmiin_valid: Shared::new(0),
    hdmiin_vtmg: Shared::new(ffi::HDMIIN_VTMG_1080P50),
    is_tp2825_l: Shared::new(0),
};
use g_hw_stat as STATUS;

/// 1: change to the large OSD, -1: change back. The OSD code sets it to 0.
#[no_mangle]
static fhd_req: Shared<c_int> = Shared::new(0);

/// What the detectors remember from one call to the next.
#[derive(Default)]
struct Detectors {
    hdzero: hdzero::Detector,
    analog: analog::Detector,
    hdmi: hdmi_in::Detector,
}

static DETECTORS: Mutex<Option<Detectors>> = Mutex::new(None);

/// Whether the input that the screens show has a picture. The menu shows none,
/// even if an input does.
pub fn has_live_video() -> bool {
    match STATUS.source_mode.get() {
        ffi::SOURCE_MODE_UI => false,
        ffi::SOURCE_MODE_HDZERO => super::dm5680::has_video(),
        ffi::SOURCE_MODE_AV => STATUS.av_valid[STATUS.is_av_in.get() as usize & 1].get() != 0,
        ffi::SOURCE_MODE_HDMIIN => STATUS.hdmiin_valid.get() != 0,
        _ => true, // Better too bright than dark in flight.
    }
}

/// Only one thread at a time may change the source. Everything that does holds
/// this until it is done.
fn lock() -> MutexGuard<'static, Option<Detectors>> {
    DETECTORS.lock().unwrap()
}

#[no_mangle]
extern "C" fn hw_stat_init() {
    #[cfg(not(feature = "boxpro"))]
    screen::forget_timing();
}

/// Set the rate at which the processor sends its picture.
fn set_output(mode: &str, timing: vdpo_tmg_t) {
    display_start_done();
    let early = EARLY.lock().unwrap().take();
    if early.is_none_or(|early| early.mode != mode) {
        execute(&format!("dispw -s vdpo {mode}"));
    }
    STATUS.vdpo_tmg.set(timing);
}

/// The first mode of the output. Setting one takes 1.1 s, in which the goggles can
/// do all the rest. It replaces the first `set_output` if that wants the same.
struct Early {
    mode: &'static str,
    work: Option<std::thread::JoinHandle<()>>,
}

static EARLY: Mutex<Option<Early>> = Mutex::new(None);

/// Set the output to what comes first: the menu, analog video, or that of an HDZero
/// camera. Call it once, before anything else sets the output, and do not draw before
/// `display_start_done`. The screens stay dark until there is a video, if one comes
/// first. In front of the menu they show what the boot loader has left there.
#[cfg(feature = "goggle2")]
#[no_mangle]
extern "C" fn display_start(source: source_mode_t, pal: bool) {
    if source != ffi::SOURCE_MODE_UI {
        // As before any change of the source.
        screen::start_dark();
        FPGA.write(0x8c, 0x00);
    }
    let mode = match source {
        ffi::SOURCE_MODE_UI => "1080p50",
        ffi::SOURCE_MODE_HDZERO => hdzero::output_now(),
        _ if pal => "720p50",
        _ => "720p60",
    };
    let work = std::thread::spawn(move || {
        // Otherwise only `show_menu` sets these two.
        execute("aww 0x0300b340 0x00000008");
        execute("aww 0x0300b084 0x00003fff");
        execute(&format!("dispw -s vdpo {mode}"));
    });
    *EARLY.lock().unwrap() = Some(Early { mode, work: Some(work) });
}

/// Wait for the output that `display_start` sets.
#[no_mangle]
extern "C" fn display_start_done() {
    let work = EARLY.lock().unwrap().as_mut().and_then(|early| early.work.take());
    if let Some(work) = work {
        let _ = work.join();
    }
}

/// Setting the output turns this on, and it blurs colors sideways.
fn turn_color_filter_off() {
    execute("aww 0x06542018 0x00000044");
}

/// Let the FPGA use the registers that were written.
fn apply() {
    FPGA.write(0x06, 0x0f);
}

fn select_video(on: bool) {
    FPGA.write(0x20, on.into());
    dm6302::run_program(on && STATUS.hdzero_open.get() != 0 && STATUS.source_mode.get() == ffi::SOURCE_MODE_HDZERO);
    apply();
}

/// Show a picture of 4:3 as it is, or as wide as the screen.
fn set_original_ratio(original: bool) {
    FPGA.write(0x8f, u8::from(original) << 7);
}

#[cfg(not(feature = "boxpro"))]
fn set_clocks(source: video_source_t, inverted: bool) {
    phase::set_video_clock(source, inverted);
    phase::set_pixel_clocks(source);
}

/// How the FPGA of the Goggles 2 feeds the panels.
#[cfg(not(feature = "boxpro"))]
fn set_panels(timing: Timing, feed: u8) {
    screen::set_timing(timing);
    if cfg!(feature = "goggle2") {
        FPGA.write(0xa7, feed);
    }
}

/// 1080 lines at 60 frames per second.
#[cfg(feature = "goggle")]
const FULL_HD_60: Timing = Timing::Lines1080Fast;
#[cfg(feature = "goggle2")]
const FULL_HD_60: Timing = Timing::Lines1080;

#[cfg(not(feature = "boxpro"))]
fn show_menu() {
    STATUS.source_mode.set(ffi::SOURCE_MODE_UI);
    FPGA.write(0x8c, 0x00);
    set_output("1080p50", ffi::VDPO_TMG_1080P50);
    if cfg!(feature = "goggle2") {
        execute("aww 0x0300b340 0x00000008");
    }
    select_video(false);
    set_clocks(ffi::VIDEO_SOURCE_MENU_UI, false);
    FPGA.write(0x80, 0x00);
    FPGA.write(0x84, 0x11);
    screen::set_timing(Timing::Lines1080);
    // How strongly the processor drives the video lines. Datasheet 12.7.5.11.
    execute(if cfg!(feature = "goggle2") { "aww 0x0300b084 0x00003fff" } else { "aww 0x0300b084 0x00001565" });
    if cfg!(feature = "goggle2") {
        FPGA.write(0xa7, 0x00);
    }
    turn_color_filter_off();
}

#[cfg(feature = "boxpro")]
fn show_menu_at(mode: &str, timing: vdpo_tmg_t, clocks: video_source_t) {
    STATUS.source_mode.set(ffi::SOURCE_MODE_UI);
    screen::show(false);
    FPGA.program(&[
        (0x8c, 0x00),
        (0x8a, 0x00), // No test picture.
        (0x8d, 0x14),
        (0x8e, 0x84),
        (0x80, 0x00),
        (0x84, 0x11),
    ]);
    set_output(mode, timing);
    select_video(false);
    phase::set_pixel_clocks(clocks);
    screen::show(true);
    turn_color_filter_off();
}

#[cfg(feature = "boxpro")]
fn show_menu() {
    show_menu_at("720p60", ffi::VDPO_TMG_720P60, ffi::VIDEO_SOURCE_MENU_UI);
}

#[no_mangle]
extern "C" fn Display_UI_init() {
    let _lock = lock();
    show_menu();
}

#[no_mangle]
extern "C" fn Display_UI() {
    let _lock = lock();
    screen::show(false);
    show_menu();
    screen::show(true);
}

/// Show the menu at the frame rate of a clip, so that it plays smoothly. True if
/// something changed, then `Display_UI` changes it back.
#[cfg(feature = "boxpro")]
#[no_mangle]
extern "C" fn Display_Playback(fps: c_int) -> bool {
    let (mode, timing, clocks) = match fps {
        // The output calls this mode 30, but it runs at 100.
        95.. => ("720p30", ffi::VDPO_TMG_720P100, ffi::VIDEO_SOURCE_HDMI_IN_720P100),
        85.. => ("720p90", ffi::VDPO_TMG_720P90, ffi::VIDEO_SOURCE_HDZERO_IN_720P90),
        ..=55 => ("720p50", ffi::VDPO_TMG_720P50, ffi::VIDEO_SOURCE_HDZERO_IN_720P60_50),
        _ => ("720p60", ffi::VDPO_TMG_720P60, ffi::VIDEO_SOURCE_MENU_UI),
    };
    let _lock = lock();
    if STATUS.vdpo_tmg.get() == timing {
        return false;
    }
    show_menu_at(mode, timing, clocks);
    true
}

/// The FPGA of the other goggles passes the menu on at 1080p50 only.
#[cfg(not(feature = "boxpro"))]
#[no_mangle]
extern "C" fn Display_Playback(_fps: c_int) -> bool {
    false
}

#[no_mangle]
extern "C" fn Display_Osd(on: bool) {
    FPGA.write(0x84, if on { 0x11 } else { 0x01 });
}

/// Without the lock: `HDZERO_detect` holds that while it waits for the recorder
/// code, which calls this.
#[no_mangle]
extern "C" fn Display_Osd_Readback() -> u8 {
    FPGA.read(0x84)
}

#[no_mangle]
extern "C" fn Set_Brightness(value: u8) {
    FPGA.write(0x85, value.wrapping_add(0x80 - 39));
}

#[no_mangle]
extern "C" fn Set_Contrast(value: u8) {
    FPGA.write(0x86, value << 2);
}

#[no_mangle]
extern "C" fn Set_Saturation(value: u8) {
    FPGA.write(0x87, value << 2);
}

/// The head tracker signal on the jack. A frame period is 2 ms.
#[no_mangle]
pub extern "C" fn Set_HT_status(on: u8, frame_period: u8, sync_length: u8) {
    FPGA.write(0x71, sync_length);
    FPGA.write(0x70, frame_period << 4 | on);
}

#[no_mangle]
pub extern "C" fn Set_HT_dat(pan: u16, tilt: u16, roll: u16) {
    for (register, value) in (0x72..).zip([pan, tilt, roll].iter().flat_map(|channel| channel.to_le_bytes())) {
        FPGA.write(register, value);
    }
}

/// 1 if the FPGA has locked on to the video.
#[no_mangle]
extern "C" fn Get_VideoLatancy_status() -> c_int {
    let video = [ffi::SOURCE_MODE_AV, ffi::SOURCE_MODE_HDZERO].contains(&STATUS.source_mode.get());
    (video && FPGA.read(0x11) < 4).into()
}

/// For the self test: whether the FPGA counts what it should within a second.
#[no_mangle]
pub extern "C" fn Get_HAN_status() -> c_int {
    FPGA.write(0x81, 0x01);
    super::sleep_us(1_000_000);
    let low = FPGA.read(0x18);
    let good = if cfg!(feature = "goggle2") {
        FPGA.read(0x19) == 0x1c && (0xf0..=0xf6).contains(&low)
    } else if cfg!(feature = "boxpro") {
        (0x4f..=0x52).contains(&low)
    } else {
        (0xe4..=0xe7).contains(&low)
    };
    FPGA.write(0x81, 0x00);
    good.into()
}

/// Turn the analog module in the bay on or off, if the goggles can. `force` does
/// it again even if nothing has changed.
#[cfg(feature = "boxpro")]
#[no_mangle]
pub extern "C" fn Analog_Module_Power(_force: bool) {}

#[cfg(feature = "goggle")]
#[no_mangle]
pub extern "C" fn Analog_Module_Power(force: bool) {
    use crate::state::{revision, Revision};
    static OFF: Mutex<bool> = Mutex::new(false);
    if revision() < Revision::Second {
        return;
    }
    // SAFETY: plain numbers.
    let off = unsafe { g_setting.power.power_ana && ffi::g_source_info.source != ffi::SOURCE_AV_MODULE };
    let mut was_off = OFF.lock().unwrap();
    if off != *was_off || force {
        *was_off = off;
        super::dm5680::analog_module_power(!off);
    }
}

#[cfg(feature = "goggle2")]
pub use bay::Analog_Module_Power;

#[cfg(feature = "goggle2")]
mod bay {
    use super::*;
    use crate::state::{revision, Revision};

    #[derive(Default)]
    struct Bay {
        /// The menu remembers the last input, which may not be on the screen.
        shown: bool,
        powered: Option<bool>,
    }

    static BAY: Mutex<Bay> = Mutex::new(Bay { shown: false, powered: None });

    #[no_mangle]
    extern "C" fn goggle2_set_analog_video_active(shown: bool) {
        BAY.lock().unwrap().shown = shown;
        Analog_Module_Power(false);
    }

    #[no_mangle]
    pub extern "C" fn Analog_Module_Power(force: bool) {
        if revision() < Revision::Second {
            return;
        }
        let mut bay = BAY.lock().unwrap();
        // SAFETY: plain numbers.
        let on = unsafe {
            ffi::g_app_state != ffi::APP_STATE_SLEEP
                && g_setting.source.analog_module == ffi::SETTING_SOURCES_ANALOG_MODULE_EXTERNAL
                && !g_setting.source.auto_protocol_detect
                && (!g_setting.power.power_ana || bay.shown)
        };
        if bay.powered == Some(on) && !force {
            return;
        }
        crate::driver::dm5680::analog_module_power(on);
        if bay.powered.unwrap_or(false) != on {
            crate::driver::beep::beep_dur(ffi::BEEP_SHORT as c_int);
        }
        bay.powered = Some(on);
    }
}

#[test]
fn only_the_input_on_the_screen_counts_as_video() {
    let set = |mode| STATUS.source_mode.set(mode);
    STATUS.av_valid[0].set(2);
    STATUS.is_av_in.set(1);
    set(ffi::SOURCE_MODE_AV);
    assert!(!has_live_video());
    STATUS.is_av_in.set(0);
    assert!(has_live_video());
    set(ffi::SOURCE_MODE_HDMIIN);
    assert!(!has_live_video());
    STATUS.hdmiin_valid.set(1);
    assert!(has_live_video());
    set(ffi::SOURCE_MODE_UI);
    assert!(!has_live_video());
    set(ffi::SOURCE_MODE_HDZERO);
    for side in 0..2 {
        assert!(!has_live_video());
        super::dm5680::set_valid(side, true);
        assert!(has_live_video());
        super::dm5680::set_valid(side, false);
    }
}
