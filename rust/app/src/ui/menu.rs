//! The menu: a list of pages on the left, and the selected page.

use std::cmp::Reverse;
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use super::widgets::Rows;
use super::{look, style};
use crate::ffi::{self, page_pack_t, progress_bar_t};
use crate::language::tr;
use crate::log::info;
use crate::lvgl::{Object, MAIN, SELECTABLE};
use crate::shared::Shared;
use crate::util::time_ms;

/// What the menu needs to know of a page. All functions run with LVGL's mutex.
pub struct Page {
    /// In the list on the left.
    pub name: &'static str,
    /// None of them if the page has nothing to select.
    pub rows: &'static Rows,
    /// Makes the page, a child of the menu.
    pub create: fn(menu: Object) -> Object,
    pub enter: fn(),
    pub leave: fn(),
    /// About every 5 ms, also while the page is not shown.
    pub update: fn(milliseconds: u32),
    /// The dial was turned, `DIAL_KEY_UP` or `DIAL_KEY_DOWN`. Another row is
    /// marked already.
    pub turn: fn(key: u8),
    /// The dial was pressed, with this row marked.
    pub click: fn(row: usize),
    pub right_button: fn(is_short: bool),
    /// The dial was held. True: the page has dealt with it, so stay there.
    pub back: fn() -> bool,
    pub start_up: Option<StartUp>,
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
            enter: || (),
            leave: || (),
            update: |_| (),
            turn: |_| (),
            click: |_| (),
            right_button: |_| (),
            back: || false,
            start_up: None,
        }
    }
}

/// A page, wherever it is written.
#[derive(Clone, Copy)]
enum Source {
    #[allow(dead_code)] // Until the first page is Rust.
    Rust(&'static Page),
    C(&'static Shared<page_pack_t>),
}

/// Call the function of a C page, if it has one.
macro_rules! call {
    ($page:ident.$function:ident($($argument:expr),*)) => {
        // SAFETY: the menu calls it as the C pages expect.
        $page.get().$function.map(|function| unsafe { function($($argument),*) })
    };
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Rust(page) => page.name,
            // SAFETY: a text in the program.
            Self::C(page) => std::str::from_utf8(unsafe { crate::c::bytes(page.get().name) }).unwrap_or_default(),
        }
    }

    fn rows(self) -> &'static Rows {
        match self {
            Self::Rust(page) => page.rows,
            // SAFETY: the same layout, and it stays where it is.
            Self::C(page) => unsafe { &*(&raw const (*page.as_ptr()).p_arr).cast() },
        }
    }

    fn create(self, menu: Object) -> Object {
        match self {
            Self::Rust(page) => (page.create)(menu),
            Self::C(page) => {
                let rows = (&raw const *self.rows()).cast_mut().cast();
                let made = call!(page.create(menu.as_ptr(), rows)).unwrap_or(std::ptr::null_mut());
                // SAFETY: the page has just made it.
                unsafe { Object::from_ptr(made) }
            }
        }
    }

    fn created(self) {
        if let Self::C(page) = self {
            call!(page.on_created());
        }
    }

    fn enter(self) {
        match self {
            Self::Rust(page) => (page.enter)(),
            Self::C(page) => drop(call!(page.enter())),
        }
    }

    fn leave(self) {
        match self {
            Self::Rust(page) => (page.leave)(),
            Self::C(page) => drop(call!(page.exit())),
        }
    }

    fn update(self, milliseconds: u32) {
        match self {
            Self::Rust(page) => (page.update)(milliseconds),
            Self::C(page) => drop(call!(page.on_update(milliseconds))),
        }
    }

    fn turn(self, key: u8) {
        match self {
            Self::Rust(page) => (page.turn)(key),
            Self::C(page) => drop(call!(page.on_roller(key))),
        }
    }

    fn click(self, row: usize) {
        match self {
            Self::Rust(page) => (page.click)(row),
            Self::C(page) => drop(call!(page.on_click(ffi::DIAL_KEY_CLICK as u8, row as c_int))),
        }
    }

    fn right_button(self, is_short: bool) {
        match self {
            Self::Rust(page) => (page.right_button)(is_short),
            Self::C(page) => drop(call!(page.on_right_button(is_short))),
        }
    }

    fn back(self) -> bool {
        match self {
            Self::Rust(page) => (page.back)(),
            Self::C(page) => call!(page.on_back()).unwrap_or(false),
        }
    }

    fn start_up_order(self) -> Option<i32> {
        match self {
            Self::Rust(page) => page.start_up.map(|start_up| start_up.order),
            Self::C(page) => page.get().post_bootup_run_function.map(|_| page.get().post_bootup_run_priority),
        }
    }

    fn start_up(self, done: extern "C" fn()) {
        match self {
            Self::Rust(page) => {
                if let Some(start_up) = page.start_up {
                    (start_up.run)(done);
                }
            }
            // SAFETY: only another way to write the type.
            Self::C(page) => drop(call!(page.post_bootup_run_function(Some(std::mem::transmute(done))))),
        }
    }
}

