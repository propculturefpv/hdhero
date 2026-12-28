//! All channels, and which of them has a signal. Also gets a lost picture back:
//! the transmitter may have changed its bandwidth, or be of the other kind.

use std::ffi::c_int;

use crate::driver::sleep_us;
use crate::ffi::{self, g_app_state, g_hw_stat, g_setting, g_source_info, rx_status, scan_freq_entry_t};
use crate::log::info;
use crate::lvgl::Lock;
use crate::settings::g_hdz_detected_bw;
use crate::shared::Shared;

const WIDE: u8 = ffi::SETTING_SOURCES_HDZERO_BW_WIDE as u8;
const NARROW: u8 = ffi::SETTING_SOURCES_HDZERO_BW_NARROW as u8;

/// The baseband needs this long to lock after its bandwidth has changed.
const LOCK_US: u64 = 200_000;

const COUNT: usize = 55;

/// HDZero band and channel, and analog channel. They count from 0; -1: none.
const fn at(freq_mhz: u16, hdz_band: i8, hdz_channel: i8, analog_channel: i8) -> scan_freq_entry_t {
    scan_freq_entry_t { freq_mhz, hdz_band, hdz_channel, analog_channel }
}

/// Every frequency once, in ascending order.
///
/// HDZero band 0 is the race band with R1 to R8, E1, F1, F2 and F4, and band 1 the
/// low band. Analog channels are numbered like in `scan_analog_idx_to_mhz`. F8
/// and R7 are the same frequency; it is called R7, as in HDZero.
///
/// The rows of the analog L band have labels that are wrong; the frequencies in
/// use are those of the HDZero low band. With the right ones, both would share
/// their rows, and that changes what Auto Detect does.
#[no_mangle]
pub static scan_freq_table: [scan_freq_entry_t; COUNT] = [
    at(5333, -1, -1, 40), // L1
    at(5362, 1, 0, -1),   // HDZero L1
    at(5373, -1, -1, 41), // L2
    at(5399, 1, 1, -1),   // HDZero L2
    at(5413, -1, -1, 42), // L3
    at(5436, 1, 2, -1),   // HDZero L3
    at(5453, -1, -1, 43), // L4
    at(5473, 1, 3, -1),   // HDZero L4
    at(5493, -1, -1, 44), // L5
    at(5510, 1, 4, -1),   // HDZero L5
    at(5533, -1, -1, 45), // L6
    at(5547, 1, 5, -1),   // HDZero L6
    at(5573, -1, -1, 46), // L7
    at(5584, 1, 6, -1),   // HDZero L7
    at(5613, -1, -1, 47), // L8
    at(5621, 1, 7, -1),   // HDZero L8
    at(5645, -1, -1, 19), // E4
    at(5658, 0, 0, 32),   // R1
    at(5665, -1, -1, 18), // E3
    at(5685, -1, -1, 17), // E2
    at(5695, 0, 1, 33),   // R2
    at(5705, 0, 8, 16),   // E1
    at(5725, -1, -1, 7),  // A8
    at(5732, 0, 2, 34),   // R3
    at(5733, -1, -1, 8),  // B1
    at(5740, 0, 9, 24),   // F1
    at(5745, -1, -1, 6),  // A7
    at(5752, -1, -1, 9),  // B2
    at(5760, 0, 10, 25),  // F2
    at(5765, -1, -1, 5),  // A6
    at(5769, 0, 3, 35),   // R4
    at(5771, -1, -1, 10), // B3
    at(5780, -1, -1, 26), // F3
    at(5785, -1, -1, 4),  // A5
    at(5790, -1, -1, 11), // B4
    at(5800, 0, 11, 27),  // F4
    at(5805, -1, -1, 3),  // A4
    at(5806, 0, 4, 36),   // R5
    at(5809, -1, -1, 12), // B5
    at(5820, -1, -1, 28), // F5
    at(5825, -1, -1, 2),  // A3
    at(5828, -1, -1, 13), // B6
    at(5840, -1, -1, 29), // F6
    at(5843, 0, 5, 37),   // R6
    at(5845, -1, -1, 1),  // A2
    at(5847, -1, -1, 14), // B7
    at(5860, -1, -1, 30), // F7
    at(5865, -1, -1, 0),  // A1
    at(5866, -1, -1, 15), // B8
    at(5880, 0, 6, 38),   // R7
    at(5885, -1, -1, 20), // E5
    at(5905, -1, -1, 21), // E6
    at(5917, 0, 7, 39),   // R8
    at(5925, -1, -1, 22), // E7
    at(5945, -1, -1, 23), // E8
];

