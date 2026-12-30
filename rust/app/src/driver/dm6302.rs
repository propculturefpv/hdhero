//! The two DM6302 radio chips. Each has two receivers, one for each antenna.
//!
//! They sit behind the FPGA, which passes on what is written to its registers
//! 0x90 to 0x9f.

mod tables;

use std::sync::Mutex;

use super::dm5680;
use super::i2c::FPGA;
use crate::log::{error, info};
use tables::Write;

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
enum Chips {
    Left = 1,
    Right = 2,
    Both = 3,
}

/// Which of the two receivers inside a chip.
#[derive(Clone, Copy, PartialEq)]
enum Receiver {
    First,
    Second,
}

/// The FPGA has one set of registers for this, so one transfer at a time.
static TRANSFER: Mutex<()> = Mutex::new(());

/// Selects which registers page 3 shows.
const BANK: u16 = 0x6ff0;

fn address(address: u16) {
    FPGA.write(0x91, address as u8);
    FPGA.write(0x92, (address >> 8) as u8);
}

/// From the left and the right chip.
fn read(register: u16) -> [u32; 2] {
    let _transfer = TRANSFER.lock().unwrap();
    address(register);
    FPGA.write(0x90, 0x10);
    let word = |lowest| (lowest..lowest + 4).rev().fold(0, |value, byte| value << 8 | u32::from(FPGA.read(byte)));
    [word(0x98), word(0x9c)]
}

fn write(chips: Chips, register: u16, value: u32) {
    let _transfer = TRANSFER.lock().unwrap();
    address(register);
    for (register, byte) in (0x93..).zip(value.to_le_bytes()) {
        FPGA.write(register, byte);
    }
    FPGA.write(0x90, chips as u8);
}

fn program(chips: Chips, writes: &[Write]) {
    for &(register, value) in writes {
        write(chips, register, value);
    }
}

impl Chips {
    /// What this one answers.
    fn read(self, register: u16) -> u32 {
        let [left, right] = read(register);
        if self == Self::Left {
            left
        } else {
            right
        }
    }
}

impl Receiver {
    /// The second receiver has the same registers at other addresses.
    fn at(self, register: u16) -> u16 {
        if self == Self::First {
            return register;
        }
        register
            + match register {
                0x3480..0x34c0 => 0x40,
                0x3500..0x3600 => 0x100,
                0x3728..0x3750 => 0x28,
                0x3800..0x3a00 => 0x200,
                _ => 0,
            }
    }

    fn write(self, chip: Chips, register: u16, value: u32) {
        write(chip, self.at(register), value);
    }

    fn program(self, writes: &[Write]) {
        for &(register, value) in writes {
            self.write(Chips::Both, register, value);
        }
    }

    /// Measure the offset that the analog part adds, so that the chip can take
    /// it off again.
    fn remove_offset(self, chip: Chips) {
        let set = |register, value| self.write(chip, register, value);
        write(chip, BANK, 0x19);
        write(chip, 0x3194, 0x1_ffff);
        write(chip, BANK, 0x18);
        set(0x3494, 0x0667_27c0); // Nothing from the antenna meanwhile.
        for (register, value) in [(0x3540, 0), (0x3544, 0), (0x3550, 0x7f), (0x3554, 0)] {
            set(register, value);
        }
        for (result, stages) in [
            (0x3540, [(1, 0x1fe5_ff49, 0x01), (2, 0x2fa5_ff49, 0x11)]),
            (0x3544, [(4, 0x4f9d_ff49, 0x21), (8, 0x8f8d_ff49, 0x31)]),
        ] {
            let mut offset = 0;
            for ((stage, path, start), shift) in stages.into_iter().zip([0, 16]) {
                set(0x354c, stage);
                set(0x3500, path);
                set(0x3554, start);
                super::sleep_us(1000);
                set(0x3554, 0);
                offset |= (chip.read(self.at(0x3558)) & 0xffff) << shift;
                set(result, offset);
            }
        }
        set(0x354c, 0);
        set(0x3500, 0x0f85_ffc9);
        set(0x3494, 0x0667_27cc);
    }
}

/// What the factory measured for one chip.
#[derive(Default)]
struct Calibration {
    /// For the bands around 5.8 GHz only.
    receivers: Vec<(Receiver, Correction)>,
}

struct Correction {
    image: [u32; 3],
    distortion: u32,
}

/// The number that starts at this byte.
fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// Read bytes from the chip's fuses. `None` if it does not finish.
fn read_fuses<const N: usize>(chip: Chips, block: u32, first: u32) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    for (at, byte) in (first..).zip(&mut bytes) {
        write(chip, 0x37d0, block << 11 | at << 4 | 1);
        if !(0..32).any(|_| chip.read(0x37d4) & 1 == 0) {
            error!("DM6302 {}: fuse {block}/{at} does not answer", chip as u8);
            return None;
        }
        *byte = chip.read(0x37d8) as u8;
    }
    Some(bytes)
}

