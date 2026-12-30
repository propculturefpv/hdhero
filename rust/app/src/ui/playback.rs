//! The recordings on the SD card, newest first, except the marked ones, which
//! come last.

use std::ffi::{CStr, CString, OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

use super::look::{self, px};
use super::menu::{self, Page, RightButton};
use super::question::Question;
use super::widgets::{self, Rows};
use super::{app, clip_player};
use crate::ffi;
use crate::language::tr;
use crate::log::{debug, error, info};
use crate::lvgl::{Object, DIAL};
use crate::osd;
use crate::shared::Shared;
use crate::util::clip_files;

pub static PAGE: Page = Page {
    enter,
    leave,
    turn: |key| pb_key(key),
    click: |_| pb_key(ffi::DIAL_KEY_CLICK as _),
    hint: || "Hold dial: back. Right button: star. Hold it: delete",
    fact,
    summary: |_| {
        let free = super::status_bar::free_space();
        Some((tr("SD Card").to_owned(), free)).into_iter().filter(|(_, free)| !free.is_empty()).collect()
    },
    right_button: RightButton::Own(|is_short| {
        pb_key(if is_short { ffi::RIGHT_KEY_CLICK } else { ffi::RIGHT_KEY_PRESS } as _);
    }),
    ..Page::new("Playback", &ROWS, create)
};
static ROWS: Rows = Rows::new(0);

const COLUMNS: usize = 3;
/// On each page of the list.
const TILES: usize = 6;
const PADDING: i32 = px(10);
const TILE_SIZE: (i32, i32) = ((look::WIDTH - 2 * look::GAP) / COLUMNS as i32, px(390));
const PREVIEW: (usize, usize) = ((TILE_SIZE.0 - 2 * PADDING) as usize, px(292) as usize);

const MARK: &[u8] = b"hot_";
const MOST_CLIPS: usize = 999;
/// Longer names are too long for other parts of the app.
const NAME_SIZE: usize = 64;

#[derive(Clone, Copy)]
struct Tile {
    card: Object,
    preview: Object,
    star: Object,
    label: Object,
    /// Null until the page is made.
    pixels: *mut Pixels,
}
static TILE: Shared<[Tile; TILES]> = Shared::new(
    [Tile {
        card: Object::NONE,
        preview: Object::NONE,
        star: Object::NONE,
        label: Object::NONE,
        pixels: std::ptr::null_mut(),
    }; TILES],
);

/// The previews, as large as they are shown. LVGL would read a file again for each
/// part of it that it draws, and could not make it larger.
type Pixels = [ffi::lv_color_t; PREVIEW.0 * PREVIEW.1];
static IS_PLAYING: AtomicBool = AtomicBool::new(false);

struct Clip {
    file: OsString,
    /// Without what follows the last dot.
    name: OsString,
    has_star: bool,
}

struct Clips {
    /// In the order on the page.
    all: Vec<Clip>,
    current: usize,
}
static CLIPS: Mutex<Clips> = Mutex::new(Clips { all: Vec::new(), current: 0 });

pub fn clip_count() -> usize {
    CLIPS.lock().unwrap().all.len()
}

/// After formatting the card.
pub fn forget_clips() {
    *CLIPS.lock().unwrap() = Clips { all: Vec::new(), current: 0 };
}

/// The emulator takes any directory with the files of a card.
fn directory() -> PathBuf {
    if cfg!(feature = "emulator") {
        return std::env::var_os("HDZ_MEDIA_DIR").filter(|dir| !dir.is_empty()).unwrap_or("mock-sd/".into()).into();
    }
    "/mnt/extsd/DCIM/100HDZRO/".into()
}

/// Which one it is, of how many.
fn fact() -> String {
    let clips = CLIPS.lock().unwrap();
    match clips.all.len() {
        0 => String::new(),
        count => widgets::place(clips.current, count),
    }
}

fn create(menu: Object) -> Object {
    let (page, content) = widgets::page(menu, tr("Playback"));
    TILE.set(std::array::from_fn(|i| {
        let place = |place: usize, size: i32| place as i32 * (size + look::GAP);
        let at = (place(i % COLUMNS, TILE_SIZE.0), place(i / COLUMNS, TILE_SIZE.1));
        let card = widgets::card(content, at, TILE_SIZE);
        // As long as the page, so forever.
        let pixels = Box::leak(vec![ffi::lv_color_t { full: 0 }; PREVIEW.0 * PREVIEW.1].into_boxed_slice());
        let pixels: *mut Pixels = pixels.as_mut_ptr().cast();
        let preview = card.canvas(pixels, PREVIEW.0, PREVIEW.1);
        preview.set_position(PADDING, PADDING);
        let label = widgets::card_text(card, "", look::row_bold(), look::WHITE);
        label.set_long_mode(ffi::LV_LABEL_LONG_DOT);
        label.set_position(px(26), px(320));
        let star = widgets::star(card, px(30));
        let tile = Tile { card, preview, star, label, pixels };
        card.show(false);
        tile
    }));
    page
}

impl Tile {
    fn show(self, clip: &Clip) {
        let text = clip.name.to_string_lossy();
        // Room for the star after it.
        let most = TILE_SIZE.0 - px(26 + 26 + 46);
        let width = (crate::lvgl::text_width(&text, look::row_bold()) + 2).min(most);
        self.label.set_size(width, i32::from(look::row_bold().line_height));
        self.label.set_text(&*text);
        self.star.set_position(px(26 + 16) + width, px(320 + 2));
        self.star.show(clip.has_star);
        // SAFETY: LVGL's mutex is held, so nobody draws it now.
        load_preview(&preview_of(clip), unsafe { &mut *self.pixels });
        self.preview.repaint();
        self.card.show(true);
    }

    fn select(self, is_selected: bool) {
        self.card.set_state_of_all(DIAL, is_selected);
    }
}

/// Decode the picture, and make it as large as the preview. What is too high for
/// that is cut off above and below.
fn load_preview(file: &CStr, pixels: &mut Pixels) {
    let black = look::BLACK;
    let mut small = Vec::new();
    let (mut width, mut height) = (0, 0);
    let mut decoder = ffi::lv_img_decoder_dsc_t::default();
    // SAFETY: LVGL's mutex is held. Each line has room for all pixels of it.
    unsafe {
        if ffi::lv_img_decoder_open(&mut decoder, file.as_ptr().cast(), black, 0) == ffi::LV_RES_OK as _ {
            (width, height) = (decoder.header.w() as usize, decoder.header.h() as usize);
            small = vec![black; width * height];
            if decoder.img_data.is_null() {
                for (y, line) in small.chunks_exact_mut(width.max(1)).enumerate() {
                    ffi::lv_img_decoder_read_line(&mut decoder, 0, y as _, width as _, line.as_mut_ptr().cast());
                }
            }
            ffi::lv_img_decoder_close(&mut decoder);
        }
    }
    let is_there = width > 1 && height > 1;
    if is_there {
        enlarge(&small, (width, height), pixels);
    } else {
        pixels.fill(black);
    }
}

/// Between four pixels, in 256 steps.
fn enlarge(from: &[ffi::lv_color_t], (width, height): (usize, usize), to: &mut Pixels) {
    // The same for both directions, so that nothing gets wider.
    let scale = (PREVIEW.0 as f32 / width as f32).max(PREVIEW.1 as f32 / height as f32);
    let places = |count: usize, size: usize| -> Vec<(usize, u32)> {
        let start = (size as f32 - count as f32 / scale) / 2.0;
        let place = |i| {
            let place = (start + (i as f32 + 0.5) / scale - 0.5).clamp(0.0, (size - 1) as f32 - 0.001);
            (place as usize, (place.fract() * 256.0) as u32)
        };
        (0..count).map(place).collect()
    };
    let columns = places(PREVIEW.0, width);
    for (line, (y, down)) in to.chunks_exact_mut(PREVIEW.0).zip(places(PREVIEW.1, height)) {
        let (above, below) = (&from[y * width..][..width], &from[(y + 1) * width..][..width]);
        for (pixel, &(x, right)) in line.iter_mut().zip(&columns) {
            let mut full = 0;
            for shift in [0, 8, 16] {
                // SAFETY: a number, whatever it is.
                let part = |pixel: ffi::lv_color_t| unsafe { pixel.full } >> shift & 0xff;
                let mix = |line: &[ffi::lv_color_t]| part(line[x]) * (256 - right) + part(line[x + 1]) * right;
                full |= (mix(above) * (256 - down) + mix(below) * down) >> 16 << shift;
            }
            pixel.full = full | 0xff00_0000;
        }
    }
}

#[test]
fn enlarged_pictures_keep_their_colors() {
    let color = |full| ffi::lv_color_t { full };
    let mut to = vec![color(0); PREVIEW.0 * PREVIEW.1];
    let to: &mut Pixels = to.as_mut_slice().try_into().unwrap();
    enlarge(&[color(0xff12_3456); 32 * 18], (32, 18), to);
    // SAFETY, for all: numbers.
    assert!(to.iter().all(|pixel| unsafe { pixel.full } == 0xff12_3456));
    // Left is black and right is white.
    let half: Vec<_> = (0..32 * 18).map(|i| color(if i % 32 < 16 { 0xff00_0000 } else { 0xffff_ffff })).collect();
    enlarge(&half, (32, 18), to);
    let line = &to[PREVIEW.0 * 5..][..PREVIEW.0];
    assert_eq!(unsafe { (line[0].full, line[PREVIEW.0 - 1].full) }, (0xff00_0000, 0xffff_ffff));
}

/// `find_clips` has copied them to the memory, as LVGL reads them often.
fn preview_of(clip: &Clip) -> CString {
    let file = [b"/tmp/", clip.name.as_bytes(), b".jpg"].concat();
    if Path::new(OsStr::from_bytes(&file)).exists() {
        CString::new([b"A:", file.as_slice()].concat()).unwrap_or_default()
    } else {
        osd::picture("videoicon.jpg", false)
    }
}

/// Read the directory again, and go to this clip, or to the last one.
fn find_clips(current: usize) {
    let directory = directory();
    let Ok(entries) = std::fs::read_dir(&directory) else {
        forget_clips();
        return;
    };
    let mut files: Vec<OsString> = entries.flatten().map(|entry| entry.file_name()).collect();
    files.sort_unstable_by_key(|file| (!file.as_bytes().starts_with(MARK), file.clone()));

    let mut all = Vec::new();
    for file in files {
        let bytes = file.as_bytes();
        let Some(dot) = bytes.iter().rposition(|&byte| byte == b'.') else { continue };
        let is_video = [&b"ts"[..], b"mp4"].iter().any(|kind| bytes[dot + 1..].eq_ignore_ascii_case(kind));
        if bytes[0] == b'.' || !is_video {
            continue;
        }
        let path = directory.join(&file);
        let megabytes = path.metadata().map_or(0, |data| data.len() >> 20);
        if megabytes < 5 {
            continue;
        }
        let shown = file.to_string_lossy();
        if all.len() >= MOST_CLIPS {
            info!("max video file cnt reached {MOST_CLIPS},skipped");
            continue;
        }
        if bytes.len() >= NAME_SIZE {
            info!("{shown} skipped, the name is too long");
            continue;
        }
        info!("{}: {shown}-{megabytes}MB", all.len());
        let name = OsString::from_vec(bytes[..dot].to_vec());
        let has_star = Path::new(&with_suffix(&path, ".star.txt")).exists();
        all.push(Clip { file, name, has_star });
    }
    all.reverse();
    let current = current.min(all.len().saturating_sub(1));
    *CLIPS.lock().unwrap() = Clips { all, current };
    app::execute(&format!("cp {}*.jpg /tmp", directory.display()));
}

pub fn with_suffix(path: &Path, suffix: &str) -> OsString {
    let mut path = path.as_os_str().to_owned();
    path.push(suffix);
    path
}

fn show_clips() {
    let clips = CLIPS.lock().unwrap();
    let first = clips.current / TILES * TILES;
    for (i, tile) in TILE.get().into_iter().enumerate() {
        match clips.all.get(first + i) {
            Some(clip) => {
                tile.show(clip);
                tile.select(first + i == clips.current);
            }
            None => tile.card.show(false),
        }
    }
}

/// Go forward or back, and from one end to the other.
fn step(forward: bool) {
    let (before, now) = {
        let mut clips = CLIPS.lock().unwrap();
        let count = clips.all.len();
        let before = clips.current;
        clips.current = (before + if forward { 1 } else { count - 1 }) % count;
        (before, clips.current)
    };
    if before / TILES != now / TILES {
        show_clips();
    } else if before != now {
        TILE.get()[now % TILES].select(true);
        TILE.get()[before % TILES].select(false);
    }
}

fn enter() {
    find_clips(0);
    show_clips();
    if clip_count() == 0 {
        app::leave_page();
    }
}

fn leave() {
    forget_clips();
    show_clips();
}

fn ask() {
    let Some((_, file, _)) = current() else { return };
    menu::ask(
        &PAGE,
        Question {
            title: format!("{}?", tr("Delete recording")),
            facts: vec![(tr("File").to_owned(), file.to_string_lossy().into_owned(), look::WHITE)],
            text: String::new(),
            yes: Some((tr("Delete").to_owned(), delete_current)),
        },
    );
}

/// Which clip is selected, with the names of its file.
fn current() -> Option<(usize, OsString, OsString)> {
    let clips = CLIPS.lock().unwrap();
    let clip = clips.all.get(clips.current)?;
    Some((clips.current, clip.file.clone(), clip.name.clone()))
}

fn mark_current() {
    let Some((index, file, name)) = current() else { return };
    if file.as_bytes().starts_with(MARK) {
        return;
    }
    let marked = OsString::from_vec([MARK, name.as_bytes()].concat());
    if marked.len() >= NAME_SIZE || !clip_files::rename(&directory(), &name, &marked) {
        error!("could not mark {}", file.to_string_lossy());
    }
    find_clips(index);
    show_clips();
}

fn delete_current() {
    let Some((index, _, name)) = current() else { return };
    if !clip_files::delete(&directory(), &name) {
        error!("delete_video_file failed.");
        return;
    }
    find_clips(index);
    // SAFETY: any thread may call it.
    unsafe { ffi::sdcard_update_free_size() };
    show_clips();
    debug!("delete_video_file successful.");
}

/// The radio can change the source while a clip plays. It would cover the video, and
/// after that the menu.
pub fn stop() {
    if IS_PLAYING.swap(false, Relaxed) {
        clip_player::close();
    }
}

/// A key while this page is open or a clip plays.
#[no_mangle]
extern "C" fn pb_key(key: u8) {
    if IS_PLAYING.load(Relaxed) {
        if clip_player::key(key) {
            IS_PLAYING.store(false, Relaxed);
            app::select_row();
        }
        return;
    }
    if clip_count() == 0 {
        return;
    }
    match u32::from(key) {
        ffi::DIAL_KEY_CLICK => {
            if let Some((_, file, _)) = current() {
                clip_player::open(&directory().join(file));
                IS_PLAYING.store(true, Relaxed);
                app::go_to(ffi::APP_STATE_PLAYBACK);
            }
        }
        ffi::DIAL_KEY_PRESS => leave(),
        ffi::DIAL_KEY_UP => step(true),
        ffi::DIAL_KEY_DOWN => step(false),
        ffi::RIGHT_KEY_CLICK => mark_current(),
        ffi::RIGHT_KEY_PRESS => ask(),
        _ => {}
    }
}
