//! Analog video, from the AV input or the analog module.

use std::ffi::c_int;

use super::{
    apply, hdzero, lock, phase, screen, select_video, set_original_ratio, set_output, turn_color_filter_off, STATUS,
};
use crate::driver::i2c::{FPGA, TP2825};
use crate::driver::tp2825;
use crate::ffi::{self, g_setting};
use crate::log::info;

/// NTSC runs at 60 pictures per second, PAL at 50.
fn set_standard(pal: bool) {
    if pal {
        set_output("720p50", ffi::VDPO_TMG_720P50);
        FPGA.write(0x80, 0x10);
    } else {
        set_output("720p60", ffi::VDPO_TMG_720P60);
        FPGA.write(0x80, 0x00);
    }
    apply();
    turn_color_filter_off();
    if cfg!(feature = "boxpro") {
        phase::set_pixel_clocks(ffi::VIDEO_SOURCE_AV_IN);
    }
}

fn wants_pal() -> bool {
    // SAFETY: a plain number.
    unsafe { g_setting.source.analog_format != ffi::SETTING_SOURCES_ANALOG_FORMAT_NTSC }
}

#[no_mangle]
extern "C" fn Source_AV(av_in: bool) {
    let _lock = lock();
    let pal = wants_pal();
    screen::show(false);
    if cfg!(not(feature = "boxpro")) {
        FPGA.write(0x8c, 0x00);
    }
    STATUS.is_av_in.set(av_in.into());
    #[cfg(not(feature = "boxpro"))]
    tp2825::TP2825_init(av_in, pal);
    tp2825::TP2825_Switch_Mode(pal);
    tp2825::TP2825_Switch_CH(av_in);
    set_standard(pal);
    STATUS.av_pal_w.set(pal.into());

    #[cfg(not(feature = "boxpro"))]
    {
        super::set_clocks(ffi::VIDEO_SOURCE_AV_IN, false);
        FPGA.write(0x89, 0x01);
        hdzero::HDZero_Close();
        super::set_panels(super::Timing::Lines720, 0x11);
    }
    #[cfg(feature = "boxpro")]
    {
        phase::set_pixel_clocks(ffi::VIDEO_SOURCE_AV_IN);
        hdzero::HDZero_Close();
        FPGA.write(0x8c, 0x02);
        FPGA.write(0x8d, 0x1c);
    }
    // SAFETY: a plain number.
    set_original_ratio(unsafe { g_setting.source.analog_ratio } == ffi::SETTING_SOURCES_ANALOG_RATIO_4_3);
    if cfg!(not(feature = "boxpro")) {
        FPGA.write(0x8c, 0x02);
    }

    STATUS.source_mode.set(ffi::SOURCE_MODE_AV);
    select_video(true);
    screen::show(true);
}

/// Change between NTSC and PAL while the input stays the same.
#[cfg(feature = "goggle")]
#[no_mangle]
extern "C" fn Source_AV_retime() {
    let _lock = lock();
    let pal = wants_pal();
    screen::show(false);
    tp2825::TP2825_Switch_Mode(pal);
    set_standard(pal);
    STATUS.av_pal_w.set(pal.into());
    screen::forget_timing();
    screen::set_timing(super::Timing::Lines720);
    screen::show(true);
}

/// What `av_valid` can be.
const NO_VIDEO: c_int = 0;
const SEARCHING: c_int = 1;
const LOCKED: c_int = 2;

/// How often a new state has to be seen before it counts.
const TIMES_TO_LOCK: u32 = 10;
const TIMES_TO_DROP: u32 = 5;
/// For a change of the standard. On the first goggles, the sign of PAL also
/// flickers with NTSC.
const TIMES_FOR_NTSC: u32 = 1;
const TIMES_FOR_PAL: u32 = if cfg!(feature = "goggle") { 10 } else { 1 };

#[derive(Default)]
pub struct Detector {
    last: Option<bool>,
    /// How often `last` was seen again.
    times: u32,
    lock_times: u32,
    #[cfg(feature = "boxpro")]
    orbit_wait: u32,
}

fn status() -> u8 {
    TP2825.read(0x01)
}

fn select_input(input: usize) {
    STATUS.is_av_in.set(input as c_int);
    tp2825::TP2825_Switch_CH(input != 0);
}

/// Whether the video is of the standard that is not set.
fn is_other_standard(status: u8, pal: bool) -> bool {
    if cfg!(feature = "goggle") {
        // With PAL video in NTSC mode, bit 5 never comes together with bit 2.
        // SAFETY: a plain number.
        let allowed = unsafe { g_setting.source.analog_auto };
        allowed && if pal { status & 0xae == 0x28 } else { status & 0x8c == 0x0c }
    } else {
        status & 0xc9 == if pal { 0x48 } else { 0x49 }
    }
}

impl Detector {
    /// In the menu: look whether there is video, first on one input, then on the
    /// other.
    fn look(&mut self) {
        let input = STATUS.is_av_in.get() as usize & 1;
        if cfg!(feature = "boxpro") {
            if input == 0 {
                STATUS.av_valid[1].set(NO_VIDEO);
                select_input(1);
                self.last = None;
            }
            let found = matches!(status() & 0xc9, 0x48 | 0x49);
            if self.last == Some(found) {
                STATUS.av_valid[1].set(found.into());
            }
            self.last = Some(found);
        } else {
            let status = status();
            tp2825::TP2825_Set_Clamp(0);
            let found = status & 0x80 == 0;
            if self.last == Some(found) {
                let pal = if cfg!(feature = "goggle") { status & 0xac == 0x2c } else { status & 0x01 == 0 };
                STATUS.av_valid[input].set(found.into());
                STATUS.av_pal[input].set(pal.into());
                select_input(1 - input);
                self.last = None;
            } else {
                self.last = Some(found);
            }
            self.lock_times = 0;
        }
        self.times = 0;
    }

