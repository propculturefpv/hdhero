//! The TP2825, which turns the analog picture into a digital one.

use super::{gpio, sleep_us};
use crate::log::info;

#[cfg(feature = "goggle")]
use goggle as chip;
#[cfg(not(feature = "goggle"))]
use newer as chip;

#[no_mangle]
pub extern "C" fn TP2825_close() {
    gpio::set(gpio::TP2825_RESET, false);
}

#[no_mangle]
pub extern "C" fn TP2825_open() {
    gpio::set(gpio::TP2825_RESET, true);
}

/// `av_in` is the AV input. Otherwise the picture comes from the analog module.
#[no_mangle]
pub extern "C" fn TP2825_init(av_in: bool, pal: bool) {
    TP2825_close();
    sleep_us(1000);
    TP2825_open();
    sleep_us(1000);
    chip::init(av_in, pal);
    info!("TP2825 init: av_in={av_in}, pal={pal}");
}

#[no_mangle]
pub extern "C" fn TP2825_Switch_Mode(pal: bool) {
    chip::switch_mode(pal);
}

#[no_mangle]
pub extern "C" fn TP2825_Switch_CH(av_in: bool) {
    chip::select_input(av_in);
}

#[no_mangle]
pub extern "C" fn TP2825_Set_Clamp(level: std::ffi::c_int) {
    chip::set_clamp(level as usize);
}

#[no_mangle]
pub extern "C" fn TP2825_Set_Pclk(invert: u8) {
    chip::set_clock(invert != 0);
}

/// BoxPro and Goggles 2.
#[cfg(not(feature = "goggle"))]
mod newer {
    use crate::driver::i2c::TP2825;

    const PAL: &[(u8, u8)] = &[(0x07, 0x12), (0x08, 0x18), (0x09, 0x20), (0x0a, 0x10), (0x0b, 0xd0)];
    const NTSC: &[(u8, u8)] = &[(0x07, 0x02), (0x08, 0x12), (0x09, 0xf0), (0x0a, 0x10), (0x0b, 0xd0)];

    /// Brightness, contrast, and more on the BoxPro: horizontal sharpness, hue,
    /// saturation, vertical sharpness.
    const PICTURE: &[(u8, u8)] = if cfg!(feature = "boxpro") {
        &[(0x10, 0x10), (0x11, 0x48), (0x2c, 0x28), (0x13, 0x80), (0x14, 0x80), (0x17, 0x31)]
    } else {
        &[(0x10, 0x10), (0x11, 0x48)]
    };

    fn standard(pal: bool) {
        TP2825.program(if pal { PAL } else { NTSC });
        #[cfg(feature = "boxpro")]
        super::orbit::start(0x10, if pal { 0x18 } else { 0x12 });
    }

    fn apply() {
        TP2825.write(0x06, 0x80);
    }

    pub fn init(av_in: bool, pal: bool) {
        TP2825.program(&[(0x02, if av_in { 0x44 } else { 0x40 }), (0x03, 0x25), (0x05, 0x77)]);
        standard(pal);
        TP2825.program(PICTURE);
        TP2825.write(0x25, 0x28);
        apply();
    }

    pub fn switch_mode(pal: bool) {
        standard(pal);
        apply();
    }

    pub fn select_input(av_in: bool) {
        TP2825.write(0x02, if av_in { 0x44 } else { 0x40 });
        apply();
    }

    pub fn set_clamp(_level: usize) {}
    pub fn set_clock(_invert: bool) {}
}

#[cfg(feature = "boxpro")]
pub use orbit::TP2825_orbit;

/// Moves the picture by a pixel now and then, against burn-in.
#[cfg(feature = "boxpro")]
mod orbit {
    use std::ffi::c_int;
    use std::sync::Mutex;

    use crate::driver::i2c::TP2825;

    struct Orbit {
        x: u8,
        y: u8,
        level: c_int,
        step: usize,
    }

    static ORBIT: Mutex<Orbit> = Mutex::new(Orbit { x: 0, y: 0, level: 0, step: 0 });

    /// The picture sits at a new place.
    pub fn start(x: u8, y: u8) {
        let mut orbit = ORBIT.lock().unwrap();
        (orbit.x, orbit.y, orbit.step) = (x, y, 0);
    }

