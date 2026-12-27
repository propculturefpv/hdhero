//! The names of the channels.

use std::ffi::{c_char, c_int, CStr};

use crate::ffi::{self, g_setting};
use crate::shared::Shared;

const RACE: [&CStr; 12] = [c"R1", c"R2", c"R3", c"R4", c"R5", c"R6", c"R7", c"R8", c"E1", c"F1", c"F2", c"F4"];
const LOW: [&CStr; 8] = [c"L1", c"L2", c"L3", c"L4", c"L5", c"L6", c"L7", c"L8"];
const ANALOG: [&CStr; 48] = [
    c"A1", c"A2", c"A3", c"A4", c"A5", c"A6", c"A7", c"A8", //
    c"B1", c"B2", c"B3", c"B4", c"B5", c"B6", c"B7", c"B8", //
    c"E1", c"E2", c"E3", c"E4", c"E5", c"E6", c"E7", c"E8", //
    c"F1", c"F2", c"F3", c"F4", c"F5", c"F6", c"F7", c"F8", //
    c"R1", c"R2", c"R3", c"R4", c"R5", c"R6", c"R7", c"R8", //
    c"L1", c"L2", c"L3", c"L4", c"L5", c"L6", c"L7", c"L8", //
];

/// `band` 0 is Raceband, 1 is Lowband. Channels count from 1.
pub fn hdzero(band: u8, channel: u8) -> &'static CStr {
    let names: &[_] = match band {
        0 => &RACE,
        1 => &LOW,
        _ => return c"--",
    };
    names.get(usize::from(channel).wrapping_sub(1)).unwrap_or(&names[0])
}

pub fn analog(channel: u8) -> &'static CStr {
    ANALOG.get(usize::from(channel).wrapping_sub(1)).unwrap_or(&c"--")
}

#[no_mangle]
extern "C" fn channel2str(is_hdzero: u8, band: u8, channel: u8) -> *const c_char {
    if is_hdzero != 0 { hdzero(band, channel) } else { analog(channel) }.as_ptr()
}

/// With the protocol after it, or "Dual" if the other one has a channel at the
/// same frequency. The answer is valid until the next call.
#[no_mangle]
extern "C" fn channel2str_tagged(protocol: c_int, channel: u8) -> *const c_char {
    static TEXT: Shared<[c_char; 16]> = Shared::new([0; 16]);
    let index = (channel as i8).wrapping_sub(1);
    // SAFETY: plain numbers, and sound for any number.
    let text = unsafe {
        let band = g_setting.source.hdzero_band as u8;
        match protocol {
            1 => {
                let kind = if ffi::scan_hdz_is_dual(band as i8, index) { "Dual" } else { "HDZ" };
                format!("{}/{kind}", hdzero(band, channel).to_string_lossy())
            }
            2 => {
                let kind = if ffi::scan_analog_is_dual(index) { "Dual" } else { "ANA" };
                format!("{}/{kind}", analog(channel).to_string_lossy())
            }
            _ => "----".into(),
        }
    };
    let mut buffer = [0; 16];
    for (to, from) in buffer[..15].iter_mut().zip(text.bytes()) {
        *to = from as c_char;
    }
    TEXT.set(buffer);
    TEXT.as_ptr().cast()
}

#[test]
fn a_channel_that_does_not_exist_has_a_name() {
    let name = |is_hdzero, band, channel| {
        // SAFETY: a C string that never changes.
        unsafe { CStr::from_ptr(channel2str(is_hdzero, band, channel)) }.to_str().unwrap()
    };
    assert_eq!(name(0, 0, 0), "--");
    assert_eq!(name(0, 0, 49), "--");
    assert_eq!(name(0, 0, 255), "--");
    assert_eq!(name(0, 0, 1), "A1");
    assert_eq!(name(0, 0, 48), "L8");
    assert_eq!(name(1, 0, 12), "F4");
    assert_eq!(name(1, 1, 8), "L8");
    assert_eq!(name(1, 255, 1), "--");
}
