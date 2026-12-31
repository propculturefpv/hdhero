//! Video from the HDZero receivers.

use std::ffi::c_int;

use super::{apply, lock, screen, select_video, set_original_ratio, set_output, turn_color_filter_off, STATUS};
use crate::driver::i2c::FPGA;
use crate::driver::{dm5680, dm6302};
use crate::ffi::{self, video_resolution_t};
use crate::log::info;

#[no_mangle]
pub extern "C" fn HDZero_open(narrow: c_int) {
    if narrow != STATUS.hdz_bw.get() {
        HDZero_Close();
    }
    if STATUS.hdzero_open.get() == 0 {
        STATUS.hdz_bw.set(narrow);
        dm5680::DM5680_SetBR(narrow as u8);
        if !dm6302::init(narrow as u8 != 0) && cfg!(feature = "goggle") {
            HDZero_Close();
            dm5680::DM5680_clear_vldflg();
            return;
        }
        dm5680::run_baseband(1);
        STATUS.hdzero_open.set(1);
        info!("HDZero: open");
    }
}

#[no_mangle]
pub extern "C" fn HDZero_Close() {
    dm5680::run_baseband(0);
    dm5680::reset_radio(0);
    STATUS.hdzero_open.set(0);
    STATUS.m0_open.set(0);
    info!("HDZero: closed");
}

/// How the receivers send the picture, for the FPGA.
struct Timing {
    /// Registers `SCAN`.
    scan: &'static [u8],
    /// Pixels in a line, with the pause after it.
    line: u16,
    /// Registers `SIZE`.
    size: [u8; 7],
}

#[cfg(feature = "boxpro")]
const SCAN: &[u8] = &[0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x48, 0x49, 0x4a, 0x4b, 0x4c];
#[cfg(not(feature = "boxpro"))]
const SCAN: &[u8] = &[0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x4b, 0x4c];
const SIZE: [u8; 7] = [0x52, 0x53, 0x54, 0x61, 0x63, 0x65, 0x66];

const SIZE_540: [u8; 7] = [0x48, 0x48, 0x66, 0x71, 0x5a, 0x96, 0x00];
const SIZE_720: [u8; 7] = [0x5f, 0x5f, 0x88, 0x96, 0x78, 0xc8, 0x00];
const SIZE_1080: [u8; 7] = [0x8f, 0x8f, 0xcc, 0xe1, 0xb4, 0x2c, 0x01];

impl Timing {
    fn set(&self, original_ratio: bool) {
        for (&register, &value) in SCAN.iter().zip(self.scan) {
            FPGA.write(register, value);
        }
        let [low, high] = self.line.to_le_bytes();
        FPGA.program(&[(0x4d, low), (0x4e, high)]);
        if cfg!(not(feature = "boxpro")) {
            FPGA.write(0x4f, 0x00);
        }
        for (register, value) in SIZE.into_iter().zip(self.size) {
            FPGA.write(register, value);
        }
        set_original_ratio(original_ratio);
        apply();
    }
}

#[cfg(not(feature = "boxpro"))]
mod goggles {
    use super::super::{set_clocks, set_panels, Timing as Panel, FULL_HD_60};
    use super::*;

    const SCAN_540: &[u8] = &[0xc0, 0x23, 0x1c, 0x4b, 0x44, 0x33, 0x00, 0x00, 0x28, 0x84, 0x00, 0x05, 0x11];
    const SCAN_540_90: &[u8] = &[0xc0, 0x23, 0x1c, 0xaa, 0x45, 0x39, 0x00, 0x00, 0x28, 0xdd, 0x01, 0x05, 0x11];
    const SCAN_720: &[u8] = &[0x00, 0x25, 0xd0, 0x72, 0x46, 0xee, 0x00, 0x00, 0x28, 0xf7, 0x00, 0x05, 0x19];
    const SCAN_1080: &[u8] = &[0x80, 0x47, 0x38, 0x9a, 0x88, 0x64, 0x00, 0x00, 0x2c, 0xa9, 0x00, 0x05, 0x28];

    /// What the output and the panels run at.
    #[derive(Clone, Copy)]
    enum Rate {
        Hd60,
        Hd90,
        Full30,
        Full24,
    }