struct Entry {
    source: Source,
    page: Object,
    /// Next to its name, while the pilot is on the page.
    arrow: Object,
}

struct Menu {
    menu: Object,
    entries: Vec<Entry>,
}

static MENU: OnceLock<Menu> = OnceLock::new();
/// What the pages still want to do after the start, the next one last.
static TO_START: Mutex<Vec<Source>> = Mutex::new(Vec::new());
static IS_STARTING_ONE: AtomicBool = AtomicBool::new(false);

/// The C side sets `start` when it waits for the video, and clears it when the
/// video is there. The menu makes room for the bar meanwhile.
#[export_name = "progress_bar"]
static PROGRESS: Shared<progress_bar_t> =
    Shared::new(progress_bar_t { bar: std::ptr::null_mut(), start: 0, val: 0, step: 0 });

extern "C" {
    static img_arrow: ffi::lv_img_dsc_t;

    static pp_scannow: Shared<page_pack_t>;
    static pp_source: Shared<page_pack_t>;
    static pp_imagesettings: Shared<page_pack_t>;
    static pp_osd: Shared<page_pack_t>;
    static pp_power: Shared<page_pack_t>;
    static pp_fans: Shared<page_pack_t>;
    static pp_record: Shared<page_pack_t>;
    static pp_audio: Shared<page_pack_t>;
    static pp_autoscan: Shared<page_pack_t>;
    static pp_elrs: Shared<page_pack_t>;
    static pp_wifi: Shared<page_pack_t>;
    static pp_headtracker: Shared<page_pack_t>;
    static pp_playback: Shared<page_pack_t>;
    static pp_storage: Shared<page_pack_t>;
    static pp_version: Shared<page_pack_t>;
    static pp_focus_chart: Shared<page_pack_t>;
    static pp_clock: Shared<page_pack_t>;
    static pp_input: Shared<page_pack_t>;
    #[cfg(not(feature = "goggle"))]
    static pp_analog_rssi: Shared<page_pack_t>;
    #[cfg(not(feature = "goggle"))]
    static pp_spectrum: Shared<page_pack_t>;
    static pp_sleep: Shared<page_pack_t>;
}

/// In the order of the list.
fn pages() -> Vec<Source> {
    // SAFETY: a plain value.
    let has_all_features = unsafe { ffi::g_setting.has_all_features };
    // SAFETY: they are as large as declared.
    unsafe {
        let mut pages = vec![
            Source::C(&pp_scannow),
            Source::C(&pp_source),
            Source::C(&pp_imagesettings),
            Source::C(&pp_osd),
            Source::C(&pp_power),
            Source::C(&pp_fans),
            Source::C(&pp_record),
            Source::C(&pp_audio),
            Source::C(&pp_autoscan),
        ];
        if has_all_features {
            pages.extend([Source::C(&pp_elrs), Source::C(&pp_wifi)]);
        }
        pages.extend([
            Source::C(&pp_headtracker),
            Source::C(&pp_playback),
            Source::C(&pp_storage),
            Source::C(&pp_version),
            Source::C(&pp_focus_chart),
            Source::C(&pp_clock),
            Source::C(&pp_input),
        ]);
        #[cfg(not(feature = "goggle"))]
        pages.extend([Source::C(&pp_analog_rssi), Source::C(&pp_spectrum)]);
        pages.push(Source::C(&pp_sleep));
        pages
    }
}

impl Menu {
    fn new() -> Self {
        let screen = Object::screen();
        let menu = screen.menu();
        menu.never_scroll();
        menu.set_background(look::PANEL);
        menu.set_border(2, look::ACCENT);
        menu.set_border_sides(ffi::LV_BORDER_SIDE_LEFT | ffi::LV_BORDER_SIDE_RIGHT);
        // SAFETY: a null pointer means the only display.
        let (width, height) =
            unsafe { (ffi::lv_disp_get_hor_res(std::ptr::null_mut()), ffi::lv_disp_get_ver_res(std::ptr::null_mut())) };
        let (x, y) = look::MENU_POSITION;
        menu.set_size(i32::from(width) - 2 * x, i32::from(height) - y);
        menu.set_position(x, y);

        let list = menu.menu_page(Some(c"aaa"));
        let section = list.menu_section();
        let entries = pages().into_iter().map(|source| Entry::new(source, menu, section)).collect();

        section.add_style(&style::PAGE_LIST, MAIN);
        for part in [section, list] {
            part.set_size(look::MENU_LIST.0, look::MENU_LIST.1);
            part.set_position(0, 0);
        }
        list.set_border_width(0);
        list.set_corner_radius(0);

        let menu = Self { menu, entries };
        // SAFETY: the menu and its page exist.
        let header = unsafe {
            ffi::lv_menu_set_sidebar_page(menu.menu.as_ptr(), list.as_ptr());
            Object::from_ptr(ffi::lv_menu_get_sidebar_header(menu.menu.as_ptr()))
        };
        menu.list_entry(0).send(ffi::LV_EVENT_CLICKED);
        header.show(false);
        for part in [menu.list(), list, section] {
            part.add_flag(ffi::LV_OBJ_FLAG_SCROLLABLE);
        }
        // It scrolls a little past the last entry, or the bottom edge cuts off
        // the "p" in "Go Sleep!".
        section.set_padding_bottom(16);
        menu
    }