#[no_mangle]
static scan_freq_table_len: usize = COUNT;

/// The frequencies of the analog channels, in the order that the radio counts
/// them too.
#[no_mangle]
pub static scan_analog_idx_to_mhz: [u16; ffi::ANALOG_CHANNEL_NUM as usize] = [
    5865, 5845, 5825, 5805, 5785, 5765, 5745, 5725, // A
    5733, 5752, 5771, 5790, 5809, 5828, 5847, 5866, // B
    5705, 5685, 5665, 5645, 5885, 5905, 5925, 5945, // E
    5740, 5760, 5780, 5800, 5820, 5840, 5860, 5880, // F
    5658, 5695, 5732, 5769, 5806, 5843, 5880, 5917, // R
    5362, 5399, 5436, 5473, 5510, 5547, 5584, 5621, // L
];

impl scan_freq_entry_t {
    /// Band and channel of HDZero.
    pub fn hdzero(&self) -> Option<(u8, u8)> {
        self.hdz_band.try_into().ok().zip(self.hdz_channel.try_into().ok())
    }

    pub fn analog(&self) -> Option<u8> {
        self.analog_channel.try_into().ok()
    }
}

pub fn at_frequency(mhz: u16) -> Option<&'static scan_freq_entry_t> {
    scan_freq_table.iter().find(|entry| entry.freq_mhz == mhz)
}

pub fn with_hdzero(band: i8, channel: i8) -> Option<&'static scan_freq_entry_t> {
    scan_freq_table.iter().find(|entry| entry.hdz_band == band && entry.hdz_channel == channel)
}

pub fn with_analog(channel: i8) -> Option<&'static scan_freq_entry_t> {
    scan_freq_table.iter().find(|entry| entry.analog_channel == channel)
}

#[no_mangle]
extern "C" fn scan_freq_table_find_by_mhz(mhz: u16) -> c_int {
    scan_freq_table.iter().position(|entry| entry.freq_mhz == mhz).map_or(-1, |row| row as c_int)
}

/// The channels as the dial steps through them: bands A, B, E, F, R and L. The L
/// band is the one of HDZero.
#[no_mangle]
extern "C" fn scan_band_order_entry(index: c_int) -> *const scan_freq_entry_t {
    let entry = match index {
        0..40 => at_frequency(scan_analog_idx_to_mhz[index as usize]),
        40..48 => with_hdzero(1, index as i8 - 40),
        _ => None,
    };
    entry.map_or(std::ptr::null(), std::ptr::from_ref)
}

/// Whether both kinds have a channel at this frequency.
#[no_mangle]
extern "C" fn scan_hdz_is_dual(band: i8, channel: i8) -> bool {
    with_hdzero(band, channel).is_some_and(|entry| entry.analog().is_some())
}

#[no_mangle]
extern "C" fn scan_analog_is_dual(channel: i8) -> bool {
    with_analog(channel).is_some_and(|entry| entry.hdzero().is_some())
}

/// What `out` points to, unless it is NULL.
///
/// # Safety
/// It must be NULL or valid.
unsafe fn put<T>(out: *mut T, value: T) {
    if !out.is_null() {
        // SAFETY: promised by the caller.
        unsafe { out.write(value) };
    }
}

fn has_hdzero_signal() -> bool {
    // SAFETY: plain numbers.
    unsafe { rx_status[0].rx_valid | rx_status[1].rx_valid != 0 }
}

fn open(bandwidth: u8) {
    // SAFETY: any number is fine.
    unsafe { ffi::HDZero_open(bandwidth.into()) };
}

/// Tunes, and asks the receivers to tell when they have a picture.
fn tune(band: u8, channel: u8) {
    // SAFETY: the channel is from the table or the settings.
    unsafe {
        ffi::DM6302_SetChannel(band, channel);
        ffi::DM5680_clear_vldflg();
        ffi::DM5680_req_vldflg();
    }
}

/// Whether there is a signal, and how much gain it needed.
fn probe_hdzero((band, channel): (u8, u8)) -> (bool, u8) {
    idle::probed();
    let mut gains = [0; 4];
    // SAFETY: the buffer has the four bytes that are expected.
    unsafe {
        ffi::DM6302_SetChannel(band, channel);
        sleep_us(100_000);
        ffi::DM5680_clear_vldflg();
        ffi::DM5680_req_vldflg();
        ffi::DM6302_get_gain(gains.as_mut_ptr());
    }
    let gain = gains.into_iter().max().unwrap_or(0);
    let valid = has_hdzero_signal();
    info!("HDZero band {band} channel {channel}: {valid}, gain {gain}");
    (valid, gain)
}