    /// The output for the camera that was heard last, as `app_switch_to_hdzero` sets
    /// it. Before any was heard, that is one with 1080 lines.
    #[cfg(feature = "goggle2")]
    pub fn output_now() -> &'static str {
        // SAFETY: any thread may call it.
        match unsafe { ffi::camera_video_snapshot() }.mode as video_resolution_t {
            ffi::VR_1080P30 | ffi::VR_1080P24 => "1080p60",
            ffi::VR_540P90 | ffi::VR_540P90_CROP => "720p90",
            _ => "720p60",
        }
    }

    fn show(rate: Rate, mode: video_resolution_t, is_43: bool) {
        screen::show(false);
        FPGA.write(0x8c, 0x00);
        let (output, output_timing, clocks, panel, feed) = match rate {
            Rate::Hd60 => {
                ("720p60", ffi::VDPO_TMG_720P60, ffi::VIDEO_SOURCE_HDZERO_IN_720P60_50, Panel::Lines720, 0x11)
            }
            Rate::Hd90 => ("720p90", ffi::VDPO_TMG_720P90, ffi::VIDEO_SOURCE_HDZERO_IN_720P90, Panel::Lines720, 0x01),
            Rate::Full30 | Rate::Full24 => {
                ("1080p60", ffi::VDPO_TMG_1080P60, ffi::VIDEO_SOURCE_HDZERO_IN_1080P30, FULL_HD_60, 0x00)
            }
        };
        let (input, ratio, timing) = match (rate, mode) {
            (Rate::Hd60, ffi::VR_540P60) => (0x01, true, Timing { scan: SCAN_540, line: 2000, size: SIZE_540 }),
            (Rate::Hd60, _) => {
                let line = match mode {
                    ffi::VR_960x720P60 => 1500,
                    ffi::VR_720P50 => 1980,
                    _ => 1650,
                };
                (0x00, is_43, Timing { scan: SCAN_720, line, size: SIZE_720 })
            }
            (Rate::Hd90, _) => {
                let line = if mode == ffi::VR_540P90_CROP { 1250 } else { 1328 };
                (0x03, true, Timing { scan: SCAN_540_90, line, size: SIZE_540 })
            }
            (Rate::Full30 | Rate::Full24, _) => {
                let slow = cfg!(feature = "goggle") && matches!(rate, Rate::Full24);
                let input = if slow { 0x84 } else { 0x04 };
                (input, false, Timing { scan: SCAN_1080, line: 2200, size: SIZE_1080 })
            }
        };
        set_output(output, output_timing);
        set_clocks(clocks, false);
        FPGA.write(0x80, input);
        dm5680::DM5680_SetFPS(mode as u8);
        timing.set(ratio);
        set_panels(panel, feed);
        FPGA.write(0x8c, 0x01);
        STATUS.source_mode.set(ffi::SOURCE_MODE_HDZERO);
        select_video(true);
        screen::show(true);
        turn_color_filter_off();
        STATUS.hdz_mode.set(mode as c_int);
    }

    /// Follow the camera from `before` to another mode.
    pub fn change(before: video_resolution_t, mode: video_resolution_t, is_43: bool) {
        match mode {
            ffi::VR_720P50 | ffi::VR_720P60 | ffi::VR_960x720P60 | ffi::VR_540P60 => show(Rate::Hd60, mode, is_43),
            ffi::VR_540P90 | ffi::VR_540P90_CROP => show(Rate::Hd90, mode, is_43),
            ffi::VR_1080P30 => show(Rate::Full30, mode, is_43),
            ffi::VR_1080P24 => show(Rate::Full24, mode, is_43),
            _ => info!("camera mode {mode} is not supported"),
        }
        let full = |mode| [ffi::VR_1080P30, ffi::VR_1080P24].contains(&mode);
        if full(mode) {
            super::super::fhd_req.set(1);
        } else if full(before) {
            super::super::fhd_req.set(-1);
        }
    }

    #[no_mangle]
    extern "C" fn Display_720P60_50(mode: c_int, is_43: u8) {
        let _lock = lock();
        show(Rate::Hd60, mode as _, is_43 != 0);
    }

    #[no_mangle]
    extern "C" fn Display_720P90(mode: c_int) {
        let _lock = lock();
        show(Rate::Hd90, mode as _, true);
    }

    #[no_mangle]
    extern "C" fn Display_1080P30(mode: c_int) {
        let _lock = lock();
        show(Rate::Full30, mode as _, false);
    }

    #[no_mangle]
    extern "C" fn Display_1080P24(mode: c_int) {
        let _lock = lock();
        show(Rate::Full24, mode as _, false);
    }
}
#[cfg(not(feature = "boxpro"))]
use goggles::change;
#[cfg(feature = "goggle2")]
pub use goggles::output_now;

#[cfg(feature = "boxpro")]
mod boxpro {
    use super::super::phase::set_pixel_clocks;
    use super::*;

