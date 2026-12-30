//! The RTC6715, the analog receiver inside the BoxPro and the Goggles 2.

use std::ffi::{c_int, c_void};

use super::sleep_us;
use crate::ffi::rtc6715_t;
use crate::shared::Shared;

#[no_mangle]
static rtc6715: Shared<rtc6715_t> = Shared::new(rtc6715_t { init: Some(init), set_ch: Some(select), rssi: 0 });

#[cfg(feature = "goggle")]
unsafe extern "C" fn init(_power: bool, _audio: bool) {}
#[cfg(feature = "goggle")]
unsafe extern "C" fn select(_channel: c_int) {}

#[cfg(not(feature = "goggle"))]
use receiver::{init, set_channel as select};

pub fn power_off() {
    // SAFETY: a safe function with the type that C expects.
    unsafe { init(false, false) };
}

#[cfg(not(feature = "goggle"))]
pub use receiver::{prepare, tune};

/// Channels are counted from 0. Any other number does nothing.
#[cfg(not(feature = "goggle"))]
pub fn set_channel(channel: c_int) {
    // SAFETY: as above.
    unsafe { receiver::set_channel(channel) };
}

/// Measures the signal while the pilot flies on this receiver.
#[no_mangle]
extern "C" fn thread_rtc6715_rssi(_: *mut c_void) -> *mut c_void {
    loop {
        #[cfg(not(feature = "goggle"))]
        if receiver::in_use() {
            let rssi = receiver::rssi();
            rtc6715.update(|state| state.rssi = rssi);
        }
        sleep_us(100_000);
    }
}

#[cfg(not(feature = "goggle"))]
mod receiver {
    use std::ffi::c_int;
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

    use crate::driver::i2c::FPGA;
    use crate::driver::{gpadc, sleep_us};
    use crate::ffi;
    use crate::log::info;

    /// Bands A, B, E, F, R and L.
    #[rustfmt::skip]
    const CHANNELS: [u32; 48] = [
        0x2a05, 0x299b, 0x2991, 0x2987, 0x291d, 0x2913, 0x2909, 0x289f,
        0x2903, 0x290c, 0x2916, 0x291f, 0x2989, 0x2992, 0x299c, 0x2a05,
        0x2895, 0x288b, 0x2881, 0x2817, 0x2a0f, 0x2a19, 0x2a83, 0x2a8d,
        0x2906, 0x2910, 0x291a, 0x2984, 0x298e, 0x2998, 0x2a02, 0x2a0c,
        0x281d, 0x2890, 0x2902, 0x2915, 0x2987, 0x299a, 0x2a0c, 0x2a1f,
        0x2609, 0x261c, 0x268e, 0x2701, 0x2713, 0x2786, 0x2798, 0x280b,
    ];

    /// The FPGA passes this on to the receiver.
    fn write(register: u8, value: u32, settle_us: u64) {
        const BASE: u8 = if cfg!(feature = "boxpro") { 0xa0 } else { 0xb0 };
        let [low, middle, high, _] = value.to_le_bytes();
        FPGA.program(&[(BASE + 1, register), (BASE + 2, low), (BASE + 3, middle), (BASE + 4, high), (BASE, 1)]);
        sleep_us(settle_us);
    }

    fn power(on: bool) {
        #[cfg(feature = "boxpro")]
        crate::driver::gpio::set(ffi::GPIO_RTC6715_ON, on);
        #[cfg(not(feature = "boxpro"))]
        crate::driver::dm5680::internal_analog_power(on);
        if on {
            sleep_us(200_000);
        }
        info!("RTC6715 power: {on}");
    }

    pub unsafe extern "C" fn init(power_on: bool, audio_on: bool) {
        gpadc::switch(power_on);
        power(power_on);
        write(0x0a, if audio_on { 0x10c13 } else { 0x10df3 }, 10_000);
    }

    pub unsafe extern "C" fn set_channel(channel: c_int) {
        let Some(&value) = usize::try_from(channel).ok().and_then(|channel| CHANNELS.get(channel)) else { return };
        #[cfg(feature = "emulator")]
        crate::emulator::world::tune_analog(crate::scan::scan_analog_idx_to_mhz[channel as usize]);
        prepare();
        write(0x01, value, 10_000);
        info!("RTC6715 channel {channel}");
    }

    /// The first register is the same for all frequencies.
    pub fn prepare() {
        write(0x00, 0x08, 10_000);
    }

    pub fn tune(mhz: u16, settle_us: u32) {
        write(0x01, rtc6715_freq_to_reg(mhz), settle_us.into());
    }

    /// The receiver mixes down to 479 MHz, and its two dividers work on half the
    /// oscillator frequency: `(f - 479) / 2 = N * 32 + A`, with A in bits 6 to 0
    /// and N above. 5865 MHz gives 2693, so N = 84 and A = 5: 0x2a05, channel A1.
    #[no_mangle]
    extern "C" fn rtc6715_freq_to_reg(mhz: u16) -> u32 {
        let half = u32::from(mhz).wrapping_sub(479) / 2;
        (half / 32) << 7 | half % 32
    }

    #[no_mangle]
    extern "C" fn rtc6715_tune_prepare() {
        prepare();
    }

    #[no_mangle]
    extern "C" fn rtc6715_tune_fast(mhz: u16, settle_us: u32) {
        tune(mhz, settle_us);
    }

    #[no_mangle]
    extern "C" fn rtc6715_get_rssi() -> c_int {
        rssi()
    }

    /// In mV. The last one again if there is no new one.
    pub fn rssi() -> i32 {
        static LAST: AtomicI32 = AtomicI32::new(0);
        if let Some(value @ 0..) = gpadc::read() {
            LAST.store(3300i32.wrapping_mul(value) / 4096, Relaxed);
        }
        LAST.load(Relaxed)
    }

    pub fn in_use() -> bool {
        // SAFETY: plain numbers that the C side changes.
        unsafe {
            ffi::g_app_state == ffi::APP_STATE_VIDEO
                && ffi::g_source_info.source == ffi::SOURCE_AV_MODULE
                && (ffi::g_setting.source.analog_module == ffi::SETTING_SOURCES_ANALOG_MODULE_INTERNAL
                    || ffi::g_setting.source.auto_protocol_detect)
        }
    }

    #[test]
    fn every_channel_agrees_with_the_formula() {
        for (channel, mhz) in [(0, 5865), (7, 5725), (8, 5733), (32, 5658), (39, 5917), (40, 5362), (47, 5621)] {
            assert_eq!(rtc6715_freq_to_reg(mhz), CHANNELS[channel], "{mhz}");
        }
    }
}
