//! The battery and the transmitters around the emulator, for screenshots and for
//! trying the menu. Without these two variables, all is as before:
//!
//! - `HDZ_BATTERY_MV=7920`
//! - `HDZ_SIGNALS=5658h90,5740a70`: a frequency in MHz, `h` for HDZero or `a` for
//!   analog, and the strength in percent.

use std::sync::atomic::{AtomicU16, AtomicU32, Ordering::Relaxed};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Signal {
    mhz: u16,
    is_hdzero: bool,
    percent: u8,
}

/// Without a signal, in mV. The default calibration of the analog receiver goes
/// from 1600 to 2100.
const NOISE_MV: i32 = 1560;
/// The strongest signal is this much above it.
const RANGE_MV: i32 = 520;

static HDZERO_MHZ: AtomicU16 = AtomicU16::new(0);
static ANALOG_MHZ: AtomicU16 = AtomicU16::new(0);

fn parse(text: &str) -> Option<Vec<Signal>> {
    let signal = |text: &str| {
        let (mhz, percent) = text.trim().split_once(['h', 'a'])?;
        Some(Signal { mhz: mhz.parse().ok()?, is_hdzero: text.contains('h'), percent: percent.parse().ok()? })
    };
    text.split(',').map(signal).collect()
}

fn signals() -> Option<&'static [Signal]> {
    static SIGNALS: OnceLock<Option<Vec<Signal>>> = OnceLock::new();
    SIGNALS.get_or_init(|| parse(&std::env::var("HDZ_SIGNALS").ok()?)).as_deref()
}

pub fn battery_mv() -> Option<i32> {
    static BATTERY: OnceLock<Option<i32>> = OnceLock::new();
    *BATTERY.get_or_init(|| std::env::var("HDZ_BATTERY_MV").ok()?.parse().ok())
}

pub fn tune_hdzero(band: u8, channel: u8) {
    let entry = crate::scan::with_hdzero(band as i8, channel as i8);
    HDZERO_MHZ.store(entry.map_or(0, |entry| entry.freq_mhz), Relaxed);
}

pub fn tune_analog(mhz: u16) {
    ANALOG_MHZ.store(mhz, Relaxed);
}

fn hdzero() -> Option<Option<Signal>> {
    let mhz = HDZERO_MHZ.load(Relaxed);
    signals().map(|all| all.iter().copied().find(|signal| signal.is_hdzero && signal.mhz == mhz))
}

/// Whether the HDZero receiver has a picture.
pub fn has_picture() -> bool {
    hdzero().is_none_or(|signal| signal.is_some())
}

/// The gain that the HDZero receiver is at, from 0 to 60.
pub fn gain() -> Option<u8> {
    // The real chips take a while for this, and the receivers answer meanwhile.
    std::thread::sleep(std::time::Duration::from_millis(30));
    hdzero().map(|signal| signal.map_or(0, |signal| (u32::from(signal.percent) * 60).div_ceil(100) as u8))
}

/// What the analog receiver measures at this frequency, in mV.
pub fn level_mv(mhz: u16) -> Option<i32> {
    static NOISE: AtomicU32 = AtomicU32::new(1);
    let noise = NOISE.fetch_add(0x9e37_79b9, Relaxed).wrapping_mul(0x85eb_ca6b) >> 16;
    let level = |signal: &Signal| {
        // HDZero is wide and almost flat on top, analog has one sharp peak.
        let (flat, slope) = if signal.is_hdzero { (6, 9) } else { (0, 10) };
        let away = i32::from(signal.mhz.abs_diff(mhz));
        let beyond = (away - flat).max(0);
        let falls = (100 - away.min(flat) * 2 - beyond * beyond * 88 / (slope * slope)).max(0);
        RANGE_MV * i32::from(signal.percent) / 100 * falls / 100
    };
    let most = signals()?.iter().map(level).max().unwrap_or(0);
    Some(NOISE_MV + most + noise as i32 % 12)
}

/// As the converter gives it.
pub fn converter() -> Option<i32> {
    level_mv(ANALOG_MHZ.load(Relaxed)).map(|mv| mv * 4096 / 3300)
}

#[test]
fn reads_the_signals() {
    let signal = |mhz, is_hdzero, percent| Signal { mhz, is_hdzero, percent };
    assert_eq!(parse("5658h90, 5740a70"), Some(vec![signal(5658, true, 90), signal(5740, false, 70)]));
    assert_eq!(parse("5658"), None);
    assert_eq!(parse("h90"), None);
}
