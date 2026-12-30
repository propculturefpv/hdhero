//! The menu: a list of pages with a summary of the selected one, or a page.

use std::cmp::Reverse;
use std::ffi::{c_char, c_int, CStr};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use super::look::{self, px};
use super::widgets::{self, Rows, Summary};
#[cfg(not(feature = "goggle"))]
use super::{analog_rssi, spectrum};
use super::{
    app, audio, clock, elrs, fans, focus_chart, head_tracker, image_settings, input, keyboard, osd, playback, power,
    question, record, scan_now, sleep, source, startup_scan, storage, style, version, wifi,
};
use crate::ffi::{self, progress_bar_t};
use crate::language::tr;
use crate::log::info;
use crate::lvgl::{text_width, Object, MAIN};
use crate::shared::Shared;
use crate::util::time_ms;

/// What the menu needs to know of a page. All functions run with LVGL's mutex.
pub struct Page {
    /// In the list.
    pub name: &'static str,
    /// None of them if the page has nothing to select.
    pub rows: &'static Rows,
    /// Makes the page, a child of the menu, with `widgets::page`.
    pub create: fn(menu: Object) -> Object,
    /// Next to the title: how to go back, and what else the buttons do. Empty while
    /// nothing can be done.
    pub hint: fn() -> &'static str,
    /// At the right end of the title. Often called.
    pub fact: fn() -> String,
    /// In front of it. Empty for most.
    pub fact_name: &'static str,
    /// What the list shows of the page, up to five settings.
    pub summary: fn(&'static Rows) -> Summary,
    /// And under them, or instead of them.
    pub about: fn() -> String,
    pub enter: fn(),
    /// Once for each `enter`, whichever way the pilot goes.
    pub leave: fn(),
    /// The menu is shown again, with this page selected. If the pilot was still on
    /// the page, `None` is the same as `leave`.
    pub reopened: Option<fn()>,
    /// About every 5 ms, also while the page is not shown.
    pub update: fn(milliseconds: u32),
    /// The dial was turned, `DIAL_KEY_UP` or `DIAL_KEY_DOWN`. Another row is
    /// marked already.
    pub turn: fn(key: u8),
    /// The dial was pressed, with this row marked.
    pub click: fn(row: usize),
    pub right_button: RightButton,
    /// The dial was held. True: the page has dealt with it, so stay there.
    pub back: fn() -> bool,
    pub start_up: Option<StartUp>,
}

/// What it does on a page.
#[derive(Clone, Copy)]
pub enum RightButton {
    /// A short click is the same as holding the dial.
    Back,
    Own(fn(is_short: bool)),
}

/// What a page wants to do once after the start. One page after the other.
#[derive(Clone, Copy)]
pub struct StartUp {
    /// The lowest first.
    pub order: i32,
    /// It calls `done` from any thread, now or later.
    pub run: fn(done: extern "C" fn()),
}

impl Page {
    pub const fn new(name: &'static str, rows: &'static Rows, create: fn(Object) -> Object) -> Self {
        Self {
            name,
            rows,
            create,
            hint: || "Right button: back",
            fact: String::new,
            fact_name: "",
            summary: Rows::summary,
            about: String::new,
            enter: || (),
            leave: || (),
            reopened: None,
            update: |_| (),
            turn: |_| (),
            click: |_| (),
            right_button: RightButton::Back,
            back: || false,
            start_up: None,
        }
    }
}

struct Entry {
    page: &'static Page,
    /// What `create` has made.
    content: Object,
}

struct Menu {
    /// Everything. The video is behind it.
    root: Object,
    entries: Vec<Entry>,
    /// The list of pages, and the right half of it.
    list: Object,
    summary: Object,
    /// Behind the bar that is there while the app waits for the video.
    progress: Object,
}

static MENU: OnceLock<Menu> = OnceLock::new();
/// What the pages still want to do after the start, the next one last.
static TO_START: Mutex<Vec<StartUp>> = Mutex::new(Vec::new());
static IS_STARTING_ONE: AtomicBool = AtomicBool::new(false);

/// The page that is selected, and whether the pilot is on it.
static SELECTED: AtomicUsize = AtomicUsize::new(0);
static IS_OPEN: AtomicBool = AtomicBool::new(false);
/// The names of the pages.
static NAMES: Rows = Rows::new(0);
/// What the summary shows.
static SHOWN: Mutex<(usize, Summary, String)> = Mutex::new((usize::MAX, Vec::new(), String::new()));

const NAMES_WIDTH: i32 = px(640);
const SUMMARY_X: i32 = NAMES_WIDTH + px(48);

/// The rest of the app sets `start` when it waits for the video, and clears it when the
/// video is there. The menu makes room for the bar meanwhile.
#[export_name = "progress_bar"]
static PROGRESS: Shared<progress_bar_t> =
    Shared::new(progress_bar_t { bar: std::ptr::null_mut(), start: 0, val: 0, step: 0 });

/// In the order of the list.
fn pages() -> Vec<&'static Page> {
    // SAFETY: a plain value.
    let has_all_features = unsafe { ffi::g_setting.has_all_features };
    let mut pages = vec![
        &scan_now::PAGE,
        &source::PAGE,
        &image_settings::PAGE,
        &osd::PAGE,
        &power::PAGE,
        &fans::PAGE,
        &record::PAGE,
        &audio::PAGE,
        &startup_scan::PAGE,
    ];
    if has_all_features {
        pages.extend([&elrs::PAGE, &wifi::PAGE]);
    }
    pages.extend([
        &head_tracker::PAGE,
        &playback::PAGE,
        &storage::PAGE,
        &version::PAGE,
        &focus_chart::PAGE,
        &clock::PAGE,
        &input::PAGE,
    ]);
    #[cfg(not(feature = "goggle"))]
    pages.extend([&analog_rssi::PAGE, &spectrum::PAGE]);
    pages.push(&sleep::PAGE);
    pages
}