    fn list(&self) -> Object {
        // SAFETY: the menu exists.
        unsafe { Object::from_ptr(ffi::lv_menu_get_cur_sidebar_page(self.menu.as_ptr())) }
    }

    fn list_entry(&self, index: usize) -> Object {
        self.list().child(0).child(index as i32)
    }

    /// The page that is shown.
    fn entry(&self) -> Option<&Entry> {
        // SAFETY: the menu exists.
        let page = unsafe { Object::from_ptr(ffi::lv_menu_get_cur_main_page(self.menu.as_ptr())) };
        self.entries.iter().find(|entry| entry.page == page)
    }

    /// Whether the pilot is on the page, or still in the list.
    fn mark(&self, entry: &Entry, is_on_page: bool) {
        let opacity = match is_on_page {
            false => ffi::LV_OPA_20, // Which is also what LVGL starts with.
            true if look::IS_SMALL => ffi::LV_OPA_20,
            true => ffi::LV_OPA_50,
        };
        // SAFETY: LVGL's own type for a menu.
        let tab = unsafe { Object::from_ptr((*self.menu.as_ptr().cast::<ffi::lv_menu_t>()).selected_tab) };
        tab.set_background_opacity_of(opacity, ffi::LV_STATE_CHECKED);
        entry.arrow.show(is_on_page);
    }
}

impl Entry {
    fn new(source: Source, menu: Object, section: Object) -> Self {
        let page = source.create(menu);
        let entry = section.menu_entry();
        let label = entry.label();
        label.set_text(tr(source.name()));
        label.set_font(look::menu_font());
        label.set_text_color(look::TEXT);
        label.set_long_mode(ffi::LV_LABEL_LONG_SCROLL_CIRCULAR);

        let arrow = entry.image();
        // SAFETY: never written to.
        arrow.set_image(unsafe { &img_arrow });
        arrow.set_image_color(look::ACCENT);
        arrow.set_image_color_opacity(255);
        arrow.show(false);

        entry.set_font(look::menu_font());
        // SAFETY: all of them exist.
        unsafe { ffi::lv_menu_set_load_page_event(menu.as_ptr(), entry.as_ptr(), page.as_ptr()) };
        source.created();
        Self { source, page, arrow }
    }

    /// The next time, it starts with the first row again.
    fn unmark_rows(&self) {
        let rows = self.source.rows();
        if rows.count() > 0 {
            rows.set_current(0);
            rows.mark(None);
        }
    }
}

impl Rows {
    fn can_select(&self, row: usize) -> bool {
        self.bar(row).has_flag(SELECTABLE)
    }

    fn mark_current(&self) {
        self.mark(Some(self.current()));
    }

    fn turn(&self, key: u8) {
        let count = self.count();
        let step = match u32::from(key) {
            ffi::DIAL_KEY_UP => 1,
            ffi::DIAL_KEY_DOWN => count - 1,
            _ => return,
        };
        let next = (1..=count).map(|steps| (self.current() + steps * step) % count).find(|&row| self.can_select(row));
        if let Some(next) = next {
            self.set_current(next);
        }
    }
}

fn shown() -> Option<(&'static Menu, &'static Entry)> {
    let menu = MENU.get()?;
    Some((menu, menu.entry()?))
}

/// Make the menu with all its pages.
#[no_mangle]
extern "C" fn main_menu_init() {
    let menu = MENU.get_or_init(Menu::new);

    let mut to_start: Vec<_> =
        menu.entries.iter().filter_map(|entry| Some((entry.source.start_up_order()?, entry.source))).collect();
    to_start.sort_by_key(|&(order, _)| Reverse(order));
    *TO_START.lock().unwrap() = to_start.into_iter().map(|(_, source)| source).collect();

    let bar = Object::screen().bar();
    let (width, height) = look::MENU_PROGRESS_BAR;
    bar.set_size(width, height);
    bar.center(0, 0);
    bar.show(false);
    PROGRESS.update(|progress| {
        progress.bar = bar.as_ptr();
        progress.start = 0;
        progress.val = 0;
    });
    // SAFETY: the caller has LVGL to itself.
    unsafe { ffi::keyboard_init() };
}