/// The corrections, and the values for registers 0x6f14 and 0x6f18.
fn read_calibration(chip: Chips) -> Option<(Calibration, [u32; 2])> {
    const BLOCKS: u16 = 10;
    let bands = u16::from_le_bytes(read_fuses(chip, 0, 66)?);
    if bands > BLOCKS {
        error!("DM6302 {}: {bands} bands cannot be", chip as u8);
        return None;
    }
    let general: [u8; 12] = read_fuses(chip, 1, 0)?;
    let trim = u32::from(general[0] & 0x1f) << 3 | u32::from(general[2] & 7);
    let mut calibration = Calibration::default();
    for band in 0..u32::from(bands) {
        for (receiver, at) in [(Receiver::First, 0), (Receiver::Second, 64)] {
            let range: [u8; 4] = read_fuses(chip, band + 2, at)?;
            let [start, stop] = [0, 2].map(|n| u16::from_le_bytes([range[n], range[n + 1]]));
            if start >= 5000 && start < stop && stop <= 6000 {
                let bytes: [u8; 16] = read_fuses(chip, band + 2, at + 4)?;
                let image = [0, 4, 8].map(|n| word(&bytes, n));
                calibration.receivers.push((receiver, Correction { image, distortion: word(&bytes, 12) }));
            }
        }
    }
    Some((calibration, [word(&general, 4), trim]))
}

impl Calibration {
    /// Read it, and set what holds for the whole chip.
    fn load(chip: Chips) -> Self {
        write(chip, BANK, 0x19);
        write(chip, 0x30e0, 1);
        write(chip, BANK, 0x18);
        let found = read_calibration(chip);
        write(chip, 0x37d0, 0);
        write(chip, BANK, 0x19);
        write(chip, 0x30e0, 0);
        let Some((calibration, [reference, trim])) = found else { return Self::default() };
        info!("DM6302 {}: {} corrections", chip as u8, calibration.receivers.len());
        if calibration.is_complete() || cfg!(not(feature = "goggle")) {
            write(chip, 0x6f14, reference);
            write(chip, 0x6f18, trim);
        }
        calibration
    }

    /// Whether there is something for both receivers.
    fn is_complete(&self) -> bool {
        [Receiver::First, Receiver::Second].iter().all(|wanted| self.receivers.iter().any(|(found, _)| found == wanted))
    }

    fn apply(&self, chip: Chips) {
        write(chip, BANK, 0x18);
        write(chip, 0x33ac, 0x12);
        for (receiver, correction) in &self.receivers {
            receiver.write(chip, 0x34ac, correction.distortion);
            for (register, value) in (0x3990..).step_by(4).zip(correction.image) {
                receiver.write(chip, register, value);
            }
            receiver.write(chip, 0x3980, 0xc);
        }
    }
}

/// Reset the chips until both answer. `None` if they do not.
fn start() -> Option<[Calibration; 2]> {
    let mut retried = false;
    for attempt in 1..=10 {
        dm5680::reset_radio(0);
        super::sleep_us(1000);
        dm5680::reset_radio(1);
        super::sleep_us(100_000);
        program(Chips::Both, tables::START);
        if read(BANK) != [0x18; 2] {
            continue;
        }
        let calibration = [Chips::Left, Chips::Right].map(Calibration::load);
        if calibration.iter().all(Calibration::is_complete) {
            return Some(calibration);
        }
        // They can answer while the fuses still read as zero. Try once more.
        if !retried && attempt < 10 {
            info!("DM6302: no full calibration, starting again");
            retried = true;
            dm5680::run_baseband(0);
            super::sleep_us(100_000);
            continue;
        }
        error!("DM6302: no full calibration");
        return if cfg!(feature = "goggle") { None } else { Some(calibration) };
    }
    error!("DM6302: no answer");
    None
}

