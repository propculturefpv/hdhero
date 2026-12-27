//! Talks with the ExpressLRS backpack, over MSP version 2. The radio can change
//! the channel, record, and draw on the screen. The other way go channels for the
//! video transmitter and where the head points.

use std::collections::VecDeque;
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::driver::beep::beep_dur;
use crate::driver::{esp32, rtc, uart};
use crate::ffi::{self, g_app_state, g_setting, g_source_info, mspAwaitResposne_e, mspPacketType_e};
use crate::head_tracker::ht_set_center_position;
use crate::log::{error, info};
use crate::osd_packets::{Cells, NO_CELLS};
use crate::settings::save;
use crate::shared::Shared;
use crate::util::time_s;

const CAPACITY: usize = ffi::MSP_PORT_INBUF_SIZE as usize;
const COMMAND: u8 = ffi::MSP_PACKET_COMMAND as u8;
const RESPONSE: u8 = ffi::MSP_PACKET_RESPONSE as u8;

/// The port, while the backpack has power.
static PORT: AtomicI32 = AtomicI32::new(-1);
static PARSER: Mutex<Parser> = Mutex::new(Parser::new());
static ANSWERS: Mutex<Answers> = Mutex::new(Answers { waiting: VecDeque::new(), cancelled: false });
static ANSWERED: Condvar = Condvar::new();
static HEAD_TRACKING: AtomicBool = AtomicBool::new(false);
/// What the recorder should do later, and when.
static TIMER: Mutex<Option<(ffi::osd_dvr_cmd_t, u32)>> = Mutex::new(None);

/// What the radio drew, and what it is still drawing.
#[no_mangle]
static elrs_osd: Shared<Cells> = Shared::new(NO_CELLS);
static DRAWING: Mutex<Cells> = Mutex::new(NO_CELLS);

/// Until then a page of the menu talks with the backpack, and nobody else should.
#[no_mangle]
static g_elrs_msp_busy_until: AtomicU32 = AtomicU32::new(0);