impl Menu {
    fn new() -> Self {
        let root = Object::screen().area();
        root.set_size(look::SCREEN.0, look::SCREEN.1);
        root.set_background(look::BLACK);
        root.set_background_opacity(255);

        let entries: Vec<_> = pages()
            .into_iter()
            .map(|page| {
                let content = (page.create)(root);
                page.rows.lay_out();
                content.show(false);
                Entry { page, content }
            })
            .collect();

        let (list, content) = widgets::page(root, tr("Menu"));
        widgets::set_hint(list, Some(tr("Hold dial: video")));
        NAMES.create_names(content, NAMES_WIDTH, entries.iter().map(|entry| tr(entry.page.name)));
        NAMES.mark(Some(0));
        let summary = content.area();
        summary.set_position(SUMMARY_X, 0);
        summary.set_size(look::WIDTH - SUMMARY_X, look::CONTENT_HEIGHT);
        summary.add_style(&style::CARD, MAIN);

        let progress = Object::screen().area();
        progress.set_size(look::SCREEN.0, look::SCREEN.1);
        progress.set_background(look::BLACK);
        progress.set_background_opacity(255);
        progress.show(false);
        Self { root, entries, list, summary, progress }
    }

    fn selected(&self) -> &Entry {
        &self.entries[SELECTED.load(Relaxed)]
    }

    /// The page, or the list.
    fn open(&self, is_open: bool) {
        IS_OPEN.store(is_open, Relaxed);
        question::close();
        for entry in &self.entries {
            entry.content.show(false);
        }
        self.selected().content.show(is_open);
        self.list.show(!is_open);
        self.show_frame();
    }

    /// What can change at any time: the hint, the fact and the summary.
    fn show_frame(&self) {
        let index = SELECTED.load(Relaxed);
        let Entry { page, content, .. } = self.selected();
        if IS_OPEN.load(Relaxed) {
            // SAFETY: plain values.
            let is_busy =
                app::state() == ffi::APP_STATE_USER_INPUT_DISABLED || unsafe { (&raw const ffi::g_scanning).read() };
            let hint = if page.rows.is_stepping() { "Press: keep. Hold dial: cancel" } else { (page.hint)() };
            widgets::set_hint(*content, Some(tr(hint)).filter(|_| !is_busy));
            let fact = (page.fact)();
            let rows = page.rows;
            let place = || widgets::place(rows.current(), rows.count());
            widgets::set_fact(*content, &if fact.is_empty() && rows.is_long() { place() } else { fact });
            if !page.fact_name.is_empty() {
                widgets::set_fact_name(*content, tr(page.fact_name));
            }
        } else {
            widgets::set_fact(self.list, &widgets::place(index, self.entries.len()));
            let mut summary = (page.summary)(page.rows);
            summary.truncate(5);
            let now = (index, summary, (page.about)());
            let mut shown = SHOWN.lock().unwrap();
            if *shown != now {
                self.show_summary(tr(page.name), &now.1, &now.2);
                *shown = now;
            }
        }
    }