    const SCAN_540: &[u8] = &[0xc0, 0x23, 0x1c, 0xe7, 0x43, 0x33, 0x28, 0x20, 0x00, 0x05, 0x10];
    const SCAN_720: &[u8] = &[0x00, 0x25, 0xd0, 0xdc, 0x45, 0xee, 0x28, 0x4c, 0x00, 0x05, 0x17];
    const SCAN_1080: &[u8] = &[0x00, 0x45, 0x38, 0xd0, 0x87, 0x65, 0x14, 0x1e, 0x00, 0x05, 0x22];

    fn show(mode: video_resolution_t, is_43: bool) {
        const HD_50: (&str, ffi::vdpo_tmg_t) = ("720p50", ffi::VDPO_TMG_720P50);
        const HD_60: (&str, ffi::vdpo_tmg_t) = ("720p60", ffi::VDPO_TMG_720P60);
        const HD_90: (&str, ffi::vdpo_tmg_t) = ("720p90", ffi::VDPO_TMG_720P90);
        const P540: (&[u8], [u8; 7]) = (SCAN_540, SIZE_540);
        const P720: (&[u8], [u8; 7]) = (SCAN_720, SIZE_720);
        const P1080: (&[u8], [u8; 7]) = (SCAN_1080, SIZE_1080);
        let settings = match mode {
            ffi::VR_720P50 => Some((HD_50, 0x00, P720, 1980)),
            ffi::VR_720P60 => Some((HD_60, 0x00, P720, 1650)),
            ffi::VR_960x720P60 => Some((HD_60, 0x00, P720, 1500)),
            ffi::VR_540P60 => Some((HD_60, 0x01, P540, 2000)),
            ffi::VR_540P90 => Some((HD_90, 0x03, P540, 1328)),
            ffi::VR_540P90_CROP => Some((HD_90, 0x03, P540, 1250)),
            ffi::VR_1080P30 => Some((HD_60, 0x04, P1080, 2200)),
            ffi::VR_1080P24 => Some((HD_50, 0x84, P1080, 2200)),
            _ => None,
        };
        screen::show(false);
        FPGA.write(0x8c, 0x00);
        FPGA.write(0x8d, 0x15);
        if let Some(((output, output_timing), input, ..)) = settings {
            set_output(output, output_timing);
            FPGA.write(0x80, input);
            set_pixel_clocks(if output_timing == ffi::VDPO_TMG_720P90 {
                ffi::VIDEO_SOURCE_HDZERO_IN_720P90
            } else {
                ffi::VIDEO_SOURCE_HDZERO_IN_720P60_50
            });
        }
        dm5680::DM5680_SetFPS(mode as u8);
        if let Some((_, _, (scan, size), line)) = settings {
            Timing { scan, line, size }.set(is_43);
        } else {
            set_original_ratio(is_43);
            apply();
        }
        STATUS.source_mode.set(ffi::SOURCE_MODE_HDZERO);
        select_video(true);
        screen::show(true);
        FPGA.write(0x8c, 0x01);
        turn_color_filter_off();
        STATUS.hdz_mode.set(mode as c_int);
    }

    pub fn change(_before: video_resolution_t, mode: video_resolution_t, is_43: bool) {
        show(mode, is_43);
    }

    #[no_mangle]
    extern "C" fn Display_HDZ(mode: c_int, is_43: c_int) {
        let _lock = lock();
        show(mode as _, is_43 != 0);
    }
}
#[cfg(feature = "boxpro")]
use boxpro::change;

#[derive(Default)]
pub struct Detector {
    is_43: bool,
}

impl Detector {
    /// Follow the camera. True if the picture has changed its size or rate.
    fn check(&mut self) -> bool {
        // SAFETY: made for being called from any thread.
        let camera = unsafe { ffi::camera_video_snapshot() };
        let (before, is_43) = (STATUS.hdz_mode.get() as video_resolution_t, camera.is_43 != 0);
        let changed = camera.mode != before;
        if changed {
            info!("camera mode {before} -> {}", camera.mode);
            change(before, camera.mode, is_43);
            // SAFETY: made for being called from here, under the lock.
            unsafe {
                ffi::dvr_update_vi_conf(camera.mode);
                ffi::dvr_stop_live();
            }
        }
        if changed || is_43 != self.is_43 {
            self.is_43 = is_43;
            set_original_ratio(is_43 && camera.mode != ffi::VR_720P50);
        }
        changed
    }
}

/// 1 if the recorder has to start again.
#[no_mangle]
extern "C" fn HDZERO_detect() -> c_int {
    let mut detectors = lock();
    let hdzero = STATUS.source_mode.get() == ffi::SOURCE_MODE_HDZERO;
    (hdzero && detectors.get_or_insert_default().hdzero.check()).into()
}
