//! What the video transmitter sends next to the picture: rows of text from the
//! flight controller, and a packet with its own state.
//!
//! A packet is: 0x56, 0x80, index, length, the data, the exclusive or of all
//! that, and a CRC of the same. Index 0xff is the state. Any other index holds
//! the size of the screen in the upper three bits, and the row in the others.

use std::ffi::c_char;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

use crate::ffi::{self, camera_video_t, osd_resolution_t, video_resolution_t};
use crate::shared::Shared;
use crate::util::time_s;

pub const ROWS: usize = ffi::HD_VMAX as usize;
pub const COLUMNS: usize = ffi::HD_HMAX as usize;
const SPACE: u16 = b' ' as u16;
const SPACES: [u16; COLUMNS] = [SPACE; COLUMNS];

/// Rows of characters. Font page and code: 0 to 511.
pub type Cells = [[u16; COLUMNS]; ROWS];
pub const NO_CELLS: Cells = [SPACES; ROWS];

const STATE: u8 = 0xff;

/// The characters on the screen.
#[no_mangle]
static fc_osd: Shared<Cells> = Shared::new([[0; COLUMNS]; ROWS]);
#[no_mangle]
static osd_resolution: Shared<osd_resolution_t> = Shared::new(ffi::SD_3016);
/// The name of the flight controller firmware, which selects the font.
#[no_mangle]
static fc_variant: Shared<[c_char; 5]> = Shared::new(variant(*b"BTFL"));
/// From 0 to 8.
#[no_mangle]
static link_quality: Shared<u8> = Shared::new(0);
/// Bit 7: whether the transmitter protects itself from heat. Others: how much, 0 to 9.
#[no_mangle]
static vtxTempInfo: Shared<u8> = Shared::new(0);
#[no_mangle]
static fontType: Shared<u8> = Shared::new(0);
#[no_mangle]
static vtxVersion: Shared<u8> = Shared::new(0);
#[no_mangle]
static vtxType: Shared<u8> = Shared::new(0);
/// Bit 0: text arrives. Bit 1: the serial port works. Bit 3: unlocked.
#[no_mangle]
static vtxFcLock: Shared<u8> = Shared::new(0);
/// When the last whole packet came, and when the last byte.
#[no_mangle]
static last_rcv_seconds0: Shared<u16> = Shared::new(0);
#[no_mangle]
static last_rcv_seconds1: Shared<u16> = Shared::new(0);

/// Mode and, in bit 8, whether the camera is 4:3. In one variable, so that they
/// belong together.
static CAMERA: AtomicU32 = AtomicU32::new(FIRST_MODE);
const FIRST_MODE: video_resolution_t = if cfg!(feature = "emulator") { ffi::VR_1080P30 } else { ffi::VR_720P60 };

static RECEIVER: Mutex<Receiver> = Mutex::new(Receiver::new());
static LINK: Mutex<Link> = Mutex::new(Link { last: 0, received: 0, missed: 0, second: 0 });

const fn variant(name: [u8; 4]) -> [c_char; 5] {
    let [a, b, c, d] = name;
    [a as c_char, b as c_char, c as c_char, d as c_char, 0]
}

