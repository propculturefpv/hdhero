//! The HDMI input.

use std::ffi::c_int;

use super::{apply, hdzero, lock, screen, select_video, STATUS};
use crate::driver::i2c::FPGA;
use crate::driver::it66021;
use crate::ffi::{self, hdmiin_vtmg_t, vdpo_tmg_t, video_resolution_t, video_source_t};
use crate::log::info;
use crate::util::execute;

#[no_mangle]
extern "C" fn Source_HDMI_in() {
    let _lock = lock();
    screen::show(false);
    FPGA.write(0x8c, 0x00);
    hdzero::HDZero_Close();
    if cfg!(feature = "boxpro") {
        // SAFETY: a plain number.
        super::Display_Osd(unsafe { ffi::g_setting.record.osd });
    } else {
        if cfg!(feature = "goggle") {
            FPGA.write(0x8c, 0x04);
        }
        FPGA.write(0x84, 0x00);
    }
    STATUS.source_mode.set(ffi::SOURCE_MODE_HDMIIN);
    select_video(true);
}

/// What to set for a timing that arrives.
struct Setting {
    output: (&'static str, vdpo_tmg_t),
    record: video_resolution_t,
    clocks: video_source_t,
    input: u8,
}

const HD_50: (&str, vdpo_tmg_t) = ("720p50", ffi::VDPO_TMG_720P50);
const HD_60: (&str, vdpo_tmg_t) = ("720p60", ffi::VDPO_TMG_720P60);
/// The output calls this mode 30, but it runs at 100.
const HD_100: (&str, vdpo_tmg_t) = ("720p30", ffi::VDPO_TMG_720P100);
#[cfg(feature = "boxpro")]
const FULL_50: (&str, vdpo_tmg_t) = HD_50;
#[cfg(feature = "boxpro")]
const FULL_60: (&str, vdpo_tmg_t) = HD_60;
#[cfg(not(feature = "boxpro"))]
const FULL_50: (&str, vdpo_tmg_t) = ("1080p50", ffi::VDPO_TMG_1080P50);
#[cfg(not(feature = "boxpro"))]
const FULL_60: (&str, vdpo_tmg_t) = ("1080p60", ffi::VDPO_TMG_1080P60);

fn setting(timing: hdmiin_vtmg_t) -> Option<Setting> {
    let (output, record, clocks, input) = match timing {
        ffi::HDMIIN_VTMG_1080P60 => (FULL_60, ffi::VR_1080P60, ffi::VIDEO_SOURCE_HDMI_IN_1080P60, 0x00),
        ffi::HDMIIN_VTMG_1080P50 => (FULL_50, ffi::VR_1080P50, ffi::VIDEO_SOURCE_HDMI_IN_1080P50, 0x20),
        ffi::HDMIIN_VTMG_1080Pother if cfg!(feature = "goggle") => {
            (FULL_50, ffi::VR_1080P50, ffi::VIDEO_SOURCE_HDMI_IN_1080POTHER, 0x40)
        }
        ffi::HDMIIN_VTMG_1080Pother => {
            let record = if cfg!(feature = "boxpro") { ffi::VR_1080P50 } else { ffi::VR_1080P60 };
            (FULL_60, record, ffi::VIDEO_SOURCE_HDMI_IN_1080P60, 0x40)
        }
        ffi::HDMIIN_VTMG_720P50 => (HD_50, ffi::VR_720P50, ffi::VIDEO_SOURCE_HDMI_IN_720P50, 0x60),
        ffi::HDMIIN_VTMG_720P60 => (HD_60, ffi::VR_720P60, ffi::VIDEO_SOURCE_HDMI_IN_720P60, 0x80),
        ffi::HDMIIN_VTMG_720P100 => (HD_100, ffi::VR_540P90, ffi::VIDEO_SOURCE_HDMI_IN_720P100, 0xa0),
        _ => return None,
    };
    Some(Setting { output, record, clocks, input })
}

/// `clock` is how the receiver measures the pixel clock: the lower, the faster.
fn show(timing: hdmiin_vtmg_t, clock: c_int) {
    screen::show(false);
    FPGA.write(0x8c, 0x00);
    let Some(Setting { output: (output, output_timing), record, clocks, input }) = setting(timing) else { return };
    execute(&format!("dispw -s vdpo {output}"));
    // SAFETY: made for being called from here, under the lock.
    unsafe { ffi::dvr_update_vi_conf(record) };
    STATUS.vdpo_tmg.set(output_timing);

    #[cfg(not(feature = "boxpro"))]
    {
        use super::{Timing, FULL_HD_60};
        super::set_clocks(clocks, clock < 63);
        FPGA.write(0x80, input);
        let (panel, feed) = match timing {
            ffi::HDMIIN_VTMG_1080P60 => (FULL_HD_60, 0x00),
            ffi::HDMIIN_VTMG_1080P50 | ffi::HDMIIN_VTMG_1080Pother => (Timing::Lines1080, 0x00),
            ffi::HDMIIN_VTMG_720P100 => (Timing::Lines720, 0x01),
            _ => (Timing::Lines720, 0x11),
        };
        super::set_panels(panel, feed);
        FPGA.write(0x8c, 0x04);
        apply();
    }
    #[cfg(feature = "boxpro")]
    {
        let _ = clock;
        let fast = [ffi::HDMIIN_VTMG_1080P60, ffi::HDMIIN_VTMG_1080P50, ffi::HDMIIN_VTMG_720P100].contains(&timing);
        let clocks_last = timing == ffi::HDMIIN_VTMG_1080P50;
        FPGA.write(0x8d, if fast { 0x04 } else { 0x14 });
        if !clocks_last {
            super::phase::set_pixel_clocks(clocks);
        }
        FPGA.write(0x80, input);
        FPGA.write(0x8c, 0x04);
        apply();
        if clocks_last {
            super::phase::set_pixel_clocks(clocks);
        }
    }
    STATUS.hdmiin_vtmg.set(timing);
    screen::show(true);
}

/// A source that was on before the goggles never saw them being plugged in.
/// After this many calls without a picture, the receiver starts again, which
/// looks like pulling the cable. That is about 2 seconds, then every 4.
const FIRST_TRY: u32 = 20;
const NEXT_TRY: u32 = 40;

pub struct Detector {
    timing: Option<hdmiin_vtmg_t>,
    color_space: Option<c_int>,
    calls_until_try: u32,
}

impl Default for Detector {
    fn default() -> Self {
        Self { timing: None, color_space: None, calls_until_try: FIRST_TRY }
    }
}

impl Detector {
    /// True if the recorder has to start again.
    fn check(&mut self) -> bool {
        let had_signal = STATUS.hdmiin_valid.get() != 0;
        let signal = it66021::IT66021_Sig_det();
        STATUS.hdmiin_valid.set(signal);
        if signal != 0 {
            self.calls_until_try = FIRST_TRY;
        } else {
            self.calls_until_try -= 1;
            if self.calls_until_try == 0 {
                self.calls_until_try = NEXT_TRY;
                info!("HDMI input: no signal, starting the receiver again");
                it66021::IT66021_init();
            }
        }

        let shown = STATUS.source_mode.get() == ffi::SOURCE_MODE_HDMIIN;
        if !shown || signal == 0 {
            if shown && had_signal {
                apply();
            }
            (self.timing, self.color_space) = (None, None);
            return false;
        }
        let (timing, clock) = it66021::timing_of_input();
        let changed = self.timing != Some(timing);
        if changed {
            info!("HDMI input: timing {timing}");
            self.timing = Some(timing);
            show(timing, clock);
        }
        let color_space = it66021::IT66021_Get_CS();
        if self.color_space != Some(color_space) {
            info!("HDMI input: color space {color_space}");
            self.color_space = Some(color_space);
            it66021::IT66021_Set_CSMatrix(color_space);
        }
        changed
    }
}

/// 1 if the recorder has to start again.
#[no_mangle]
extern "C" fn HDMI_in_detect() -> c_int {
    let mut detectors = lock();
    let used = [ffi::SOURCE_MODE_UI, ffi::SOURCE_MODE_HDMIIN].contains(&STATUS.source_mode.get());
    (used && detectors.get_or_insert_default().hdmi.check()).into()
}