/// The main loop calls it all the time.
#[no_mangle]
extern "C" fn main_menu_update() {
    static LAST: AtomicU32 = AtomicU32::new(0);
    // SAFETY: the caller has LVGL's mutex.
    unsafe { ffi::fw_notice_tick() };
    let now = time_ms();
    let passed = now.wrapping_sub(LAST.swap(now, Relaxed));
    for entry in MENU.get().iter().flat_map(|menu| &menu.entries) {
        entry.source.update(passed);
    }

    extern "C" fn done() {
        IS_STARTING_ONE.store(false, Relaxed);
    }
    if !IS_STARTING_ONE.swap(true, Relaxed) {
        let next = TO_START.lock().unwrap().pop();
        if let Some(source) = next {
            source.start_up(done);
        }
    }
}

#[no_mangle]
extern "C" fn main_menu_is_shown() -> bool {
    MENU.get().is_some_and(|menu| menu.menu.is_shown())
}

#[no_mangle]
extern "C" fn main_menu_show(is_shown: bool) {
    let Some(menu) = MENU.get() else { return };
    if is_shown {
        if let Some(entry) = menu.entry() {
            info!("menu_reinit");
            // SAFETY: the caller has LVGL's mutex.
            if entry.source.name() == "Scan Now" {
                unsafe { ffi::scan_reinit() };
            }
            menu.mark(entry, false);
            entry.unmark_rows();
        }
    }
    menu.menu.show(is_shown);
}

/// The dial was turned while the pilot is in the list.
#[no_mangle]
extern "C" fn menu_nav(key: u8) {
    static SELECTED: AtomicUsize = AtomicUsize::new(0);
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
    let entry = menu.list_entry(selected);
    entry.send(ffi::LV_EVENT_CLICKED);
    // The list is longer than the display of the BoxPro.
    entry.scroll_to_view(true);
}

/// From the list to the page.
#[no_mangle]
extern "C" fn submenu_enter() {
    let Some((menu, entry)) = shown() else { return };
    menu.mark(entry, true);
    let rows = entry.source.rows();
    if rows.count() > 0 {
        rows.set_current((0..rows.count()).find(|&row| rows.can_select(row)).unwrap_or(0));
        rows.mark_current();
    }
    entry.source.enter();
}

/// From the page to the list.
#[no_mangle]
extern "C" fn submenu_exit() {
    info!("submenu_exit");
    // SAFETY: a plain value, and the caller has LVGL's mutex.
    unsafe { ffi::app_state_push(ffi::APP_STATE_MAINMENU) };
    let Some((menu, entry)) = shown() else { return };
    menu.mark(entry, false);
    entry.source.leave();
    entry.unmark_rows();
}

/// As `submenu_exit`, unless the page has another use for it. Returns whether
/// it has.
#[no_mangle]
extern "C" fn submenu_back() -> bool {
    if shown().is_some_and(|(_, entry)| entry.source.back()) {
        return true;
    }
    submenu_exit();
    false
}

/// The dial was turned on a page: go to the next row that can be selected.
#[no_mangle]
extern "C" fn submenu_roller(key: u8) {
    let Some((_, entry)) = shown() else { return };
    let rows = entry.source.rows();
    if rows.count() > 0 {
        rows.turn(key);
        info!("submenu_roller {}, {}", rows.current(), rows.count() - 1);
        rows.mark_current();
    }
    entry.source.turn(key);
}

/// The dial was turned while a row is being changed.
#[no_mangle]
extern "C" fn submenu_roller_no_selection_change(key: u8) {
    let Some((_, entry)) = shown() else { return };
    entry.source.turn(key);
    entry.source.rows().mark_current();
}

/// The dial was pressed on a page.
#[no_mangle]
extern "C" fn submenu_click() {
    let Some((_, entry)) = shown() else { return };
    let rows = entry.source.rows();
    entry.source.click(rows.current());
    // SAFETY: a plain number.
    let state = unsafe { ffi::g_app_state };
    // The last row goes back.
    if rows.count() > 0 && state != ffi::APP_STATE_WIFI && rows.current() == rows.count() - 1 {
        submenu_exit();
    }
}

#[no_mangle]
extern "C" fn submenu_right_button(is_short: bool) {
    if let Some((_, entry)) = shown() {
        entry.source.right_button(is_short);
    }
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
    // SAFETY: `main_menu_init` has made it.
    let bar = unsafe { Object::from_ptr(progress.bar) };
    let is_wanted = progress.start != 0;
    if is_wanted != IS_SHOWN.swap(is_wanted, Relaxed) {
        menu.menu.show(!is_wanted);
        bar.show(is_wanted);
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