const CRC: [u8; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x80 != 0 { crc << 1 ^ 0xd5 } else { crc << 1 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

#[derive(Clone, Copy)]
enum Expected {
    Header0,
    Header1,
    Index,
    Length,
    /// The data, and how much of it is missing.
    Data(u8),
    Xor,
    Crc,
}

struct Receiver {
    expected: Expected,
    index: u8,
    xor: u8,
    crc: u8,
    filled: usize,
    /// It is not cleared for a new packet, so a short one leaves the rest as it was.
    data: [u8; 63],
    camera: Camera,
    screen: Screen,
}

impl Receiver {
    const fn new() -> Self {
        Self {
            expected: Expected::Header0,
            index: 0,
            xor: 0,
            crc: 0,
            filled: 0,
            data: [0; 63],
            camera: Camera { mode: ffi::VR_720P60, before: ffi::VR_720P50, sure: FIRST_MODE, is_4_3: false },
            screen: Screen { last_index: 0, last_resolution: ffi::HD_5018 },
        }
    }

    fn add(&mut self, byte: u8) {
        let (xor, crc) = (self.xor, self.crc);
        self.xor ^= byte;
        self.crc = CRC[usize::from(self.crc ^ byte)];
        self.expected = match self.expected {
            Expected::Header0 => {
                (self.xor, self.crc) = (byte, CRC[usize::from(byte)]);
                if u32::from(byte) == ffi::HEADER0 {
                    Expected::Header1
                } else {
                    Expected::Header0
                }
            }
            Expected::Header1 if u32::from(byte) == ffi::HEADER1 => Expected::Index,
            Expected::Index => {
                self.index = byte;
                Expected::Length
            }
            Expected::Length if usize::from(byte) <= self.data.len() => {
                self.filled = 0;
                if byte == 0 {
                    Expected::Xor
                } else {
                    Expected::Data(byte)
                }
            }
            Expected::Data(missing) => {
                self.data[self.filled] = byte;
                self.filled += 1;
                if missing == 1 {
                    Expected::Xor
                } else {
                    Expected::Data(missing - 1)
                }
            }
            Expected::Xor if byte == xor => {
                self.crc = crc; // It does not cover the other checksum.
                Expected::Crc
            }
            Expected::Crc => {
                if byte == crc {
                    self.packet();
                    last_rcv_seconds0.set(time_s() as u16);
                }
                Expected::Header0
            }
            _ => Expected::Header0,
        };
    }

    fn packet(&mut self) {
        if self.index != STATE {
            self.screen.row(self.index, &self.data);
            return;
        }
        let [camera, a, b, c, d, count, temperature, font, version, kind, lock, ratio, ..] = self.data;
        self.camera.detect(camera);
        let name = variant([a, b, c, d]);
        if name != fc_variant.get() {
            fc_variant.set(name);
            load_font(self.camera.mode == ffi::VR_1080P30 || self.camera.mode == ffi::VR_1080P24);
        }
        LINK.lock().unwrap().count(count);
        vtxTempInfo.set(temperature);
        fontType.set(font);
        vtxVersion.set(version);
        vtxType.set(kind);
        vtxFcLock.set(lock);
        match ratio {
            0xaa => self.camera.is_4_3 = true,
            0x55 => self.camera.is_4_3 = false,
            _ => {}
        }
        CAMERA.store(self.camera.sure | u32::from(self.camera.is_4_3) << 8, Relaxed);
    }
}

struct Camera {
    mode: video_resolution_t,
    before: video_resolution_t,
    /// The mode after two packets have agreed on it.
    sure: video_resolution_t,
    is_4_3: bool,
}

impl Camera {
    fn detect(&mut self, code: u8) {
        let mode = match code {
            0xaa | 0x99 => ffi::VR_720P60,
            0x66 => ffi::VR_720P50,
            0xcc => ffi::VR_720P30,
            0xee => ffi::VR_540P90,
            0x55 => ffi::VR_960x720P60,
            0x44 => ffi::VR_540P90_CROP,
            0x33 => ffi::VR_540P60,
            0x77 => ffi::VR_1080P30,
            0xbb => ffi::VR_1080P24,
            _ => self.mode,
        };
        if code_is_known(code) {
            self.before = std::mem::replace(&mut self.mode, mode);
        }
        if self.mode == self.before {
            self.sure = self.mode;
        } else if let Some(large) =
            [ffi::VR_1080P30, ffi::VR_1080P24].into_iter().find(|&large| self.mode == large || self.before == large)
        {
            load_font(self.mode == large);
        }
    }
}

fn code_is_known(code: u8) -> bool {
    matches!(code, 0xaa | 0x99 | 0x66 | 0xcc | 0xee | 0x55 | 0x44 | 0x33 | 0x77 | 0xbb)
}

fn load_font(large: bool) {
    // The BoxPro shows 1080p cameras with 720 lines.
    let large = large && cfg!(not(feature = "boxpro"));
    // SAFETY: only this thread calls it once the video is on.
    unsafe { ffi::load_fc_osd_font(large.into()) };
}

struct Screen {
    last_index: u8,
    last_resolution: osd_resolution_t,
}

impl Screen {
    fn row(&mut self, index: u8, data: &[u8]) {
        // Believe a new size only the second time.
        let mut resolution = osd_resolution.get();
        if index >> 5 == self.last_index >> 5 {
            resolution = (index >> 5).into();
        }
        if resolution >= ffi::RES_MAX {
            resolution = ffi::SD_3016;
        }
        osd_resolution.set(resolution);
        if resolution != self.last_resolution {
            clear_screen();
        }
        self.last_resolution = resolution;
        self.last_index = index;

        // Smaller screens are in the middle.
        let row = usize::from(index & 0x1f) + usize::from(resolution == ffi::HD_3016);
        let text = text(resolution, data);
        // The number can be up to 31, and there is nothing at that place.
        if row < ROWS {
            fc_osd.update(|screen| screen[row] = text);
            // SAFETY: any thread may call it.
            unsafe { ffi::osd_signal_update() };
        }
    }
}

/// The data starts with a bit for each column that has a character. For the small
/// screen, 32 bits follow that say where the text jumps to the scaled column.
/// Then come the characters, and a bit for each if it is from the second font page.
fn text(resolution: osd_resolution_t, data: &[u8]) -> [u16; COLUMNS] {
    let byte = |i: usize| data.get(i).copied().unwrap_or(0);
    let bit = |start: usize, i: usize| byte(start + i / 8) >> (i % 8) & 1 != 0;
    let (columns, characters) = if resolution == ffi::HD_5018 { (COLUMNS, 7) } else { (ffi::SD_HMAX as usize, 8) };
    let pages = characters + (0..columns).filter(|&column| bit(0, column)).count();

    let mut line = SPACES;
    let (mut used, mut place) = (0, 0);
    for column in 0..columns {
        let mut character = SPACE;
        if bit(0, column) {
            character = u16::from(byte(characters + used)) | u16::from(bit(pages, used)) << 8;
            used += 1;
        }
        match resolution {
            ffi::SD_3016 => {
                if bit(4, column) {
                    place = column * 427 / 256; // From 30 columns to 50.
                }
                line[place] = character;
                place = (place + 1) % COLUMNS;
            }
            ffi::HD_3016 => line[column + 10] = character,
            _ => line[column] = character,
        }
    }
    line
}

/// Each state packet has a number. There should be about 8 in a second.
struct Link {
    last: u8,
    received: u8,
    missed: u8,
    second: u32,
}

impl Link {
    fn count(&mut self, number: u8) {
        // One more than 255 counts as a missed one.
        if u16::from(number) != u16::from(self.last) + 1 {
            self.missed = self.missed.wrapping_add(number.wrapping_sub(self.last));
        }
        self.received = self.received.wrapping_add(1);
        self.last = number;
    }

    /// The quality of the second that ended.
    fn quality(&mut self, now: u32) -> Option<u8> {
        if now == self.second {
            return None;
        }
        let quality = match (self.received, self.missed) {
            (8.., _) | (6 | 7, 0) => 8,
            (6, 1) => 7,
            (received, _) => received,
        };
        (self.second, self.received, self.missed) = (now, 0, 0);
        Some(quality)
    }
}

/// # Safety
/// `data` must point to `length` bytes.
#[no_mangle]
unsafe extern "C" fn recive_one_frame(data: *mut u8, length: u8) {
    // SAFETY: promised by the caller.
    receive(unsafe { std::slice::from_raw_parts(data, length.into()) });
}

pub fn receive(data: &[u8]) {
    if !data.is_empty() {
        last_rcv_seconds1.set(time_s() as u16);
    }
    let mut receiver = RECEIVER.lock().unwrap();
    data.iter().for_each(|&byte| receiver.add(byte));
}

#[no_mangle]
extern "C" fn lqStatistics() {
    if let Some(quality) = LINK.lock().unwrap().quality(time_s()) {
        link_quality.set(quality);
    }
}

#[no_mangle]
extern "C" fn clear_screen() {
    fc_osd.set(NO_CELLS);
}

#[no_mangle]
extern "C" fn camera_video_snapshot() -> camera_video_t {
    let camera = CAMERA.load(Relaxed);
    camera_video_t { mode: camera & 0xff, is_43: (camera >> 8) as u8 }
}

#[test]
fn only_whole_seconds_count_however_long_the_goggles_are_on() {
    let mut link = Link { last: 0, received: 0, missed: 0, second: 0 };
    for second in [1, 2, 70_000, 70_001] {
        (1..=8).for_each(|number| link.count(number));
        assert_eq!(link.quality(second), Some(8));
        assert_eq!(link.quality(second), None);
    }
}