    fn show_summary(&self, name: &str, settings: &[(String, String)], about: &str) {
        const PADDING: i32 = px(64);
        const INNER: i32 = look::WIDTH - SUMMARY_X - 2 * PADDING;
        const LAST_Y: i32 = look::CONTENT_HEIGHT - px(100);
        let panel = self.summary;
        panel.delete_children();
        let wrapped = |what: &str, font, color, y| {
            let label = widgets::text(panel, what, font, color);
            label.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
            label.set_width(INNER);
            label.set_position(PADDING, y);
            y + label.height_now()
        };
        let mut y = wrapped(name, look::heading(), look::WHITE, px(54)) + px(44);
        for (name, value) in settings {
            // Next to each other, or below each other if they are too long for that.
            let widths = (text_width(name, look::row()), text_width(value, look::row_bold()));
            let is_long = widths.0 + widths.1 + px(36) > INNER;
            if y + px(if is_long { 92 } else { 42 }) > LAST_Y {
                break;
            }
            widgets::text(panel, name, look::row(), look::LIGHT).set_position(PADDING, y);
            y += if is_long { px(46) } else { 0 };
            let x = PADDING + (INNER - widths.1).max(0);
            widgets::text(panel, value, look::row_bold(), look::WHITE).set_position(x, y);
            y += px(82);
        }
        if !about.is_empty() {
            let font = if settings.is_empty() { look::row() } else { look::small() };
            wrapped(about, font, look::LIGHT, y);
        }
        let how = widgets::text(panel, tr("Press the dial to open"), look::row(), look::LIGHT);
        how.align(ffi::LV_ALIGN_BOTTOM_LEFT as _, PADDING, -px(54));
    }
}

impl Entry {
    /// The next time, it starts with the first row again.
    fn unmark_rows(&self) {
        let rows = self.page.rows;
        if rows.count() > 0 {
            rows.set_current(0);
            rows.mark(None);
        }
    }

    /// `leave`, if the pilot is still on the page.
    fn leave(&self) {
        if IS_OPEN.swap(false, Relaxed) {
            count_leave();
            (self.page.leave)();
        }
    }
}

fn count_leave() {
    ENTERED.fetch_sub(1, Relaxed);
    LEFT.fetch_add(1, Relaxed);
}

/// The page that the pilot is on.
fn shown() -> Option<(&'static Menu, &'static Entry)> {
    let menu = MENU.get()?;
    IS_OPEN.load(Relaxed).then(|| (menu, menu.selected()))
}

/// For what is in front of a page, such as a question.
pub fn root() -> Object {
    MENU.get().map_or(Object::NONE, |menu| menu.root)
}

/// Ask before something serious, or tell something, while the pilot is on the page.
pub fn ask(page: &'static Page, question: question::Question) {
    if let Some((menu, entry)) = shown().filter(|(_, entry)| std::ptr::eq(entry.page, page)) {
        entry.page.rows.mark(None);
        question::ask(menu.root, question);
    }
}

/// Before something that takes long: the hint and the fact as they are now.
pub fn show_frame() {
    if let Some(menu) = MENU.get() {
        menu.show_frame();
    }
}

/// After the end of a question.
fn return_to_rows(entry: &Entry) {
    if entry.page.rows.count() > 0 {
        entry.page.rows.mark_current();
    }
}

/// Make the menu with all its pages.
#[no_mangle]
extern "C" fn main_menu_init() {
    let menu = MENU.get_or_init(Menu::new);
    menu.show_frame();

    let mut to_start: Vec<_> = menu.entries.iter().filter_map(|entry| entry.page.start_up).collect();
    to_start.sort_by_key(|start_up| Reverse(start_up.order));
    *TO_START.lock().unwrap() = to_start;

    let bar = widgets::progress_bar(menu.progress, (px(640), px(24)));
    bar.center(0, 0);
    PROGRESS.update(|progress| {
        progress.bar = bar.as_ptr();
        progress.start = 0;
        progress.val = 0;
    });
    keyboard::create();
}