/// Opens a bandwidth, waits, and looks for a signal.
fn probe_at(bandwidth: u8, channel: (u8, u8)) -> (bool, u8) {
    open(bandwidth);
    sleep_us(LOCK_US);
    probe_hdzero(channel)
}

fn is_both() -> bool {
    // SAFETY: a plain number.
    unsafe { g_setting.source.hdzero_bw == ffi::SETTING_SOURCES_HDZERO_BW_BOTH }
}

fn other(bandwidth: u8) -> u8 {
    if bandwidth == WIDE {
        NARROW
    } else {
        WIDE
    }
}

fn open_bandwidth() -> u8 {
    // SAFETY: a plain number.
    unsafe { g_hw_stat.hdz_bw as u8 }
}

fn bandwidths() -> &'static [u8] {
    // SAFETY: a plain number.
    match unsafe { g_setting.source.hdzero_bw } as u8 {
        _ if is_both() => &[WIDE, NARROW],
        WIDE => &[WIDE],
        _ => &[NARROW],
    }
}

/// Tries the bandwidths of the settings. The strongest signal and its bandwidth,
/// if there is one.
fn sweep(channel: (u8, u8)) -> Option<(u8, u8)> {
    let mut best: Option<(u8, u8)> = None;
    for &bandwidth in bandwidths() {
        let (valid, gain) = probe_at(bandwidth, channel);
        if valid && best.is_none_or(|(strongest, _)| gain > strongest) {
            best = Some((gain, bandwidth));
        }
    }
    best
}

#[no_mangle]
unsafe extern "C" fn scan_probe_hdzero(band: u8, channel: u8, gain: *mut u8, valid: *mut bool) -> bool {
    let (is_valid, strength) = probe_hdzero((band, channel));
    // SAFETY: promised by the caller.
    unsafe {
        put(gain, strength);
        put(valid, is_valid);
    }
    is_valid
}

/// Writes the bandwidths to try, one or two, and returns how many.
#[no_mangle]
unsafe extern "C" fn scan_hdz_bw_list(out: *mut u8) -> c_int {
    let list = bandwidths();
    // SAFETY: the caller has room for two.
    unsafe { out.copy_from_nonoverlapping(list.as_ptr(), list.len()) };
    list.len() as c_int
}

/// The bandwidth of the strongest signal, or the first one tried.
#[no_mangle]
unsafe extern "C" fn scan_probe_hdzero_sweep(band: u8, channel: u8, gain: *mut u8, bandwidth: *mut u8) -> bool {
    let first = bandwidths()[0];
    let best = sweep((band, channel));
    let (strongest, locked) = best.unwrap_or((0, first));
    // SAFETY: promised by the caller.
    unsafe {
        put(gain, strongest);
        put(bandwidth, locked);
    }
    best.is_some()
}

/// The analog receiver, and changing between the two kinds.
#[cfg(not(feature = "goggle"))]
mod idle {
    use super::*;
    use crate::ffi::scan_result_t;
    use crate::log::warning;
    use crate::settings::save;
    use crate::util::time_s;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
    use std::sync::Mutex;

    /// When someone last looked for a signal, in seconds.
    static PROBED: Mutex<Option<u32>> = Mutex::new(None);
    /// The analog receiver was switched off, and has to start before it is tuned.
    static ANALOG_OFF: AtomicBool = AtomicBool::new(false);

    pub fn probed() {
        *PROBED.lock().unwrap() = Some(time_s());
    }

    #[no_mangle]
    extern "C" fn scan_core_notify_analog_powered_on() {
        ANALOG_OFF.store(false, Relaxed);
        probed();
    }

    #[no_mangle]
    extern "C" fn scan_core_notify_analog_powered_off() {
        ANALOG_OFF.store(true, Relaxed);
    }

    /// The lowest and highest reading of the analog receiver. None if they were
    /// not measured.
    fn calibration() -> Option<(u32, u32)> {
        // SAFETY: plain numbers.
        let (low, high) = unsafe { (g_setting.analog_rssi.calib_min, g_setting.analog_rssi.calib_max) };
        (low < high).then_some((low.into(), high.into()))
    }