struct Answers {
    waiting: VecDeque<Packet>,
    cancelled: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Packet {
    kind: u8,
    function: u16,
    payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Expected {
    Dollar,
    X,
    Kind,
    Header,
    Payload,
    Crc,
}

struct Parser {
    expected: Expected,
    kind: u8,
    /// Flags, function and size: 1, 2 and 2 bytes.
    header: [u8; 5],
    filled: usize,
    payload: Vec<u8>,
    crc: u8,
}

fn crc8(crc: u8, byte: u8) -> u8 {
    (0..8).fold(crc ^ byte, |crc, _| if crc & 0x80 != 0 { crc << 1 ^ 0xd5 } else { crc << 1 })
}

impl Parser {
    const fn new() -> Self {
        Self { expected: Expected::Dollar, kind: 0, header: [0; 5], filled: 0, payload: Vec::new(), crc: 0 }
    }

    fn size(&self) -> usize {
        u16::from_le_bytes([self.header[3], self.header[4]]).into()
    }

    /// Whether the byte belongs to a packet, and the packet if it was the last one.
    fn add(&mut self, byte: u8) -> (bool, Option<Packet>) {
        let mut packet = None;
        let last = self.expected;
        self.expected = match last {
            Expected::Dollar if byte == b'$' => Expected::X,
            Expected::X if byte == b'X' => Expected::Kind,
            Expected::Kind if byte == COMMAND || byte == RESPONSE => {
                (self.kind, self.filled, self.crc) = (byte, 0, 0);
                self.payload.clear();
                Expected::Header
            }
            Expected::Header => {
                self.crc = crc8(self.crc, byte);
                self.header[self.filled] = byte;
                self.filled += 1;
                match self.size() {
                    _ if self.filled < self.header.len() => Expected::Header,
                    0 => Expected::Crc,
                    1..=CAPACITY => Expected::Payload,
                    size => {
                        error!("MSP packet too large: {size}");
                        Expected::Dollar
                    }
                }
            }
            Expected::Payload => {
                self.crc = crc8(self.crc, byte);
                self.payload.push(byte);
                if self.payload.len() < self.size() {
                    Expected::Payload
                } else {
                    Expected::Crc
                }
            }
            Expected::Crc => {
                if byte == self.crc {
                    let function = u16::from_le_bytes([self.header[1], self.header[2]]);
                    packet = Some(Packet { kind: self.kind, function, payload: std::mem::take(&mut self.payload) });
                } else {
                    error!("MSP checksum {byte}, expected {}", self.crc);
                }
                Expected::Dollar
            }
            _ => Expected::Dollar,
        };
        (last == Expected::Crc || self.expected != Expected::Dollar, packet)
    }
}

#[no_mangle]
extern "C" fn elrs_init() {}

#[no_mangle]
extern "C" fn esp32_handler_set_uart(fd: u32) {
    PORT.store(fd as i32, Relaxed);
}

/// False if the byte does not belong to a packet.
#[no_mangle]
extern "C" fn esp32_handler_process_byte(byte: u8) -> bool {
    let (used, packet) = PARSER.lock().unwrap().add(byte);
    match packet {
        Some(packet) if packet.kind == COMMAND => execute(packet.function, &packet.payload),
        Some(packet) => {
            ANSWERS.lock().unwrap().waiting.push_back(packet);
            ANSWERED.notify_all();
        }
        None => {}
    }
    used
}

/// Called about ten times a second while nothing arrives.
#[no_mangle]
extern "C" fn esp32_handler_timeout() {
    let due = TIMER.lock().unwrap().take_if(|(_, at)| *at <= time_s());
    if let Some((command, _)) = due {
        // SAFETY: any thread may call it.
        unsafe { ffi::dvr_cmd(command) };
    }
}

/// The radio numbers all channels like this: A, B, E, F, R and L, with 8 each.
const FREQUENCIES: [u16; ffi::ANALOG_CHANNEL_NUM as usize] = [
    5865, 5845, 5825, 5805, 5785, 5765, 5745, 5725, // A
    5733, 5752, 5771, 5790, 5809, 5828, 5847, 5866, // B
    5705, 5685, 5665, 5645, 5885, 5905, 5925, 5945, // E
    5740, 5760, 5780, 5800, 5820, 5840, 5860, 5880, // F
    5658, 5695, 5732, 5769, 5806, 5843, 5880, 5917, // R
    5362, 5399, 5436, 5473, 5510, 5547, 5584, 5621, // L
];

/// R1 to R8, E1, F1, F2 and F4: the channels of the race band of HDZero.
const RACE_BAND: [u8; 12] = [32, 33, 34, 35, 36, 37, 38, 39, 16, 24, 25, 27];
const LOW_BAND: [u8; 8] = [40, 41, 42, 43, 44, 45, 46, 47];

/// The number of an HDZero channel, which counts from 1.
fn number_of(low_band: bool, channel: i32) -> Option<u8> {
    let band: &[u8] = if low_band { &LOW_BAND } else { &RACE_BAND };
    usize::try_from(channel).ok()?.checked_sub(1).and_then(|i| band.get(i)).copied()
}

/// The number of the channel that the goggles are on. None if the source has none.
fn current_number() -> Option<u8> {
    // SAFETY: plain numbers.
    unsafe {
        match g_source_info.source {
            // The upper bit is set while the pilot is still choosing one.
            ffi::SOURCE_HDZERO => number_of(is_low_band(), g_setting.scan.channel & 0x7f),
            ffi::SOURCE_AV_MODULE => g_setting.source.analog_channel.checked_sub(1),
            _ => None,
        }
    }
}

fn is_low_band() -> bool {
    // SAFETY: a plain number.
    unsafe { g_setting.source.hdzero_band != ffi::SETTING_SOURCES_HDZERO_BAND_RACEBAND }
}

/// The expansion module has controls of its own. The goggles cannot tune it, and
/// what they have stored says nothing about it. "Dual" always uses the receiver
/// that is built in.
fn is_module_in_use() -> bool {
    // SAFETY: plain numbers.
    unsafe {
        cfg!(feature = "goggle2")
            && g_setting.source.analog_module == ffi::SETTING_SOURCES_ANALOG_MODULE_EXTERNAL
            && !g_setting.source.auto_protocol_detect
    }
}

struct Lvgl;

impl Lvgl {
    /// None if the backpack is being switched off. The main thread then waits for
    /// this one, and it holds the mutex.
    fn lock() -> Option<Self> {
        while !esp32::is_stopping() {
            // SAFETY: plain numbers, and the mutex lives as long as the app.
            let result = unsafe {
                let mut until = std::mem::zeroed();
                libc::clock_gettime(libc::CLOCK_REALTIME, &mut until);
                until.tv_nsec += 100_000_000;
                if until.tv_nsec >= 1_000_000_000 {
                    until.tv_nsec -= 1_000_000_000;
                    until.tv_sec += 1;
                }
                libc::pthread_mutex_timedlock(&raw mut ffi::lvgl_mutex, &until)
            };
            if result == 0 {
                return Some(Self);
            }
        }
        None
    }
}

impl Drop for Lvgl {
    fn drop(&mut self) {
        // SAFETY: this thread has locked it.
        unsafe { libc::pthread_mutex_unlock(&raw mut ffi::lvgl_mutex) };
    }
}

/// Whether to wait with a change until the recorder has stopped. It then calls the
/// function, with the mutex of LVGL held.
fn wait_for_recorder(go_on: unsafe extern "C" fn(usize), argument: usize) -> bool {
    // SAFETY: the functions below fit.
    unsafe { ffi::dvr_defer_transition(Some(go_on), argument) }
}

fn show_video(source: ffi::source_t) {
    // SAFETY: the mutex of LVGL is held.
    unsafe {
        ffi::app_state_push(ffi::APP_STATE_VIDEO);
        g_source_info.source = source;
        ffi::dvr_select_audio_source(g_setting.record.audio_source as u8);
        ffi::dvr_enable_line_out(true);
    }
}

/// Band in the upper byte, and the channel, which counts from 1. Call it with the
/// mutex of LVGL held.
unsafe extern "C" fn change_hdzero(band_and_channel: usize) {
    let (band, channel) = ((band_and_channel >> 8) as u32, (band_and_channel & 0xff) as i32);
    // SAFETY: plain numbers, and the mutex is held.
    unsafe {
        let is_on = g_setting.source.hdzero_band == band
            && g_setting.scan.channel & 0x7f == channel
            && g_source_info.source == ffi::SOURCE_HDZERO
            && g_app_state == ffi::APP_STATE_VIDEO;
        if is_on || wait_for_recorder(change_hdzero, band_and_channel) {
            return;
        }
        g_setting.source.hdzero_band = band;
        save(c"source", c"hdzero_band", band as i32);
        g_setting.scan.channel = channel;
        save(c"scan", c"channel", channel);
        beep_dur(ffi::BEEP_SHORT as c_int);
        ffi::app_switch_to_hdzero(true);
    }
    show_video(ffi::SOURCE_HDZERO);
}

/// The channel counts from 1. Call it with the mutex of LVGL held.
unsafe extern "C" fn change_analog(channel: usize) {
    if is_module_in_use() {
        info!("the expansion module has its own channel, not {channel}");
        return;
    }
    // SAFETY: plain numbers, and the mutex is held.
    unsafe {
        let is_on = usize::from(g_setting.source.analog_channel) == channel && g_app_state == ffi::APP_STATE_VIDEO;
        if is_on || wait_for_recorder(change_analog, channel) {
            return;
        }
        g_setting.source.analog_channel = channel as u8;
        save(c"source", c"analog_channel", channel as i32);
        beep_dur(ffi::BEEP_SHORT as c_int);
        ffi::app_switch_to_analog(false);
    }
    show_video(ffi::SOURCE_AV_MODULE);
}

/// The HDZero and analog channels at a frequency.
fn channels_at(mhz: u16) -> Option<ffi::scan_freq_entry_t> {
    // SAFETY: the table is constant, and the index is one of its own.
    unsafe {
        let row = usize::try_from(ffi::scan_freq_table_find_by_mhz(mhz)).ok()?;
        Some(*(&raw const ffi::scan_freq_table).cast::<ffi::scan_freq_entry_t>().add(row))
    }
}

fn analog_channel(entry: &ffi::scan_freq_entry_t) -> Option<usize> {
    entry.analog_channel.try_into().ok()
}

/// `number` is the analog channel to use if analog is the only source.
fn change_channel(entry: Option<ffi::scan_freq_entry_t>, number: Option<usize>) {
    let hdzero = entry.filter(|entry| entry.hdz_band >= 0 && entry.hdz_channel >= 0);
    let analog = entry.as_ref().and_then(analog_channel);
    // SAFETY: plain numbers.
    let (source, is_dual) = unsafe { (g_source_info.source, g_setting.source.auto_protocol_detect) };
    let has_analog = cfg!(not(feature = "goggle"));

    let Some(_mutex) = Lvgl::lock() else { return };
    // SAFETY: the mutex is held.
    unsafe {
        match (hdzero, analog, number) {
            (Some(entry), ..) if is_dual || source == ffi::SOURCE_HDZERO => {
                change_hdzero((entry.hdz_band as usize) << 8 | (entry.hdz_channel as usize + 1));
            }
            (_, Some(channel), _) if is_dual && has_analog => change_analog(channel + 1),
            (.., Some(channel)) if source == ffi::SOURCE_AV_MODULE && has_analog => change_analog(channel + 1),
            _ => error!("the radio asks for a channel that this source does not have"),
        }
    }
}

fn change_frequency(mhz: u16) {
    let entry = channels_at(mhz);
    let analog = entry.as_ref().and_then(analog_channel);
    change_channel(entry, analog.or_else(|| FREQUENCIES.iter().position(|&frequency| frequency == mhz)));
}

/// A race timer may start and stop recordings, now or in some seconds.
fn record(start: bool, delay: u32) {
    let command = if start { ffi::DVR_START } else { ffi::DVR_STOP };
    let mut timer = TIMER.lock().unwrap();
    if delay == 0 {
        *timer = None;
        drop(timer);
        // SAFETY: any thread may call it.
        unsafe { ffi::dvr_cmd(command) };
        return;
    }
    // SAFETY: both are atomic in C.
    let is_on = unsafe { ffi::dvr_is_recording || ffi::record_pending };
    // Do not stop a recording later that has not even begun now.
    *timer = (start || is_on).then(|| (command, time_s() + delay));
}

fn answer(function: u32, payload: &[u8]) {
    send(function as u16, RESPONSE, payload);
}

fn execute(function: u16, payload: &[u8]) {
    let byte = |i: usize| payload.get(i).copied().unwrap_or(0);
    let word = |i: usize| u16::from_le_bytes([byte(i), byte(i + 1)]);
    match function.into() {
        ffi::MSP_GET_BAND_CHAN => answer(ffi::MSP_GET_BAND_CHAN, &[current_number().unwrap_or(0)]),
        ffi::MSP_SET_BAND_CHAN if !payload.is_empty() => {
            let number = usize::from(byte(0));
            match FREQUENCIES.get(number) {
                Some(&mhz) => change_channel(channels_at(mhz), Some(number)),
                None => error!("there is no channel {number}"),
            }
        }
        ffi::MSP_GET_FREQ => {
            let mhz = current_number().and_then(|number| FREQUENCIES.get(usize::from(number)).copied());
            answer(ffi::MSP_GET_FREQ, &mhz.unwrap_or(0).to_le_bytes());
        }
        ffi::MSP_SET_FREQ => change_frequency(word(0)),
        ffi::MSP_GET_REC_STATE => {
            // SAFETY: atomic in C.
            answer(ffi::MSP_GET_REC_STATE, &[unsafe { ffi::dvr_is_recording }.into()]);
        }
        ffi::MSP_SET_REC_STATE => {
            // SAFETY: plain numbers.
            let is_video = unsafe {
                g_setting.ht.alarm_on_arm = byte(0) != 0;
                g_app_state == ffi::APP_STATE_VIDEO
            };
            if is_video {
                record(byte(0) != 0, word(1).into());
            }
        }
        ffi::MSP_GET_RSSI => {
            // SAFETY: plain numbers.
            let [left, right] = unsafe { ffi::rx_status }.map(|receiver| receiver.rx_rssi);
            // It has always been sent as the version.
            answer(ffi::MSP_GET_VERSION, &[4, left[0], left[1], right[0], right[1]]);
        }
        ffi::MSP_GET_BAT_VOLTS => {
            // SAFETY: a plain number.
            answer(ffi::MSP_GET_BAT_VOLTS, &(unsafe { ffi::g_battery.voltage } as u16).to_le_bytes());
        }
        ffi::MSP_GET_VERSION => {
            let mut version = ffi::sys_version_t::default();
            // SAFETY: the pointer is valid.
            if unsafe { ffi::generate_current_version(&mut version) } == 0 {
                answer(ffi::MSP_GET_VERSION, &[3, version.app_major, version.app_minor, version.app_patch]);
            } else {
                send(ffi::MSP_GET_VERSION as u16, ffi::MSP_PACKET_UNKNOWN as u8, &[]);
            }
        }
        ffi::MSP_SET_BUZZER => beep_dur(word(0).into()),
        ffi::MSP_SET_OSD_ELEM => {
            let mut drawing = DRAWING.lock().unwrap();
            if draw(&mut drawing, payload) {
                elrs_osd.set(*drawing);
                // SAFETY: any thread may call it.
                unsafe { ffi::osd_signal_update() };
            }
        }
        ffi::MSP_SET_HT_ENABLE if !payload.is_empty() => {
            HEAD_TRACKING.store(byte(0) != 0, Relaxed);
            if byte(0) != 0 {
                ht_set_center_position();
            }
        }
        ffi::MSP_SET_RTC if payload.len() >= 6 => {
            let [year, month, day, hour, min, sec] = std::array::from_fn(|i| i32::from(payload[i]));
            rtc::set(&ffi::rtc_date { year: year + 1900, month: month + 1, day, hour, min, sec });
        }
        // SAFETY: the pointer and the length belong together.
        ffi::MSP_SET_DVR_NAME => unsafe { ffi::dvr_set_race_label(payload.as_ptr(), payload.len() as u16) },
        _ => {}
    }
}

/// Whether the drawing is done.
fn draw(cells: &mut Cells, payload: &[u8]) -> bool {
    match payload {
        // Release the screen.
        [1, ..] => {
            *cells = NO_CELLS;
            true
        }
        [2, ..] => {
            *cells = NO_CELLS;
            false
        }
        // The attribute selects one of two font pages.
        &[3, row, column, attribute, ref text @ ..] => {
            let row = cells.get_mut(usize::from(row)).and_then(|row| row.get_mut(usize::from(column)..));
            for (cell, &character) in row.unwrap_or_default().iter_mut().zip(text) {
                *cell = u16::from(character) | u16::from(attribute & 1) << 8;
            }
            false
        }
        [4, ..] => true,
        _ => false,
    }
}

#[no_mangle]
extern "C" fn elrs_clear_osd() {
    *DRAWING.lock().unwrap() = NO_CELLS;
}

fn answers() -> MutexGuard<'static, Answers> {
    ANSWERS.lock().unwrap()
}

/// Answers to earlier questions are forgotten.
fn send(function: u16, kind: u8, payload: &[u8]) {
    let [function_low, function_high] = function.to_le_bytes();
    let [size_low, size_high] = (payload.len() as u16).to_le_bytes();
    let mut packet = vec![b'$', b'X', kind, 0, function_low, function_high, size_low, size_high];
    packet.extend_from_slice(payload);
    packet.push(packet[3..].iter().fold(0, |crc, &byte| crc8(crc, byte)));
    answers().waiting.clear();
    uart::write(PORT.load(Relaxed), &packet);
}

/// # Safety
/// `payload` must point to `size` bytes, or `size` must be 0.
#[no_mangle]
unsafe extern "C" fn msp_send_packet(function: u16, kind: mspPacketType_e, size: u16, payload: *mut u8) {
    let payload = match size {
        0 => &[],
        // SAFETY: promised by the caller.
        _ => unsafe { std::slice::from_raw_parts(payload, size.into()) },
    };
    send(function, kind as u8, payload);
}

/// Takes the next answer without waiting. True if it is one to this function.
///
/// # Safety
/// `payload` must have room for `*size` bytes.
#[no_mangle]
unsafe extern "C" fn msp_read_resposne(function: u16, size: *mut u16, payload: *mut u8) -> bool {
    let Some(packet) = answers().waiting.pop_front().filter(|packet| packet.function == function) else {
        return false;
    };
    // SAFETY: promised by the caller.
    unsafe {
        let length = packet.payload.len().min((*size).into());
        payload.copy_from_nonoverlapping(packet.payload.as_ptr(), length);
        *size = length as u16;
    }
    true
}

/// Waits for an answer to this function. It must begin with the payload.
///
/// # Safety
/// `payload` must point to `size` bytes.
#[no_mangle]
unsafe extern "C" fn msp_await_resposne(
    function: u16,
    size: u16,
    payload: *mut u8,
    timeout_ms: u32,
) -> mspAwaitResposne_e {
    // SAFETY: promised by the caller.
    let wanted = unsafe { std::slice::from_raw_parts(payload, size.into()) };
    let end = Instant::now() + Duration::from_millis(timeout_ms.into());
    let mut answers = answers();
    answers.cancelled = false;
    loop {
        if answers.cancelled {
            return ffi::AWAIT_CANCELLED;
        }
        match answers.waiting.pop_front() {
            Some(packet) if packet.function != function => {}
            Some(packet) if packet.payload.starts_with(wanted) => return ffi::AWAIT_SUCCESS,
            Some(_) => return ffi::AWAIT_FAILED,
            None => {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return ffi::AWAIT_TIMEDOUT;
                }
                answers = ANSWERED.wait_timeout(answers, left).unwrap().0;
            }
        }
    }
}

