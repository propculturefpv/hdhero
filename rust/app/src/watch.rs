//! The threads that watch the video signals, the temperatures and the SD card.

use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::thread::Builder;

use crate::driver::sleep_us;
use crate::ffi::{self, g_hw_stat, g_setting, g_source_info, rx_status};
use crate::log::{error, info};
use crate::shared::Shared;
use crate::util::time_s;

type Callback = Option<unsafe extern "C" fn()>;

/// Called once when it is known whether there is a card, and later for each card
/// that is put in.
#[no_mangle]
static sdcard_ready_cb: Shared<Callback> = Shared::new(None);

extern "C" {
    /// Whether a card was there when the goggles started: 1 or 0, and then -1.
    static g_bootup_sdcard_state: AtomicI32;
    /// Not in `ffi`, which has the functions of the Goggles 2.
    #[cfg(feature = "goggle")]
    fn Source_AV_retime();
}

#[no_mangle]
extern "C" fn create_threads() -> c_int {
    type Main = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
    let threads: [(&str, Main); 6] = [
        ("storage", watch_card),
        ("subtitles", ffi::thread_telemetry_srt),
        ("peripheral", watch_signals),
        ("version", ffi::thread_version),
        ("osd", ffi::thread_osd),
        ("rssi", ffi::thread_rtc6715_rssi),
    ];
    let mut result = 0;
    for (index, (name, run)) in threads.into_iter().enumerate() {
        // SAFETY: they expect a thread of their own, and use no argument.
        let run = move || {
            let _ = unsafe { run(std::ptr::null_mut()) };
        };
        if let Err(e) = Builder::new().name(name.into()).spawn(run) {
            error!("cannot start the thread {name}: {e}");
            // It flies without the first two.
            if index >= 2 {
                result = -1;
            }
        }
    }
    result
}

extern "C" fn watch_signals(_: *mut c_void) -> *mut c_void {
    let mut recording = Recording::default();
    let mut round = 0;
    loop {
        for _ in 0..51 {
            sleep_us(2000);
        }
        // SAFETY: these belong to this thread, and plain numbers.
        unsafe {
            ffi::fans_auto_ctrl();
            if round == 4 {
                ffi::battery_update();
                read_temperatures();
            }
            let mut changed = ffi::HDZERO_detect();
            changed |= ffi::AV_in_detect();
            g_source_info.av_in_status = g_hw_stat.av_valid[1] as u8;
            g_source_info.av_bay_status = g_hw_stat.av_valid[0] as u8;
            // PAL instead of NTSC, or the other way around.
            #[cfg(feature = "goggle")]
            if g_hw_stat.av_reinit_req != 0 && g_hw_stat.source_mode == ffi::SOURCE_MODE_AV {
                g_hw_stat.av_reinit_req = 0;
                Source_AV_retime();
            }
            changed |= ffi::HDMI_in_detect();
            g_source_info.hdmi_in_status = g_hw_stat.hdmiin_valid as u8;
            ffi::g_latency_locked = ffi::Get_VideoLatancy_status() != 0;
            recording.check(changed != 0);
            ffi::scan_core_hdz_bw_tick();
            #[cfg(not(feature = "goggle"))]
            ffi::scan_core_idle_tick();
        }
        round = (round + 1) % 5;
    }
}

fn read_temperatures() {
    // SAFETY: plain numbers.
    unsafe {
        if cfg!(feature = "boxpro") {
            // It has only one sensor.
            ffi::g_temperature.top = ffi::nct_read_temperature(ffi::NCT_RIGHT);
        } else {
            ffi::g_temperature.top = ffi::nct_read_temperature(ffi::NCT_TOP);
            ffi::g_temperature.left = ffi::nct_read_temperature(ffi::NCT_LEFT) + 100;
            ffi::g_temperature.right = ffi::nct_read_temperature(ffi::NCT_RIGHT);
        }
    }
}

/// Starts and stops recordings when a picture comes and goes.
#[derive(Default)]
struct Recording {
    /// For how many rounds the signal is there or gone, whichever is news.
    rounds: u32,
    /// Since when it has been gone for sure, in seconds.
    lost_at: Option<u32>,
}

impl Recording {
    const LOST_ROUNDS: u32 = 20;
    const FOUND_ROUNDS: u32 = 10;

    fn forget(&mut self) {
        *self = Self::default();
    }