    /// Above this there is a signal: a tenth of the range.
    fn threshold_mv() -> u32 {
        static WARNED: AtomicBool = AtomicBool::new(false);
        const FALLBACK_MV: u32 = 1500;
        match calibration() {
            Some((low, high)) => low + (high - low) / 10,
            None => {
                if !WARNED.swap(true, Relaxed) {
                    warning!("analog signal strength is not calibrated, using {FALLBACK_MV} mV");
                }
                FALLBACK_MV
            }
        }
    }

    fn analog_power(on: bool) {
        // SAFETY: the driver always has this function.
        unsafe { ffi::rtc6715.init.map(|init| init(on, false)) };
    }

    /// Whether there is a signal, and its strength.
    fn probe_analog(channel: u8) -> (bool, u16) {
        probed();
        if ANALOG_OFF.load(Relaxed) {
            analog_power(true);
            ANALOG_OFF.store(false, Relaxed);
        }
        // SAFETY: the driver always has this function.
        let mv = unsafe {
            ffi::rtc6715.set_ch.map(|tune| tune(channel.into()));
            sleep_us(50_000);
            ffi::rtc6715_get_rssi().max(0) as u16
        };
        let threshold = threshold_mv();
        let valid = u32::from(mv) > threshold;
        info!("analog channel {channel}: {valid}, {mv} mV of {threshold}");
        (valid, mv)
    }

    #[no_mangle]
    unsafe extern "C" fn scan_probe_analog(channel: u8, mv: *mut u16, valid: *mut bool) -> bool {
        let (is_valid, strength) = probe_analog(channel);
        // SAFETY: promised by the caller.
        unsafe {
            put(mv, strength);
            put(valid, is_valid);
        }
        is_valid
    }

    /// HDZero wins, as its transmitter also looks like an analog signal.
    fn result(hdzero: Option<(u8, u8)>, (is_analog, analog_mv): (bool, u16)) -> scan_result_t {
        let nothing = scan_result_t { protocol: ffi::PROTOCOL_NONE, strength: 0, hdz_gain: 0, analog_mv: 0, hdz_bw: 0 };
        match hdzero {
            Some((hdz_gain, hdz_bw)) => {
                // The gain goes up to 60.
                let strength = (u32::from(hdz_gain) * 100 / 60).min(100) as u8;
                scan_result_t { protocol: ffi::PROTOCOL_HDZ, strength, hdz_gain, hdz_bw, ..nothing }
            }
            None if is_analog => {
                let strength = calibration().map_or(0, |(low, high)| {
                    let mv = u32::from(analog_mv).clamp(low, high);
                    ((mv - low) * 100 / (high - low)) as u8
                });
                scan_result_t { protocol: ffi::PROTOCOL_ANALOG, strength, analog_mv, ..nothing }
            }
            None => nothing,
        }
    }

    /// Looks for both kinds at the bandwidth that is open. If only analog seems to
    /// be there, also at the other one: it may be HDZero.
    #[no_mangle]
    unsafe extern "C" fn scan_probe_both(entry: *const scan_freq_entry_t) -> scan_result_t {
        probed();
        // SAFETY: the caller passes a row of the table.
        let entry = unsafe { &*entry };
        let analog = entry.analog().map_or((false, 0), probe_analog);
        let hdzero = entry.hdzero().and_then(|channel| {
            let (valid, gain) = probe_hdzero(channel);
            if valid {
                return Some((gain, open_bandwidth()));
            }
            if !analog.0 || !is_both() {
                return None;
            }
            let bandwidth = other(open_bandwidth());
            let (valid, gain) = probe_at(bandwidth, channel);
            valid.then(|| {
                g_hdz_detected_bw.set(bandwidth);
                (gain, bandwidth)
            })
        });
        result(hdzero, analog)
    }

    fn sweep_both(entry: &scan_freq_entry_t) -> scan_result_t {
        probed();
        let analog = entry.analog().map_or((false, 0), probe_analog);
        result(entry.hdzero().and_then(sweep), analog)
    }

    /// Looks for both kinds, with all bandwidths of the settings.
    #[no_mangle]
    unsafe extern "C" fn scan_probe_both_sweep(entry: *const scan_freq_entry_t, bandwidth: *mut u8) -> scan_result_t {
        // SAFETY: the caller passes a row of the table.
        let entry = unsafe { &*entry };
        let result = sweep_both(entry);
        let tried = match result.protocol {
            ffi::PROTOCOL_HDZ => result.hdz_bw,
            _ if entry.hdzero().is_some() => bandwidths()[0],
            _ => WIDE,
        };
        // SAFETY: promised by the caller.
        unsafe { put(bandwidth, tried) };
        result
    }

