//! The characters of the flight controller's overlay. They are in one picture,
//! with 32 rows of 16 characters. The firmware of the flight controller has its own
//! set, and the pilot can put others on the card.

use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering::Relaxed};
use std::sync::OnceLock;

use crate::ffi::{self, lv_font_t, lv_img_dsc_t};
use crate::log::{error, info};

const ROWS: usize = ffi::OSD_VNUM as usize;
const COLUMNS: usize = ffi::OSD_HNUM as usize;
pub const COUNT: usize = ROWS * COLUMNS;
/// Of one character, for 720 and for 1080 lines.
pub const SIZES: [(usize, usize); 2] = [
    (ffi::OSD_WIDTH_HD as usize, ffi::OSD_HEIGHT_HD as usize),
    (ffi::OSD_WIDTH_FHD as usize, ffi::OSD_HEIGHT_FHD as usize),
];

/// The pixels of all characters, one character after the other. LVGL can draw them
/// while another thread loads a new set. Then one picture is a mix of both.
static SMALL: [AtomicU32; COUNT * SIZES[0].0 * SIZES[0].1] = [const { AtomicU32::new(0) }; _];
static LARGE: [AtomicU32; COUNT * SIZES[1].0 * SIZES[1].1] = [const { AtomicU32::new(0) }; _];

/// The flight controllers whose texts have a font of their own.
static KIND: AtomicU8 = AtomicU8::new(OTHER);
const OTHER: u8 = 0;
const STANDARD: u8 = 1;
const QUIC: u8 = 2;

extern "C" {
    static conthrax_26: lv_font_t;
    static robotomono_26: lv_font_t;
}

/// The font for the goggles' own texts.
pub fn for_labels() -> &'static lv_font_t {
    // SAFETY: tables that nobody changes.
    unsafe {
        match KIND.load(Relaxed) {
            STANDARD => &conthrax_26,
            QUIC => &robotomono_26,
            _ => &ffi::lv_font_montserrat_26,
        }
    }
}

/// How far AM or PM is from the start of the time.
pub fn clock_format_offset(large: bool) -> i32 {
    let offsets = match KIND.load(Relaxed) {
        STANDARD => [150, 100],
        QUIC => [140, 90],
        _ => [124, 74],
    };
    offsets[usize::from(large)]
}

/// The picture of a character.
pub fn glyph(large: bool, character: u16) -> Option<&'static lv_img_dsc_t> {
    struct Glyphs([Vec<lv_img_dsc_t>; 2]);
    // SAFETY: they point to static memory and never change.
    unsafe impl Send for Glyphs {}
    unsafe impl Sync for Glyphs {}
    static GLYPHS: OnceLock<Glyphs> = OnceLock::new();
    let glyphs = GLYPHS.get_or_init(|| {
        Glyphs([false, true].map(|large| {
            let (width, height) = SIZES[usize::from(large)];
            let describe = |pixels: &'static [AtomicU32]| {
                let mut glyph = lv_img_dsc_t {
                    data_size: size_of_val(pixels) as u32,
                    data: pixels.as_ptr().cast(),
                    ..Default::default()
                };
                glyph.header.set_cf(ffi::LV_IMG_CF_TRUE_COLOR as _);
                glyph.header.set_w(width as _);
                glyph.header.set_h(height as _);
                glyph
            };
            pixels(large).chunks_exact(width * height).map(describe).collect()
        }))
    });
    glyphs.0[usize::from(large)].get(usize::from(character))
}

fn pixels(large: bool) -> &'static [AtomicU32] {
    if large {
        &LARGE
    } else {
        &SMALL
    }
}

/// Take the characters out of the picture. `None` if it is too small.
fn cut(file: &[u8], large: bool) -> Option<()> {
    const HEADER: usize = 54;
    let number = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    let (width, height) = SIZES[usize::from(large)];
    // Some have lines between the characters and around them.
    let gap = if number(18)? == COLUMNS * width { 0 } else { 6 };
    let line = (((width + gap) * COLUMNS + gap) * 3).next_multiple_of(4);
    let picture = file.get(HEADER.checked_add(number(46)?)?..)?;
    // The last line of the picture comes first.
    let start = |row: usize, column: usize, y: usize| {
        ((ROWS - row) * gap + (ROWS - 1 - row) * height + height - 1 - y) * line
            + ((column + 1) * gap + column * width) * 3
    };
    if picture.len() < start(0, COLUMNS - 1, 0) + width * 3 {
        return None;
    }
    for (index, glyph) in pixels(large).chunks_exact(width * height).enumerate() {
        for (y, row) in glyph.chunks_exact(width).enumerate() {
            let start = start(index / COLUMNS, index % COLUMNS, y);
            for (pixel, bgr) in row.iter().zip(picture[start..].chunks_exact(3)) {
                pixel.store(u32::from_le_bytes([bgr[0], bgr[1], bgr[2], 0xff]), Relaxed);
            }
        }
    }
    Some(())
}

#[no_mangle]
pub extern "C" fn load_fc_osd_font(large: u8) {
    // SAFETY: a table of 5 bytes.
    let variant = unsafe { ffi::fc_variant }.map(|c| c as u8);
    let [card, app] = super::roots();
    let variant = CStr::from_bytes_until_nul(&variant).unwrap_or_default();
    KIND.store(
        match variant.to_bytes() {
            b"ARDU" | b"BTFL" | b"EMUF" | b"INAV" => STANDARD,
            b"QUIC" => QUIC,
            _ => OTHER,
        },
        Relaxed,
    );
    let large = large != 0;
    let file = |root: &Path, variant: &str| -> PathBuf {
        root.join(format!("resource/OSD/FC/{variant}{}_000.bmp", if large { "_FHD" } else { "" }))
    };
    let variant = variant.to_string_lossy();
    for file in [file(&card, &variant), file(&app, &variant), file(&app, "BTFL")] {
        info!("load_fc_osd_font_bmp: {}...", file.display());
        if std::fs::read(&file).ok().and_then(|file| cut(&file, large)).is_some() {
            info!(" success!");
            return;
        }
        error!(" failed!");
    }
}

#[test]
fn a_picture_that_is_cut_off_is_refused() {
    let mut file = std::fs::read("../../mkapp/app/resource/OSD/FC/BTFL_000.bmp").unwrap();
    assert!(cut(&file, false).is_some());
    let brightest = pixels(false)[usize::from(b'A') * 24 * 36..][..24 * 36].iter().map(|p| p.load(Relaxed)).max();
    assert!(brightest > Some(0xff00_0000));
    file.truncate(24 * 16 * 3 * 36 * 32 + 53);
    assert!(cut(&file, false).is_none());
    file[46..50].fill(0xff); // Far too many colors.
    assert!(cut(&file, false).is_none() && cut(&file[..40], false).is_none() && cut(&[], true).is_none());
}
