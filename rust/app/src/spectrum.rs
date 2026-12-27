//! Sweeps the analog receiver over all frequencies and shows how strong the
//! signal is on each.

use std::ffi::{c_char, c_int, c_uint};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::thread::JoinHandle;

use crate::driver::{gpadc, rtc6715};
use crate::ffi::{self, spectrum_bin_t, spectrum_t};
use crate::log::{error, info};
use crate::util::time_ms;

/// How long the signal strength takes to follow a new frequency. The normal way
/// to tune waits 10 ms after each write, to lock on to a picture.
const SETTLE_US: u32 = 2000;
/// For each frequency. The average of these is steadier.
const SAMPLES: usize = 2;

const NO_BIN: spectrum_bin_t = spectrum_bin_t { freq_mhz: 0, rssi_mv: 0, peak_mv: 0 };
const EMPTY: spectrum_t = spectrum_t {
    start_mhz: 0,
    stop_mhz: 0,
    step_mhz: 0,
    bin_count: 0,
    sweeps: 0,
    sweep_ms: 0,
    fast_adc: false,
    running: false,
    bins: [NO_BIN; ffi::SPECTRUM_MAX_BINS as usize],
};

static STATE: Mutex<spectrum_t> = Mutex::new(EMPTY);
static RUN: AtomicBool = AtomicBool::new(false);
static SWEEP: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// Bands A, B, E, F, R and L, eight channels each.
fn channels() -> [u16; ffi::SPECTRUM_CHANNEL_COUNT as usize] {
    // SAFETY: a constant table.
    unsafe { ffi::scan_analog_idx_to_mhz }
}

#[no_mangle]
extern "C" fn spectrum_channel_freq(index: c_int) -> u16 {
    usize::try_from(index).ok().and_then(|index| channels().get(index).copied()).unwrap_or(0)
}

/// The nearest channel within 10 MHz, or -1.
#[no_mangle]
extern "C" fn spectrum_nearest_channel(mhz: u16) -> c_int {
    let distances = channels().map(|channel| channel.abs_diff(mhz));
    let nearest = (0..).zip(distances).min_by_key(|&(_, distance)| distance);
    nearest.filter(|&(_, distance)| distance <= 10).map_or(-1, |(index, _)| index)
}

/// Like "F2".
#[no_mangle]
unsafe extern "C" fn spectrum_channel_name(index: c_int, buffer: *mut c_char, size: c_uint) {
    if buffer.is_null() || size < 3 {
        return;
    }
    let name = match usize::try_from(index) {
        Ok(index) if index < channels().len() => {
            format!("{}{}", ["A", "B", "E", "F", "R", "L"][index / 8], index % 8 + 1)
        }
        _ => String::new(),
    };
    // SAFETY: the caller passes a buffer of this size.
    unsafe { crate::c::put(buffer, size as c_int, &name) };
}

fn sample_mv(mhz: u16, fast: bool) -> Option<i32> {
    if cfg!(feature = "emulator") {
        // Two signals, to have something to look at.
        let hill = |center: u16, width: i32, slope| slope * (width - i32::from(mhz.abs_diff(center))).max(0);
        return Some(500 + hill(5658, 20, 40) + hill(5800, 14, 35));
    }
    let value = if fast { gpadc::read_fast() } else { gpadc::read() };
    value.filter(|&value| value >= 0).map(|value| 3300 * value / 4096)
}

fn sweep() {
    let spectrum_t { bins, bin_count, fast_adc, .. } = *STATE.lock().unwrap();
    // Always the same during a sweep, so only once.
    rtc6715::prepare();
    while RUN.load(Relaxed) {
        let start = time_ms();
        for (index, bin) in bins[..usize::from(bin_count)].iter().enumerate() {
            if !RUN.load(Relaxed) {
                return;
            }
            // The scan code turns the receiver off if nothing uses it.
            // SAFETY: any thread may call this.
            unsafe { ffi::scan_core_notify_analog_powered_on() };
            rtc6715::tune(bin.freq_mhz, SETTLE_US);
            let samples = [(); SAMPLES].map(|()| sample_mv(bin.freq_mhz, fast_adc));
            let count = samples.iter().flatten().count() as i32;
            if count > 0 {
                let mv = (samples.iter().flatten().sum::<i32>() / count) as u16;
                let bin = &mut STATE.lock().unwrap().bins[index];
                bin.rssi_mv = mv;
                bin.peak_mv = bin.peak_mv.max(mv);
            }
        }
        if RUN.load(Relaxed) {
            let mut state = STATE.lock().unwrap();
            state.sweep_ms = time_ms().wrapping_sub(start);
            state.sweeps += 1;
        }
    }
}

#[no_mangle]
extern "C" fn spectrum_start(start_mhz: u16, stop_mhz: u16, step_mhz: u16) {
    spectrum_stop();

    const STEP: u16 = ffi::RTC6715_FREQ_STEP_MHZ as u16;
    let start = start_mhz.max(ffi::RTC6715_FREQ_MIN_MHZ as u16);
    let mut stop = stop_mhz.min(ffi::RTC6715_FREQ_MAX_MHZ as u16);
    if stop <= start {
        stop = start + STEP;
    }
    let step = (step_mhz - step_mhz % STEP).max(STEP);
    let count = ((stop - start) / step + 1).min(ffi::SPECTRUM_MAX_BINS as u16);

    let mut state = EMPTY;
    (state.start_mhz, state.stop_mhz) = (start, start + (count - 1) * step);
    (state.step_mhz, state.bin_count) = (step, count);
    state.fast_adc = gpadc::prepare_fast();
    for (bin, index) in state.bins.iter_mut().zip(0..count) {
        bin.freq_mhz = start + index * step;
    }
    info!("spectrum: {start} to {} MHz, step {step}, fast: {}", state.stop_mhz, state.fast_adc);
    RUN.store(true, Relaxed);
    match std::thread::Builder::new().spawn({
        state.running = true;
        *STATE.lock().unwrap() = state;
        sweep
    }) {
        Ok(thread) => *SWEEP.lock().unwrap() = Some(thread),
        Err(error) => {
            error!("spectrum: {error}");
            RUN.store(false, Relaxed);
            STATE.lock().unwrap().running = false;
        }
    }
}

/// Also gives the receiver back, on the channel that the pilot had chosen.
#[no_mangle]
pub extern "C" fn spectrum_stop() {
    let Some(thread) = SWEEP.lock().unwrap().take() else { return };
    RUN.store(false, Relaxed);
    let _ = thread.join();
    STATE.lock().unwrap().running = false;
    // SAFETY: a plain number.
    let channel = c_int::from(unsafe { ffi::g_setting.source.analog_channel }) - 1;
    rtc6715::set_channel(channel);
    info!("spectrum: stopped");
}

#[no_mangle]
extern "C" fn spectrum_is_running() -> bool {
    RUN.load(Relaxed)
}

#[no_mangle]
extern "C" fn spectrum_reset_peaks() {
    STATE.lock().unwrap().bins.iter_mut().for_each(|bin| bin.peak_mv = 0);
}

#[no_mangle]
unsafe extern "C" fn spectrum_get(state: *mut spectrum_t) {
    if !state.is_null() {
        // SAFETY: the caller passes room for one.
        unsafe { state.write(*STATE.lock().unwrap()) };
    }
}