    /// The channel in use.
    fn current() -> Option<&'static scan_freq_entry_t> {
        // SAFETY: plain numbers. The channels count from 1.
        unsafe {
            match g_source_info.source {
                ffi::SOURCE_HDZERO => {
                    with_hdzero(g_setting.source.hdzero_band as i8, (g_setting.scan.channel - 1 & 0x7f) as i8)
                }
                ffi::SOURCE_AV_MODULE => with_analog((g_setting.source.analog_channel.wrapping_sub(1) & 0x7f) as i8),
                _ => None,
            }
        }
    }

    /// The recorder must not run while the source changes. Without a function to
    /// call later this only asks; the next try is in two seconds.
    fn is_recorder_busy() -> bool {
        // SAFETY: no function is fine.
        unsafe { ffi::dvr_defer_transition(None, 0) }
    }

    /// Call it with the mutex of LVGL held.
    fn show(source: ffi::source_t) {
        // SAFETY: the mutex is held.
        unsafe {
            ffi::app_state_push(ffi::APP_STATE_VIDEO);
            g_source_info.source = source;
            ffi::dvr_select_audio_source(g_setting.record.audio_source as u8);
            ffi::dvr_enable_line_out(true);
        }
    }

    /// Changes to analog if there is a signal at the same frequency.
    fn try_analog(entry: &scan_freq_entry_t) {
        let Some(channel) = entry.analog() else { return };
        if !probe_analog(channel).0 {
            return;
        }
        // It may be HDZero with the other bandwidth.
        if let (true, Some(hdzero)) = (is_both(), entry.hdzero()) {
            let _lock = Lock::new();
            // SAFETY: the mutex is held.
            unsafe { ffi::osd_detecting_show(true) };
            let bandwidth = other(open_bandwidth());
            let (found, _) = probe_at(bandwidth, hdzero);
            if found {
                g_hdz_detected_bw.set(bandwidth);
            }
            // SAFETY: the mutex is held.
            unsafe { ffi::osd_detecting_show(false) };
            if found {
                return;
            }
        }
        info!("no HDZero, but analog on channel {}", channel + 1);
        if is_recorder_busy() {
            return;
        }
        let _lock = Lock::new();
        // SAFETY: plain numbers, and the mutex is held.
        unsafe {
            g_setting.source.analog_channel = channel + 1;
            save(c"source", c"analog_channel", (channel + 1).into());
            ffi::app_switch_to_analog(false);
        }
        show(ffi::SOURCE_AV_MODULE);
    }

    /// Changes to HDZero if there is a signal at the same frequency.
    fn try_hdzero(entry: &scan_freq_entry_t) {
        let Some((band, channel)) = entry.hdzero() else { return };
        let result = sweep_both(entry);
        if result.protocol != ffi::PROTOCOL_HDZ {
            // It is off while analog is in use.
            // SAFETY: any thread may call it.
            unsafe { ffi::HDZero_Close() };
            return;
        }
        info!("no analog, but HDZero in band {band} on channel {}", channel + 1);
        if is_recorder_busy() {
            return;
        }
        let _lock = Lock::new();
        g_hdz_detected_bw.set(result.hdz_bw);
        // SAFETY: plain numbers, and the mutex is held.
        unsafe {
            g_setting.source.hdzero_band = band.into();
            save(c"source", c"hdzero_band", band.into());
            g_setting.scan.channel = c_int::from(channel) + 1;
            save(c"scan", c"channel", c_int::from(channel) + 1);
            ffi::app_switch_to_hdzero(true);
        }
        show(ffi::SOURCE_HDZERO);
    }

    /// Whether the picture that should be there is missing.
    fn is_dark() -> bool {
        // SAFETY: plain numbers.
        unsafe {
            g_setting.source.auto_protocol_detect
                && g_app_state == ffi::APP_STATE_VIDEO
                && match g_source_info.source {
                    ffi::SOURCE_HDZERO => !has_hdzero_signal(),
                    ffi::SOURCE_AV_MODULE => g_source_info.av_bay_status == 0,
                    _ => false,
                }
        }
    }

    /// Called ten times a second. With Auto Detect it switches off a receiver that
    /// nobody uses, and looks for the other kind of signal if there is no picture.
    #[no_mangle]
    extern "C" fn scan_core_idle_tick() {
        const UNUSED_S: u32 = 5;
        /// Three seconds until the first try, and two between them.
        const DARK_TICKS: u32 = 30;
        const RETRY_TICKS: u32 = 20;
        static DARK: AtomicU32 = AtomicU32::new(0);

        // SAFETY: plain numbers.
        let (auto, source) = unsafe { (g_setting.source.auto_protocol_detect, g_source_info.source) };
        if auto {
            let mut probed = PROBED.lock().unwrap();
            if probed.take_if(|at| time_s() - *at >= UNUSED_S).is_some() && source == ffi::SOURCE_HDZERO {
                analog_power(false);
                ANALOG_OFF.store(true, Relaxed);
            }
        }
        if !is_dark() {
            return DARK.store(0, Relaxed);
        }
        if is_dialing() {
            return;
        }
        let dark = DARK.load(Relaxed) + 1;
        if dark < DARK_TICKS + RETRY_TICKS - 1 {
            return DARK.store(dark, Relaxed);
        }
        DARK.store(DARK_TICKS - 1, Relaxed);
        match current() {
            Some(entry) if source == ffi::SOURCE_HDZERO => try_analog(entry),
            Some(entry) => try_hdzero(entry),
            None => {}
        }
    }
}