#[no_mangle]
extern "C" fn msp_cancel_await() {
    answers().cancelled = true;
    ANSWERED.notify_all();
}

#[no_mangle]
extern "C" fn msp_ht_update(pan: u16, tilt: u16, roll: u16) {
    // SAFETY: a plain number.
    if unsafe { g_setting.elrs.enable } {
        let [[a, b], [c, d], [e, f]] = [pan, tilt, roll].map(u16::to_le_bytes);
        send(ffi::MSP_SET_PTR as u16, COMMAND, &[a, b, c, d, e, f]);
    }
}

#[no_mangle]
extern "C" fn elrs_headtracking_enabled() -> bool {
    HEAD_TRACKING.load(Relaxed)
}

/// Sends the channel of the goggles to the video transmitter. False if that is
/// switched off, or if there is no channel that would be right.
///
/// A wrong one takes the picture away in flight. So with analog video this is the
/// analog channel, and with an expansion module there is none. Other sources have
/// no channel; for them it is the one stored for HDZero.
#[no_mangle]
extern "C" fn msp_channel_update() -> bool {
    // SAFETY: plain numbers.
    let number = unsafe {
        if !g_setting.elrs.enable || !g_setting.elrs.vtx_send_enable {
            return false;
        }
        if g_source_info.source != ffi::SOURCE_AV_MODULE {
            number_of(is_low_band(), g_setting.scan.channel)
        } else if is_module_in_use() {
            None
        } else {
            current_number().filter(|&number| u32::from(number) < ffi::ANALOG_CHANNEL_NUM)
        }
    };
    let Some(number) = number else { return false };
    send(ffi::MSP_SET_BAND_CHAN as u16, COMMAND, &[number]);
    info!("channel {number} sent to the video transmitter");
    true
}