    /// While the video is on the screen. True if the recorder has to start again.
    fn watch(&mut self) -> bool {
        let mut status = status();
        let pal = STATUS.av_pal_w.get() != 0;
        let mut other = is_other_standard(status, pal);
        if self.last == Some(other) {
            self.times = TIMES_FOR_PAL.min(self.times + 1);
        } else {
            self.last = Some(other);
            self.times = 0;
        }

        // Real PAL video shows the sign every time. Do not wait a second to be
        // sure of it.
        if cfg!(feature = "goggle") && other && !pal && (1..TIMES_FOR_PAL).contains(&self.times) {
            for _ in self.times + 1..TIMES_FOR_PAL {
                crate::driver::sleep_us(20_000);
                status = self::status();
                if status & 0x8c != 0x0c {
                    other = false;
                    break;
                }
            }
            self.last = Some(other);
            self.times = if other { TIMES_FOR_PAL } else { 0 };
        }

        let needed = if pal { TIMES_FOR_NTSC } else { TIMES_FOR_PAL };
        if other && self.times >= needed {
            info!("analog video is {}, status {status:02x}", if pal { "NTSC" } else { "PAL" });
            change_standard(!pal);
            return true;
        }
        self.follow(status)
    }

    /// Whether there is video, and it is stable.
    fn follow(&mut self, status: u8) -> bool {
        let has = |bits| status & bits == bits;
        let lost = has(0x80) || (cfg!(feature = "goggle2") && status & 0x6a == 0);
        let lines = has(if cfg!(feature = "goggle") { 0x28 } else { 0x60 });
        let stable = has(0x68);

        let valid = &STATUS.av_valid[STATUS.is_av_in.get() as usize & 1];
        let before = valid.get();
        match before {
            NO_VIDEO if lines || stable => valid.set(SEARCHING),
            SEARCHING | LOCKED if lost => {
                self.lock_times = 0;
                valid.set(NO_VIDEO);
            }
            SEARCHING | LOCKED if stable == (before == LOCKED) => self.lock_times = 0,
            SEARCHING | LOCKED => {
                self.lock_times += 1;
                let (needed, next) =
                    if before == LOCKED { (TIMES_TO_DROP, SEARCHING) } else { (TIMES_TO_LOCK, LOCKED) };
                if self.lock_times >= needed {
                    self.lock_times = 0;
                    valid.set(next);
                }
            }
            _ => {}
        }

        let now = valid.get();
        #[cfg(feature = "goggle")]
        tp2825::TP2825_Set_Clamp(if now == SEARCHING && stable { 2 } else { now });
        #[cfg(feature = "boxpro")]
        self.move_picture(now);
        cfg!(feature = "goggle") && before == SEARCHING && now == LOCKED
    }

    #[cfg(feature = "boxpro")]
    fn move_picture(&mut self, valid: c_int) {
        // SAFETY: a plain number.
        let level = unsafe { g_setting.osd.orbit } as c_int;
        if valid == LOCKED && level > 0 {
            if self.orbit_wait >= 180 >> level {
                tp2825::TP2825_orbit(level);
                self.orbit_wait = 0;
            } else {
                self.orbit_wait += 1;
            }
        }
    }
}

fn change_standard(pal: bool) {
    let input = STATUS.is_av_in.get() as usize & 1;
    STATUS.av_pal_w.set(pal.into());
    // The recorder reads its frame rate from here.
    STATUS.av_pal[input].set(pal.into());

    // The first goggles would show a torn picture. There, the main thread calls
    // `Source_AV_retime` when it sees the request.
    if cfg!(not(feature = "goggle")) {
        tp2825::TP2825_Switch_Mode(pal);
        let timing = if pal { ffi::VDPO_TMG_720P50 } else { ffi::VDPO_TMG_720P60 };
        if STATUS.vdpo_tmg.get() != timing {
            screen::show(false);
            set_standard(pal);
            screen::show(true);
        }
    }
    STATUS.av_valid[input].set(NO_VIDEO);
    if cfg!(not(feature = "goggle2")) {
        // SAFETY: a plain number, and C strings.
        unsafe {
            g_setting.source.analog_format = pal.into();
            let (section, key) = (c"source".as_ptr(), c"analog_format".as_ptr());
            ffi::ini_putl(section, key, pal.into(), ffi::SETTING_INI.as_ptr().cast());
        }
    }
    if cfg!(feature = "goggle") {
        STATUS.av_reinit_req.set(1);
    }
}

/// 1 if the recorder has to start again.
#[no_mangle]
extern "C" fn AV_in_detect() -> c_int {
    let mut detectors = lock();
    let detector = &mut detectors.get_or_insert_default().analog;
    match STATUS.source_mode.get() {
        ffi::SOURCE_MODE_UI => detector.look(),
        ffi::SOURCE_MODE_AV => return detector.watch().into(),
        // The C drivers of both goggles read it always.
        _ if cfg!(not(feature = "boxpro")) => {
            status();
        }
        _ => {}
    }
    0
}
