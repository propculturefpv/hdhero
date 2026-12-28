//! The recordings on the SD card, newest first, except the marked ones, which
//! come last.

use std::ffi::{CString, OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

use super::menu::Page;
use super::widgets::{self, Rows};
use super::{app, clip_player, look, style};
use crate::ffi;
use crate::language::tr;
use crate::log::{debug, error, info};
use crate::lvgl::{Object, MAIN};
use crate::osd;
use crate::shared::Shared;
use crate::util::clip_files;

pub static PAGE: Page = Page {
    enter,
    leave,
    turn: |key| pb_key(key),
    click: |_| pb_key(ffi::DIAL_KEY_CLICK as _),
    right_button: |is_short| pb_key(if is_short { ffi::RIGHT_KEY_CLICK } else { ffi::RIGHT_KEY_PRESS } as _),
    ..Page::new("Playback", &ROWS, create)
};
static ROWS: Rows = Rows::new(0);

const COLUMNS: usize = 3;
/// On each page of the list.
const TILES: usize = 9;
const PREVIEW: (i32, i32) = if look::IS_SMALL { (200, 120) } else { (320, 180) };
const GAP: (i32, i32) = (30, 50);

const MARK: &[u8] = b"hot_";
const MOST_CLIPS: usize = 999;
/// Longer names are too long for other parts of the app.
const NAME_SIZE: usize = 64;

extern "C" {
    static img_star: ffi::lv_img_dsc_t;
    static img_arrow1: ffi::lv_img_dsc_t;
}

#[derive(Clone, Copy)]
struct Tile {
    preview: Object,
    arrow: Object,
    star: Object,
    label: Object,
}
static TILE: Shared<[Tile; TILES]> =
    Shared::new([Tile { preview: Object::NONE, arrow: Object::NONE, star: Object::NONE, label: Object::NONE }; TILES]);
/// Asks before it deletes.
static QUESTION: Shared<Object> = Shared::new(Object::NONE);
static IS_ASKING: AtomicBool = AtomicBool::new(false);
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

fn place(tile: usize) -> (i32, i32) {
    ((tile % COLUMNS) as i32 * (PREVIEW.0 + GAP.0), (tile / COLUMNS) as i32 * (PREVIEW.1 + GAP.1))
}

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Playback"));
    if look::IS_SMALL {
        section.set_padding_top(68);
    }
    let content = section.panel();
    content.set_size(look::PAGE.0, look::PAGE.1);
    content.never_scroll();
    content.add_style(&style::CONTENT, MAIN);
    if !look::IS_SMALL {
        // Else the third column would not fit.
        content.move_x(-GAP.0);
    }

    TILE.set(std::array::from_fn(|i| {
        let (x, y) = place(i);
        let preview = content.image();
        preview.set_size(PREVIEW.0, PREVIEW.1);
        preview.add_style(&style::NO_FRAME, MAIN);
        preview.set_position(x + GAP.0 / 2, y);
        let arrow = content.image();
        let star = content.image();
        // SAFETY: never written to.
        unsafe {
            arrow.set_image(&img_arrow1);
            star.set_image(&img_star);
        }
        star.set_position(x + 5, y);
        let label = content.label();
        label.set_font(look::text_font());
        label.set_text_color(look::TEXT);
        label.set_long_mode(ffi::LV_LABEL_LONG_SCROLL_CIRCULAR);
        label.align_text(ffi::LV_TEXT_ALIGN_CENTER);
        // About right until the text is known.
        arrow.set_position(x + PREVIEW.0 / 4 - 10, y + PREVIEW.1 + 10);
        label.set_position(x + PREVIEW.0 / 4 + GAP.0, y + PREVIEW.1 + 10);
        let tile = Tile { preview, arrow, star, label };
        tile.hide();
        tile
    }));

    let help = content.label();
    let (exit, delete) = (tr("Long press the Enter button to exit"), tr("Long press the Func button to delete"));
    help.set_text(&format!("*{exit}\n**{delete}"));
    help.set_font(look::note_font());
    help.align_text(ffi::LV_TEXT_ALIGN_LEFT);
    help.set_text_color(look::TEXT);
    help.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
    help.set_position(10, 700);
    let question = widgets::message_box("Status", "None");
    question.show(false);
    QUESTION.set(question);
    page
}

impl Tile {
    fn hide(self) {
        for part in [self.preview, self.label, self.arrow, self.star] {
            part.show(false);
        }
    }

    fn show(self, tile: usize, clip: &Clip) {
        let text = CString::new(clip.name.as_bytes()).unwrap_or_default();
        self.label.set_text(&text);
        self.label.show(true);
        // Without two characters, it ends up in the middle of the preview, which
        // is a little to the right.
        let measured = clip.name.len().saturating_sub(2) as u32;
        // SAFETY: the text is longer than that.
        let width = unsafe { ffi::lv_txt_get_width(text.as_ptr(), measured, &ffi::lv_font_montserrat_26, 0, 0) };
        let (x, y) = place(tile);
        let x = x + (PREVIEW.0 - i32::from(width)) / 2;
        let y = y + PREVIEW.1 + 10;
        self.label.set_position(x, y);
        self.arrow.set_position(x - self.arrow.width() - 5, y);
        self.preview.set_image_file(&preview_of(clip));
        self.star.show(clip.has_star);
        self.preview.show(true);
    }

    fn select(self, is_selected: bool) {
        let (old, new) =
            if is_selected { (&style::NO_FRAME, &style::FRAME) } else { (&style::FRAME, &style::NO_FRAME) };
        self.preview.remove_style(old, MAIN);
        self.preview.add_style(new, MAIN);
        self.arrow.show(is_selected);
    }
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
                tile.show(i, clip);
                tile.select(first + i == clips.current);
            }
            None => tile.hide(),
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
    close_question();
    forget_clips();
    show_clips();
}

fn ask() {
    let question = QUESTION.get();
    IS_ASKING.store(true, Relaxed);
    question.message_title().set_text("Are you sure you want to DELETE the file");
    let how = "Click center of dial to continue.\nClick function(right button) or scroll to exit.";
    question.message_text().set_text(how);
    question.show(true);
}

fn close_question() {
    QUESTION.get().show(false);
    IS_ASKING.store(false, Relaxed);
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
    let is_asking = IS_ASKING.load(Relaxed);
    match u32::from(key) {
        ffi::DIAL_KEY_CLICK if is_asking => {
            delete_current();
            close_question();
        }
        ffi::DIAL_KEY_CLICK => {
            if let Some((_, file, _)) = current() {
                clip_player::open(&directory().join(file));
                IS_PLAYING.store(true, Relaxed);
                app::go_to(ffi::APP_STATE_PLAYBACK);
            }
        }
        ffi::DIAL_KEY_PRESS => leave(),
        ffi::DIAL_KEY_UP | ffi::DIAL_KEY_DOWN | ffi::RIGHT_KEY_CLICK | ffi::RIGHT_KEY_PRESS if is_asking => {
            close_question();
        }
        ffi::DIAL_KEY_UP => step(true),
        ffi::DIAL_KEY_DOWN => step(false),
        ffi::RIGHT_KEY_CLICK => mark_current(),
        ffi::RIGHT_KEY_PRESS => ask(),
        _ => {}
    }
}