/// `deliberate` if the pilot asked for it, and did not only change the channel.
#[no_mangle]
extern "C" fn vtx_sent_osd_wanted(deliberate: bool) -> bool {
    // SAFETY: a plain number.
    match unsafe { g_setting.elrs.vtx_sent_osd }.into() {
        ffi::SETTING_VTX_SENT_OSD_OFF => false,
        ffi::SETTING_VTX_SENT_OSD_DELIBERATE => deliberate,
        _ => true,
    }
}

#[no_mangle]
extern "C" fn vtx_sent_osd_show(deliberate: bool) {
    if vtx_sent_osd_wanted(deliberate) {
        // SAFETY: plain numbers.
        unsafe {
            let is_subtle = u32::from(g_setting.elrs.vtx_sent_style) == ffi::SETTING_VTX_SENT_STYLE_SUBTLE;
            ffi::channel_osd_sent = if is_subtle { ffi::CHANNEL_SHOWTIME_SUBTLE } else { ffi::CHANNEL_SHOWTIME } as u8;
        }
    }
}

#[no_mangle]
extern "C" fn elrs_send_vtx() {
    if msp_channel_update() {
        vtx_sent_osd_show(true);
    }
}

/// The backpack sometimes hangs after it started together with the goggles. Ask
/// for its version, and switch it off and on if it does not answer for about ten
/// seconds. Only once: after three starts within 30 seconds it goes to a mode in
/// which it waits for a new radio.
unsafe extern "C" fn watch(timer: *mut ffi::lv_timer_t) {
    static UNANSWERED: AtomicU32 = AtomicU32::new(0);
    static DONE: AtomicBool = AtomicBool::new(false);
    const LIMIT: u32 = 5;

    // SAFETY: a plain number, and the timer that LVGL just called.
    unsafe {
        if !g_setting.elrs.enable || DONE.load(Relaxed) {
            ffi::lv_timer_del(timer);
            return;
        }
    }
    if time_s() < g_elrs_msp_busy_until.load(Relaxed) {
        return;
    }
    let version = ffi::MSP_GET_BP_VERSION as u16;
    if answers().waiting.pop_front().is_some_and(|packet| packet.function == version) {
        UNANSWERED.store(0, Relaxed);
        return;
    }
    send(version, COMMAND, &[]);
    if UNANSWERED.fetch_add(1, Relaxed) + 1 >= LIMIT {
        error!("the backpack does not answer, switching it off and on");
        DONE.store(true, Relaxed);
        esp32::disable_esp32();
        esp32::enable_esp32();
    }
}