/// The main loop calls it all the time.
#[no_mangle]
extern "C" fn main_menu_update() {
    static LAST: AtomicU32 = AtomicU32::new(0);
    static LAST_FRAME: AtomicU32 = AtomicU32::new(0);
    // SAFETY: the caller has LVGL's mutex.
    unsafe { ffi::fw_notice_tick() };
    let now = time_ms();
    let passed = now.wrapping_sub(LAST.swap(now, Relaxed));
    let Some(menu) = MENU.get() else { return };
    for entry in &menu.entries {
        (entry.page.update)(passed);
    }
    if now.wrapping_sub(LAST_FRAME.load(Relaxed)) >= 100 && menu.root.is_shown() {
        LAST_FRAME.store(now, Relaxed);
        menu.show_frame();
    }

    extern "C" fn done() {
        IS_STARTING_ONE.store(false, Relaxed);
    }
    if !IS_STARTING_ONE.swap(true, Relaxed) {
        let next = TO_START.lock().unwrap().pop();
        if let Some(start_up) = next {
            (start_up.run)(done);
        }
    }
}

#[no_mangle]
extern "C" fn main_menu_is_shown() -> bool {
    MENU.get().is_some_and(|menu| menu.root.is_shown())
}

#[no_mangle]
extern "C" fn main_menu_show(is_shown: bool) {
    let Some(menu) = MENU.get() else { return };
    playback::stop();
    if is_shown {
        info!("menu_reinit");
        let entry = menu.selected();
        match entry.page.reopened {
            Some(reopened) => {
                if IS_OPEN.swap(false, Relaxed) {
                    count_leave();
                }
                reopened();
            }
            None => {
                // The caller has set the state for the menu already, and `leave` can
                // set the one of a page.
                let state = app::state();
                entry.leave();
                app::go_to(state);
            }
        }
        menu.open(false);
        entry.unmark_rows();
    }
    menu.root.show(is_shown);
}

/// The dial was turned while the pilot is in the list.
#[no_mangle]
extern "C" fn menu_nav(key: u8) {
    let Some(menu) = MENU.get() else { return };
    let count = menu.entries.len();
    let step = match u32::from(key) {
        ffi::DIAL_KEY_DOWN => count - 1,
        ffi::DIAL_KEY_UP => 1,
        _ => 0,
    };
    let selected = (SELECTED.load(Relaxed) + step) % count;
    SELECTED.store(selected, Relaxed);
    // `test/emulator/walk_pages.py` waits for it.
    info!("menu_nav: key = {key},sel = {selected}");
    NAMES.set_current(selected);
    NAMES.mark_current();
    menu.show_frame();
}

/// From the list to the page.
#[no_mangle]
extern "C" fn submenu_enter() {
    let Some(menu) = MENU.get() else { return };
    // The scan at the start comes back to its page again and again.
    if !IS_OPEN.load(Relaxed) {
        ENTERED.fetch_add(1, Relaxed);
    }
    menu.open(true);
    let Page { rows, enter, .. } = menu.selected().page;
    if rows.count() > 0 {
        rows.set_current((0..rows.count()).find(|&row| rows.can_select(row)).unwrap_or(0));
        rows.mark_current();
    }
    enter();
    show_frame();
}

/// From the page to the list.
#[no_mangle]
extern "C" fn submenu_exit() {
    info!("submenu_exit");
    app::go_to(ffi::APP_STATE_MAINMENU);
    let Some((menu, entry)) = shown() else { return };
    entry.leave();
    menu.open(false);
    entry.unmark_rows();
}

/// As `submenu_exit`, unless the page has another use for it. Returns whether
/// it has.
#[no_mangle]
extern "C" fn submenu_back() -> bool {
    if let Some((_, entry)) = shown() {
        if question::close() {
            return_to_rows(entry);
            return true;
        }
        if (entry.page.back)() {
            return true;
        }
    }
    submenu_exit();
    false
}

/// The dial was turned on a page: go to the next row that can be selected.
#[no_mangle]
extern "C" fn submenu_roller(key: u8) {
    let Some((_, entry)) = shown() else { return };
    if question::is_open() {
        return question::turn();
    }
    let rows = entry.page.rows;
    if rows.count() > 0 {
        rows.turn(key);
        info!("submenu_roller {}, {}", rows.current(), rows.count() - 1);
        rows.mark_current();
    }
    (entry.page.turn)(key);
}