    #[no_mangle]
    pub extern "C" fn TP2825_orbit(level: c_int) {
        let mut orbit = ORBIT.lock().unwrap();
        if level <= 0 || orbit.x == 0 {
            return;
        }
        if orbit.level != level {
            orbit.level = level;
            orbit.step = 0;
        }
        const SMALL: [(i8, i8); 4] = [(0, 0), (0, 1), (1, 1), (1, 0)];
        const LARGE: [(i8, i8); 4] = [(0, 0), (1, 1), (2, 0), (1, -1)];
        let (x, y) = if level > 1 { LARGE } else { SMALL }[orbit.step];
        TP2825.write(0x0a, orbit.x.wrapping_add_signed(x));
        TP2825.write(0x08, orbit.y.wrapping_add_signed(y));
        orbit.step = (orbit.step + 1) % 4;
    }
}

/// The first goggles.
#[cfg(feature = "goggle")]
mod goggle {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use crate::driver::i2c::TP2825;
    use crate::ffi;
    use crate::log::info;

    /// Some goggles have the TP2825L.
    fn is_l() -> bool {
        // SAFETY: a plain number that only `detect` changes.
        unsafe { ffi::g_hw_stat.IS_TP2825_L != 0 }
    }

    fn detect() {
        let l = TP2825.read(0x24) == 0x04;
        // SAFETY: as above.
        unsafe { ffi::g_hw_stat.IS_TP2825_L = l.into() };
        if l {
            TP2825.program(&[(0xf5, 0x00), (0xfa, 0x01)]);
            info!("TP2825L detected");
        }
    }

    fn program(registers: &[(u8, u8)]) {
        for &(register, value) in registers {
            TP2825.write(register, if register == 0x20 && is_l() { value - 0x70 } else { value });
        }
    }

    /// With automatic gain.
    fn apply() {
        TP2825.write(0x06, 0xb2);
    }

    pub fn init(av_in: bool, pal: bool) {
        detect();
        TP2825.write(0x41, (!av_in).into());
        program(if pal { PAL } else { NTSC });
        apply();
        // SAFETY: a plain number, set once at the start.
        let inverted = unsafe { ffi::vclk_phase[ffi::VIDEO_SOURCE_TP2825_EX as usize] == 1 };
        set_clock(inverted);
    }

    pub fn switch_mode(pal: bool) {
        program(if pal { SWITCH_PAL } else { SWITCH_NTSC });
        apply();
    }

    pub fn select_input(av_in: bool) {
        TP2825.write(0x41, (!av_in).into());
        apply();
    }

    /// `level`: 0 for no signal, 1 while looking for one, 2 for a good one.
    pub fn set_clamp(level: usize) {
        static LAST: AtomicUsize = AtomicUsize::new(usize::MAX);
        if LAST.swap(level, Relaxed) != level {
            let value = if is_l() { [0x4f, 0x48, 0x3e] } else { [0x7f, 0x4f, 0x3e] }[level];
            TP2825.write(0x23, value);
            info!("Clamp = {value:x}");
        }
    }

    pub fn set_clock(invert: bool) {
        TP2825.write(0x4e, if invert { 0x37 } else { 0x77 });
    }

    // Register 0x20 has another value on the TP2825L, see `program`.