/// Start the radio on R1. False if the chips do not work.
pub fn init(narrow: bool) -> bool {
    if cfg!(feature = "emulator") {
        return true;
    }
    let Some([left, right]) = start() else { return false };
    let (pll, filter, adc, fir, front_1, front_2) = if narrow {
        use tables::*;
        (PLL_NARROW, FILTER_NARROW, ADC_NARROW, FIR_NARROW, FRONT_1_NARROW, FRONT_2_NARROW)
    } else {
        use tables::*;
        (PLL_WIDE, FILTER_WIDE, ADC_WIDE, FIR_WIDE, FRONT_1_WIDE, FRONT_2_WIDE)
    };
    program(Chips::Both, pll);
    tune(0, false);
    for block in [tables::RF_1, filter, adc, front_1, fir, tables::GAIN] {
        Receiver::First.program(block);
    }
    program(Chips::Both, tables::RF_2);
    for block in [filter, adc, fir] {
        Receiver::Second.program(block);
    }
    program(Chips::Both, front_2);
    Receiver::Second.program(tables::GAIN);
    let clock = if narrow { 0x9ea2_c008 } else { 0x9e22_e0f0 };
    program(Chips::Both, &[(0x390c, clock), (0x3b0c, clock)]);
    program(Chips::Both, tables::GAIN_END);
    left.apply(Chips::Left);
    right.apply(Chips::Right);
    for chip in [Chips::Left, Chips::Right] {
        Receiver::First.remove_offset(chip);
        super::sleep_us(10_000);
        Receiver::Second.remove_offset(chip);
    }
    write(Chips::Both, BANK, 0);
    for (register, word) in (0x3000..).step_by(4).zip(tables::PROGRAM) {
        write(Chips::Both, register, word);
    }
    run_program(false);
    info!("DM6302: started");
    true
}

/// Let the chips' own processors follow the signal, or stop them.
pub fn run_program(run: bool) {
    write(Chips::Both, 0x67fc, run.into());
}

/// `channel` is a line of `tables::CHANNELS`. Channels far from the others need
/// another range of the oscillator.
fn tune(channel: usize, other_range: bool) {
    let Some(&[coarse, whole, fraction]) = tables::CHANNELS.get(channel) else {
        return error!("DM6302: there is no channel {channel}");
    };
    let either = |usual, other| if other_range { other } else { usual };
    let range = either(0x8030, 0x8031);
    program(
        Chips::Both,
        &[
            (BANK, 0x18),
            (0x3130, 0x13),
            (0x3134, 0x13),
            (0x3138, 0x370),
            (0x313c, 0x410),
            (0x3140, 0),
            (0x3144, either(0x0d64_0735, 0x1524_0735)),
            (0x3148, 0x0101_7f03),
            (0x314c, either(0x0222_88a2, 0x0212_88a2)),
            (0x3150, 0x00ff_cf33),
            (0x3154, either(0x1f0c_3440, 0x1f2c_3840)),
        ],
    );
    // First coarse, then fine.
    for step in [2, 3] {
        program(Chips::Both, &[(0x3128, range), (0x3120, coarse), (0x311c, step), (0x3118, 1), (0x3118, 0)]);
    }
    program(
        Chips::Both,
        &[
            (0x3150, 0x00ff_cfb3),
            (0x3104, whole),
            (0x3108, fraction),
            (0x3100, 0),
            (0x3100, 3),
            (0x3150, 0x0003_33b3),
            (0x3140, either(0x0707_0000, 0x0707_0002)),
            (0x3130, 0x10),
        ],
    );
}

/// Band 1 is the low band. The other one has 12 channels.
#[no_mangle]
extern "C" fn DM6302_SetChannel(band: u8, channel: u8) {
    #[cfg(feature = "emulator")]
    crate::emulator::world::tune_hdzero(band, channel);
    let low = band == 1;
    let channel = usize::from(channel) + if low { 12 } else { 0 };
    tune(channel, low || channel == 8 || channel == 9);
}

/// The step from 0 to 60 that each of the four receivers is at, 61 if unknown.
#[no_mangle]
unsafe extern "C" fn DM6302_get_gain(gain: *mut u8) {
    #[cfg(feature = "emulator")]
    if let Some(step) = crate::emulator::world::gain() {
        // SAFETY: as below.
        return unsafe { gain.cast::<[u8; 4]>().write([step; 4]) };
    }
    let step = |value: u32| {
        let steps = tables::GAIN_STEPS;
        steps.iter().position(|&step| u32::from(step) == value & 0x3ff).unwrap_or(steps.len()) as u8
    };
    write(Chips::Both, 0x67fc, 0);
    write(Chips::Both, BANK, 0x18);
    let [a, b] = read(0x39a8).map(step);
    let [c, d] = read(0x3ba8).map(step);
    // SAFETY: the caller passes room for four.
    unsafe { gain.cast::<[u8; 4]>().write([a, b, c, d]) };
}

/// What both chips answer after the first writes. It should be 0x18.
pub fn ask() -> [u32; 2] {
    program(Chips::Both, tables::START);
    read(BANK)
}

#[no_mangle]
extern "C" fn DM6302_Init0(chip: u8) {
    let chips = match chip {
        1 => Chips::Left,
        2 => Chips::Right,
        _ => Chips::Both,
    };
    program(chips, tables::START);
}

#[no_mangle]
unsafe extern "C" fn SPI_Read(page: u8, register: u16, left: *mut u32, right: *mut u32) {
    let values = read(u16::from(page) << 12 | register);
    // SAFETY: the caller passes two numbers.
    unsafe {
        *left = values[0];
        *right = values[1];
    }
}
