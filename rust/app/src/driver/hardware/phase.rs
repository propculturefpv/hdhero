//! When exactly the chips take over each pixel, for every source. The values are
//! in files, so that they can be tried out without another build.

use std::path::Path;

use crate::driver::{it66021, it66121};
use crate::ffi::{self, video_source_t};
use crate::shared::Shared;
use crate::util::{execute, write_text};

#[cfg(not(feature = "boxpro"))]
use crate::driver::{
    i2c::{AL_FPGA, FPGA},
    tp2825,
};

const COUNT: usize = ffi::VIDEO_SOURCE_NUM as usize;
type Phases = [u32; COUNT];

/// The first one is not a source but the version of the file.
const NAMES: [&str; COUNT] = [
    "VERSION",
    "MENU_UI",
    "HDZERO_IN_720P60_50",
    "HDZERO_IN_720P90",
    "HDZERO_IN_1080P30",
    "AV_IN",
    "HDMI_IN_1080P50",
    "HDMI_IN_1080P60",
    "HDMI_IN_1080POTHER",
    "HDMI_IN_720P50",
    "HDMI_IN_720P60",
    "HDMI_IN_720P100",
    "TP2825_EX",
];
const VERSION: usize = 0;

/// The FPGA's registers 0x8d and 0x8e, the AL FPGA's 0x14, and the HDMI output.
#[cfg(feature = "goggle")]
#[rustfmt::skip]
const VIDEO_CLOCK: Phases = [
    6,
    0x1084_0000, 0x1084_0000, 0x1084_0000, 0x1084_0000, 0x1084_0000,
    0x1004_0000, 0x1004_0000, 0x1004_0000, 0x0004_0000, 0x0004_0000, 0x1004_0000,
    0,
];
/// The FPGA's register 0x8e in bits 16 to 23.
#[cfg(feature = "goggle2")]
#[rustfmt::skip]
const VIDEO_CLOCK: Phases = [
    14,
    0x0020_0000, 0x0001_0000, 0x0020_0000, 0, 0x0001_0000,
    0, 0, 0, 0, 0, 0x0020_0000,
    0,
];

/// Bit 0: HDMI input, 1: analog input, 2: OSD, 3: recorder, 4, 5 and 7: HDMI
/// output, 6: OLED.
#[rustfmt::skip]
const PIXEL_CLOCKS: Phases = if cfg!(feature = "goggle2") {
    [4, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0, 1, 0]
} else {
    [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
};

#[cfg(not(feature = "boxpro"))]
#[no_mangle]
static vclk_phase: Shared<Phases> = Shared::new([0; COUNT]);
static PIXEL_CLOCK_PHASES: Shared<Phases> = Shared::new([0; COUNT]);

/// A whole number like C writes it, with 0x or a leading 0.
fn number(text: &str) -> Option<u32> {
    let (digits, base) = if let Some(digits) = text.strip_prefix("0x").or(text.strip_prefix("0X")) {
        (digits, 16)
    } else if text.len() > 1 && text.starts_with('0') {
        (&text[1..], 8)
    } else {
        (text, 10)
    };
    u32::from_str_radix(digits, base).ok()
}

/// The lines of a file, a name and a number each, up to the first bad one.
fn entries(text: &str) -> impl Iterator<Item = (&str, u32)> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_ascii_whitespace();
            Some((words.next()?, words.next()?))
        })
        .map_while(|(name, value)| Some((name, number(value)?)))
}

fn read(path: &str) -> Option<String> {
    Some(String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned())
}

fn write(path: &str, phases: &Phases) {
    let line = |(name, value)| format!("VIDEO_SOURCE_{name} 0x{value:08x}\r\n");
    let text: String = NAMES.iter().zip(phases).map(line).collect();
    write_text(Path::new(path), text.as_bytes());
}

/// Take the values from the file. If there is none, or one for another version,
/// take ours and write them if `create` is set.
fn load(path: &str, ours: &Phases, create: bool, phases: &Shared<Phases>) {
    let mut found = [None; COUNT];
    let text = read(path);
    for (name, value) in text.as_deref().into_iter().flat_map(entries) {
        let known = |name: &str| NAMES.iter().position(|&known| known == name);
        if let Some(source) = name.strip_prefix("VIDEO_SOURCE_").and_then(known) {
            found[source] = Some(value).filter(|&value| value != u32::MAX);
        }
    }
    if text.is_none() || found[VERSION].is_some_and(|version| version != ours[VERSION]) {
        if create {
            write(path, ours);
        }
        phases.set(*ours);
    } else {
        phases.update(|phases| {
            for (phase, found) in phases.iter_mut().zip(found) {
                *phase = found.unwrap_or(*phase);
            }
        });
    }
}