#[cfg(feature = "goggle")]
mod idle {
    pub fn probed() {}
}

/// The pilot is choosing a channel. Leave the receivers alone.
fn is_dialing() -> bool {
    // SAFETY: a plain number.
    unsafe { ffi::channel_osd_mode & 0x80 != 0 }
}

/// Called ten times a second. If HDZero loses its picture, it tries the other
/// bandwidth, and goes back to the last good one if nothing is there: that is
/// where the signal most likely returns.
///
/// With a fixed bandwidth there is only something to do in Auto Detect: looking
/// for analog signals can leave the baseband in a state that only a reset ends.
#[no_mangle]
extern "C" fn scan_core_hdz_bw_tick() {
    /// 1.5 seconds until the first try, and 4 between them. The screen flashes at
    /// each.
    const DARK_TICKS: i32 = 15;
    const RETRY_TICKS: i32 = 40;
    static DARK: Shared<i32> = Shared::new(0);

    let is_watching = || {
        // SAFETY: plain numbers.
        unsafe {
            let auto = cfg!(not(feature = "goggle")) && g_setting.source.auto_protocol_detect;
            g_app_state == ffi::APP_STATE_VIDEO && g_source_info.source == ffi::SOURCE_HDZERO && (auto || is_both())
        }
    };
    if !is_watching() {
        return DARK.set(0);
    }
    if has_hdzero_signal() {
        g_hdz_detected_bw.set(open_bandwidth());
        return DARK.set(0);
    }
    if is_dialing() {
        return;
    }
    DARK.update(|ticks| *ticks += 1);
    if DARK.get() < DARK_TICKS {
        return;
    }
    DARK.set(DARK_TICKS - RETRY_TICKS);

    // The input thread holds this too while it tunes. Two at once can hang the
    // receiver. While we waited, the pilot may have gone elsewhere.
    let _lock = Lock::new();
    if !is_watching() || has_hdzero_signal() {
        return;
    }
    // SAFETY: plain numbers, and the mutex is held.
    unsafe {
        let (band, channel) = (g_setting.source.hdzero_band as u8, (g_setting.scan.channel - 1 & 0x7f) as u8);
        ffi::osd_detecting_show(true);
        if is_both() {
            let home = g_hdz_detected_bw.get();
            let (found, _) = probe_at(other(home), (band, channel));
            if found {
                g_hdz_detected_bw.set(other(home));
            } else {
                open(home);
                tune(band, channel);
            }
            info!("HDZero lost, bandwidth {}: {found}", other(home));
        } else {
            // It would do nothing if that bandwidth were still open.
            ffi::HDZero_Close();
            open(g_setting.source.hdzero_bw as u8);
            tune(band, channel);
            info!("HDZero lost, receivers reset");
        }
        ffi::osd_detecting_show(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_useful() {
        assert!(scan_freq_table.is_sorted_by(|a, b| a.freq_mhz < b.freq_mhz));
        assert!(scan_freq_table.iter().all(|entry| entry.hdzero().is_some() || entry.analog().is_some()));
    }
}