    /// `changed` if the video format is a different one now.
    fn check(&mut self, changed: bool) {
        // SAFETY: plain numbers, and functions that any thread may call.
        unsafe {
            let source = g_source_info.source;
            if source == ffi::SOURCE_HDZERO {
                ffi::DM5680_req_rssi();
                ffi::DM5680_req_vldflg();
            }
            if source == ffi::SOURCE_HDZERO || source == ffi::SOURCE_AV_MODULE && cfg!(not(feature = "goggle")) {
                ffi::tune_channel_timer();
            }
            let is_valid = match source {
                ffi::SOURCE_HDMI_IN => g_source_info.hdmi_in_status != 0,
                ffi::SOURCE_AV_IN => g_source_info.av_in_status != 0,
                ffi::SOURCE_AV_MODULE => g_source_info.av_bay_status != 0,
                _ => rx_status[0].rx_valid != 0 || rx_status[1].rx_valid != 0,
            };
            if g_setting.ht.alarm_state == ffi::SETTING_HT_ALARM_STATE_VIDEO {
                g_setting.ht.alarm_on_video = is_valid;
            }
            if g_setting.record.mode_manual || !ffi::g_sdcard_enable || ffi::g_app_state != ffi::APP_STATE_VIDEO {
                return;
            }

            // A file can only have one format.
            if changed {
                match source {
                    ffi::SOURCE_HDZERO | ffi::SOURCE_HDMI_IN => {
                        info!("the video format has changed");
                        ffi::dvr_cmd(ffi::DVR_STOP);
                        if source == ffi::SOURCE_HDZERO {
                            ffi::dvr_stop_live();
                        }
                        self.forget();
                    }
                    _ if ffi::dvr_is_recording => {
                        info!("the video format has changed");
                        ffi::dvr_cmd(ffi::DVR_STOP);
                        ffi::dvr_cmd(ffi::DVR_START);
                        self.lost_at = None;
                    }
                    _ => {}
                }
            }

            if !ffi::dvr_is_recording {
                self.lost_at = None;
                self.rounds = if is_valid { self.rounds + 1 } else { 0 };
                if self.rounds >= Self::FOUND_ROUNDS {
                    self.rounds = 0;
                    info!("signal found");
                    if ffi::dvr_space_allows_start() {
                        ffi::dvr_auto_start();
                    }
                }
            } else if is_valid {
                self.forget();
            } else {
                self.rounds = (self.rounds + 1).min(Self::LOST_ROUNDS);
                if self.rounds == Self::LOST_ROUNDS {
                    // The pilot may want one file in spite of short gaps.
                    let delay = if source == ffi::SOURCE_HDMI_IN { 0 } else { g_setting.record.stop_delay_seconds };
                    let lost_at = *self.lost_at.get_or_insert_with(|| time_s());
                    if time_s() - lost_at >= u32::from(delay) {
                        self.forget();
                        info!("signal lost");
                        g_setting.ht.alarm_on_video = false;
                        ffi::dvr_cmd(ffi::DVR_STOP);
                    }
                }
            }
        }
    }
}

/// Slow questions about the card must not hold up the signals.
extern "C" fn watch_card(_: *mut c_void) -> *mut c_void {
    let mut card = Card { is_new: true, was_there: false };
    loop {
        card.check();
        // SAFETY: a plain number, and a function for any thread.
        unsafe {
            if ffi::g_sdcard_enable {
                ffi::sdcard_update_free_size();
            }
        }
        sleep_us(250_000);
    }
}

struct Card {
    /// The next card that is there has not been checked for damage.
    is_new: bool,
    was_there: bool,
}

impl Card {
    fn check(&mut self) {
        // SAFETY: plain numbers, and functions for this thread.
        unsafe {
            // Not before the menu is there, and not while the card is in use.
            if !ffi::page_storage_was_sd_repair_invoked()
                || ffi::page_storage_is_sd_repair_active()
                || ffi::page_storage_is_sd_format_active()
            {
                return;
            }
            let is_there = ffi::sdcard_mounted();
            ffi::g_sdcard_enable = is_there;
            if !is_there {
                ffi::g_sdcard_ready = false;
            }

            let at_boot = g_bootup_sdcard_state.load(Relaxed);
            if at_boot != -1 {
                // One was seen at boot, but it is not mounted yet.
                if at_boot == 1 && !is_there {
                    return;
                }
                if at_boot == 1 {
                    ffi::sdcard_update_free_size();
                    // It is about to be checked.
                    (self.is_new, self.was_there) = (false, true);
                }
                call_back();
                g_bootup_sdcard_state.store(-1, Relaxed);
                sdcard_ready_cb.set(Some(ffi::page_storage_init_auto_sd_repair));
                return;
            }

            ffi::g_sdcard_ready = true;
            if is_there && !self.was_there || ffi::g_sdcard_det_req {
                ffi::sdcard_update_free_size();
                ffi::g_sdcard_det_req = false;
                ffi::g_sdcard_ready = false;
            }
            if self.is_new && is_there {
                if call_back() {
                    ffi::g_sdcard_ready = false;
                }
                self.is_new = false;
            } else if !is_there && self.was_there {
                ffi::g_sdcard_ready = false;
                self.is_new = true;
            }
            if ffi::record_pending && ffi::g_sdcard_ready && ffi::dvr_space_allows_start() {
                ffi::dvr_auto_start();
            }
            self.was_there = is_there;
        }
    }
}

fn call_back() -> bool {
    let callback = sdcard_ready_cb.get();
    // SAFETY: C stores only functions without arguments.
    unsafe { callback.map(|callback| callback()).is_some() }
}