/// If the card has such a file, write the values that are in use into it.
fn dump(path: &str, phases: &Shared<Phases>) {
    if std::fs::File::open(path).is_ok() {
        write(path, &phases.get());
    }
}

/// The card can turn single clocks around. "MODE3 2" is about the third source.
#[cfg(feature = "goggle2")]
fn load_inversions() {
    const FILE: &str = "/mnt/extsd/vclk_phase_inv.txt";
    let Some(text) = read(FILE) else { return };
    for (name, value) in entries(&text) {
        let source = name.strip_prefix("MODE").or(name.strip_prefix("mode")).and_then(|n| n.parse().ok());
        let Some(source @ 1..COUNT) = source else { break };
        let turned = (value & 1) << 16 | (value >> 1 & 1) << 21;
        vclk_phase.update(|phases| phases[source] = VIDEO_CLOCK[source] ^ turned);
    }
    write("/etc/vclk_phase.cfg", &vclk_phase.get());
    execute("rm /mnt/extsd/vclk_phase_inv.txt");
}

#[cfg(not(feature = "boxpro"))]
#[no_mangle]
extern "C" fn vclk_phase_init() {
    load("/etc/vclk_phase.cfg", &VIDEO_CLOCK, cfg!(feature = "goggle2"), &vclk_phase);
    #[cfg(feature = "goggle2")]
    load_inversions();
    dump("/mnt/extsd/vclk_phase_dump.cfg", &vclk_phase);
}

#[no_mangle]
extern "C" fn pclk_phase_init() {
    #[cfg(feature = "goggle")]
    vclk_phase_init();
    execute("cp /mnt/extsd/pclk_phase.cfg /etc/pclk_phase.cfg");
    execute("rm /mnt/extsd/pclk_phase.cfg");
    load("/etc/pclk_phase.cfg", &PIXEL_CLOCKS, true, &PIXEL_CLOCK_PHASES);
    dump("/mnt/extsd/pclk_phase_dump.cfg", &PIXEL_CLOCK_PHASES);
}

/// `inverted` turns the FPGA's own clock around, on the first goggles.
#[cfg(not(feature = "boxpro"))]
pub fn set_video_clock(source: video_source_t, inverted: bool) {
    let [output, al, a, b] = vclk_phase.get()[source as usize].to_le_bytes();
    if cfg!(feature = "goggle") {
        FPGA.write(0x8d, b ^ u8::from(inverted) << 4);
    }
    FPGA.write(0x8e, a);
    if cfg!(feature = "goggle") {
        AL_FPGA.write(0x14, al);
        it66121::IT66121_set_phase(output & 3, 0);
    }
}

pub fn set_pixel_clocks(source: video_source_t) {
    let phase = PIXEL_CLOCK_PHASES.get()[source as usize];
    let bit = |n: u32| phase >> n & 1 != 0;
    #[cfg(feature = "goggle2")]
    it66021::set_clock_of_goggles_2(bit(0));
    #[cfg(not(feature = "goggle2"))]
    it66021::IT66021_Set_Pclk(bit(0).into(), 0);
    #[cfg(not(feature = "boxpro"))]
    tp2825::TP2825_Set_Pclk(bit(1).into());
    // The processor's own registers, one for the OSD and one for the recorder.
    execute(&format!("aww 0x06542008 0x{:08x}", 3 | u32::from(bit(2)) << 3));
    execute(if bit(3) { "aww 0x06601004 0x010000a0" } else { "aww 0x06601004 0x010100a0" });
    it66121::IT66121_set_phase((phase >> 4 & 3) as u8, bit(7).into());
    #[cfg(not(feature = "boxpro"))]
    AL_FPGA.write(0x14, bit(6).into());
}

#[test]
fn numbers_like_strtoul() {
    let texts = ["0x1f", "010", "0", "12", "0x", "x", "7y"];
    assert_eq!(texts.map(number), [Some(31), Some(8), Some(0), Some(12), None, None, None]);
}

#[test]
fn a_bad_line_ends_the_file() {
    let text = "A 1\r\n\nB\nC 0x2 more\nD ?\nE 5\n";
    assert_eq!(entries(text).collect::<Vec<_>>(), [("A", 1), ("C", 2)]);
}