    #[rustfmt::skip]
    const PAL: &[(u8, u8)] = &[
        (0x02, 0xce), (0x06, 0x32), (0x07, 0xc0), (0x08, 0x00), (0x09, 0x24), (0x0a, 0x48),
        (0x0b, 0xc0), (0x0c, 0x53), (0x0d, 0x11), (0x0e, 0x00), (0x0f, 0x00), (0x16, 0x4a),
        (0x17, 0xc0), (0x18, 0x17), (0x19, 0x20), (0x1a, 0x17), (0x1c, 0x09), (0x1d, 0x48),
        (0x20, 0xb0), (0x21, 0x86), (0x22, 0x38), (0x23, 0x3c), (0x25, 0xff), (0x26, 0x02),
        (0x27, 0x2d), (0x28, 0xc5), (0x29, 0x18), (0x2a, 0x30), (0x2b, 0x70), (0x2c, 0x1a),
        (0x2d, 0x60), (0x2e, 0x5e), (0x2f, 0x00), (0x30, 0x7a), (0x31, 0x4a), (0x32, 0x4d),
        (0x33, 0xf0), (0x34, 0x00), (0x35, 0x65), (0x36, 0xdc), (0x37, 0x00), (0x38, 0x40),
        (0x39, 0x84), (0x3a, 0x00), (0x3b, 0x03), (0x3c, 0x00), (0x3d, 0x60), (0x3e, 0x00),
        (0x3f, 0x00), (0x40, 0x00), (0x42, 0x00), (0x43, 0x12), (0x44, 0x07), (0x45, 0x49),
        (0x46, 0x00), (0x47, 0x00), (0x48, 0x00), (0x49, 0x00), (0x4a, 0x00), (0x4b, 0x00),
        (0x4c, 0xc3), (0x4d, 0x01), (0x4e, 0x37), (0x4f, 0x00),
    ];

    #[rustfmt::skip]
    const NTSC: &[(u8, u8)] = &[
        (0x02, 0xcf), (0x06, 0x32), (0x07, 0xc0), (0x08, 0x00), (0x09, 0x24), (0x0a, 0x48),
        (0x0b, 0xc0), (0x0c, 0x53), (0x0d, 0x10), (0x0e, 0x00), (0x0f, 0x00), (0x16, 0x3c),
        (0x17, 0xc0), (0x18, 0x13), (0x19, 0xf0), (0x1a, 0x07), (0x1c, 0x09), (0x1d, 0x38),
        (0x20, 0xa0), (0x21, 0x86), (0x22, 0x38), (0x23, 0x3c), (0x25, 0xff), (0x26, 0x12),
        (0x27, 0x2d), (0x28, 0xc5), (0x29, 0x18), (0x2a, 0x30), (0x2b, 0x70), (0x2c, 0x1a),
        (0x2d, 0x68), (0x2e, 0x5e), (0x2f, 0x00), (0x30, 0x62), (0x31, 0xbb), (0x32, 0x96),
        (0x33, 0xc0), (0x34, 0x00), (0x35, 0x65), (0x36, 0xdc), (0x37, 0x00), (0x38, 0x40),
        (0x39, 0x84), (0x3a, 0x00), (0x3b, 0x03), (0x3c, 0x00), (0x3d, 0x60), (0x3e, 0x00),
        (0x3f, 0x00), (0x40, 0x00), (0x42, 0x00), (0x43, 0x12), (0x44, 0x07), (0x45, 0x49),
        (0x46, 0x00), (0x47, 0x00), (0x48, 0x00), (0x49, 0x00), (0x4a, 0x00), (0x4b, 0x00),
        (0x4c, 0x03), (0x4d, 0x03), (0x4e, 0x37), (0x4f, 0x01),
    ];

    #[rustfmt::skip]
    const SWITCH_PAL: &[(u8, u8)] = &[
        (0x02, 0xce), (0x0d, 0x11), (0x19, 0x20), (0x1a, 0x17), (0x1c, 0x09), (0x1d, 0x48),
        (0x16, 0x4a), (0x18, 0x17), (0x20, 0xb0), (0x26, 0x02), (0x2d, 0x60), (0x30, 0x7a),
        (0x31, 0x4a), (0x32, 0x4d), (0x33, 0xf0), (0x4c, 0xc3), (0x4d, 0x01), (0x4f, 0x00),
    ];

    #[rustfmt::skip]
    const SWITCH_NTSC: &[(u8, u8)] = &[
        (0x02, 0xcf), (0x0d, 0x10), (0x19, 0xf0), (0x1a, 0x07), (0x1c, 0x09), (0x1d, 0x38),
        (0x16, 0x3c), (0x18, 0x13), (0x20, 0xa0), (0x26, 0x12), (0x2d, 0x68), (0x30, 0x62),
        (0x31, 0xbb), (0x32, 0x96), (0x33, 0xc0), (0x4c, 0x03), (0x4d, 0x03), (0x4f, 0x01),
    ];
}