#[no_mangle]
extern "C" fn elrs_watchdog_start() {
    // SAFETY: the function fits. LVGL calls it from the main thread.
    unsafe { ffi::lv_timer_create(Some(watch), 2000, std::ptr::null_mut()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osd_packets::{COLUMNS, ROWS};

    fn feed(parser: &mut Parser, bytes: &[u8]) -> Option<Packet> {
        bytes.iter().map(|&byte| parser.add(byte).1).last().flatten()
    }

    #[test]
    fn sizes_of_packets() {
        for size in [65u16, 65535] {
            let mut parser = Parser::new();
            let [low, high] = size.to_le_bytes();
            assert_eq!(feed(&mut parser, &[b'$', b'X', b'<', 0, 0, 0, low, high]), None);
            assert_eq!(parser.expected, Expected::Dollar);
        }
        for size in [0, 64] {
            let mut parser = Parser::new();
            feed(&mut parser, &[b'$', b'X', b'<', 0, 0, 0, size, 0]);
            feed(&mut parser, &vec![1; size.into()]);
            assert_eq!(parser.expected, Expected::Crc);
            let crc = parser.crc;
            let packet = Packet { kind: b'<', function: 0, payload: vec![1; size.into()] };
            assert_eq!(parser.add(crc), (true, Some(packet)));
        }
    }

    #[test]
    fn drawing_stays_on_the_screen() {
        let mut cells = NO_CELLS;
        let (row, column) = (ROWS as u8, COLUMNS as u8);
        for payload in
            [&[][..], &[3], &[3; 2], &[3; 3], &[3, row, 0, 0, b'A'], &[3, 0, column, 0, b'A'], &[3, 255, 255, 0, b'A']]
        {
            assert!(!draw(&mut cells, payload));
            assert!(cells == NO_CELLS);
        }
        assert!(!draw(&mut cells, &[3, row - 1, column - 1, 1, b'A', b'B']));
        assert_eq!(cells[ROWS - 1][COLUMNS - 1], u16::from(b'A') + 256);
    }
}