/// The dial was turned while a row is being changed.
#[no_mangle]
extern "C" fn submenu_roller_no_selection_change(key: u8) {
    let Some((_, entry)) = shown() else { return };
    (entry.page.turn)(key);
    entry.page.rows.mark_current();
}

/// The dial was pressed on a page.
#[no_mangle]
extern "C" fn submenu_click() {
    let Some((_, entry)) = shown() else { return };
    if question::is_open() {
        let run = question::answer();
        return_to_rows(entry);
        if let Some(run) = run {
            run();
        }
        return;
    }
    let rows = entry.page.rows;
    (entry.page.click)(rows.current());
    // The last row goes back.
    if rows.count() > 0 && app::state() != ffi::APP_STATE_WIFI && rows.current() == rows.count() - 1 {
        submenu_exit();
    }
    show_frame();
}

#[no_mangle]
extern "C" fn submenu_right_button(is_short: bool) {
    let Some((_, entry)) = shown() else { return };
    match entry.page.right_button {
        _ if question::is_open() => {
            question::close();
            return_to_rows(entry);
        }
        RightButton::Own(run) => run(is_short),
        RightButton::Back if is_short => {
            submenu_back();
        }
        RightButton::Back => {}
    }
}

/// How often a page was entered, minus how often its `leave` ran, for the tests.
static ENTERED: AtomicI32 = AtomicI32::new(0);
/// How often `leave` ran.
static LEFT: AtomicI32 = AtomicI32::new(0);

/// For the tests: that each page is left as often as it is entered, that the list is
/// back then, and which page is selected in it.
#[no_mangle]
extern "C" fn menu_pages_open() -> c_int {
    ENTERED.load(Relaxed)
}

#[no_mangle]
extern "C" fn menu_pages_left() -> c_int {
    LEFT.load(Relaxed)
}

#[no_mangle]
extern "C" fn menu_list_is_shown() -> bool {
    MENU.get().is_some_and(|menu| menu.root.is_shown() && menu.list.is_shown())
}

#[no_mangle]
extern "C" fn menu_selected() -> c_int {
    SELECTED.load(Relaxed) as _
}

/// For the tests, like the next two: whether the pilot is on the page with this name.
///
/// # Safety
/// `name` is a C string.
#[no_mangle]
unsafe extern "C" fn submenu_is(name: *const c_char) -> bool {
    // SAFETY: promised by the caller.
    shown().is_some_and(|(_, entry)| unsafe { CStr::from_ptr(name) }.to_bytes() == entry.page.name.as_bytes())
}

#[no_mangle]
extern "C" fn submenu_row() -> c_int {
    shown().map_or(-1, |(_, entry)| entry.page.rows.current() as _)
}

#[no_mangle]
extern "C" fn submenu_row_count() -> c_int {
    shown().map_or(0, |(_, entry)| entry.page.rows.count() as _)
}

/// Call it every 100 ms or so.
#[no_mangle]
extern "C" fn progress_bar_update() {
    /// In tenths of a percent, if `step` does not say how much to add.
    const STEP: c_int = 40;
    static IS_SHOWN: AtomicBool = AtomicBool::new(false);
    /// Tenths of a percent that are not in `val` yet.
    static REST: Shared<c_int> = Shared::new(0);

    let Some(menu) = MENU.get() else { return };
    let mut progress = PROGRESS.get();
    let bar = menu.progress.child(0);
    let is_wanted = progress.start != 0;
    if is_wanted != IS_SHOWN.swap(is_wanted, Relaxed) {
        menu.root.show(!is_wanted);
        menu.progress.show(is_wanted);
        REST.set(0);
        PROGRESS.update(|progress| {
            progress.val = 0;
            if !is_wanted {
                progress.step = 0;
            }
        });
        progress = PROGRESS.get();
    }
    if is_wanted {
        let sum = REST.get() + if progress.step != 0 { progress.step } else { STEP };
        REST.set(sum % 10);
        let value = if progress.val < 100 { progress.val + sum / 10 } else { progress.val }.min(100);
        PROGRESS.update(|progress| progress.val = value);
        bar.set_value(value);
        // SAFETY: the caller has LVGL's mutex.
        unsafe { ffi::lv_timer_handler() };
    }
}
