//! The versions, a reset of all settings, and updates from the SD card.
//!
//! An update keeps the whole menu waiting. Meanwhile `thread_version` moves the
//! bar that shows how far it is.

use std::ffi::{c_char, c_int, c_void, CString};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

use super::app;
#[cfg(feature = "boxpro")]
use super::app::setting;
use super::look;
use super::menu::Page;
use super::style;
use super::widgets::{self, Dropdown, Rows};
use crate::ffi::{self, esp_loader_error_t, sys_version_t};
use crate::language::tr;
use crate::log::{debug, error, info};
use crate::lvgl::{rgb, Cells, Grid, Object, Timer, CENTER, LAST, MAIN, START};
use crate::shared::Shared;
use crate::util::{still_incomplete, time_s, Progress, UpdateResult};

const VERSION_ROW: usize = 0;
const RESET_ROW: usize = 1;

pub static PAGE: Page = Page { enter, leave, update, turn, click, ..Page::new("Firmware", &ROWS, create) };
/// How many there are is known when the page is made.
static ROWS: Rows = Rows::new(0);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 130, 130, 130, 130, 130, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 26, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 160, 160, 160, 160, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST] }
};

/// Where the rows are that not all goggles have.
#[derive(Clone, Copy)]
struct Layout {
    vtx: Option<usize>,
    goggle: usize,
    esp: Option<usize>,
    back: usize,
}

#[cfg(not(feature = "boxpro"))]
fn layout() -> Layout {
    Layout { vtx: Some(2), goggle: 3, esp: Some(4), back: 5 }
}

/// The smaller model has no ESP32.
#[cfg(feature = "boxpro")]
fn layout() -> Layout {
    if setting!(has_all_features) {
        Layout { vtx: None, goggle: 2, esp: Some(3), back: 4 }
    } else {
        Layout { vtx: None, goggle: 2, esp: None, back: 3 }
    }
}

#[derive(Clone, Copy)]
struct Labels {
    version: Object,
    reset: Object,
    vtx: Object,
    vtx_bar: Object,
    goggle: Object,
    goggle_bar: Object,
    esp: Object,
    esp_bar: Object,
    esp_version: Object,
    update_done: Object,
    reset_done: Object,
}

static LABELS: Shared<Labels> = Shared::new(Labels {
    version: Object::NONE,
    reset: Object::NONE,
    vtx: Object::NONE,
    vtx_bar: Object::NONE,
    goggle: Object::NONE,
    goggle_bar: Object::NONE,
    esp: Object::NONE,
    esp_bar: Object::NONE,
    esp_version: Object::NONE,
    update_done: Object::NONE,
    reset_done: Object::NONE,
});

/// While the pilot is not on the page, look for files from time to time.
static IS_LOOKING_FOR_FILES: AtomicBool = AtomicBool::new(true);
static IS_RESET_ASKED: AtomicBool = AtomicBool::new(false);
/// An update is going on, and `thread_version` moves the bars.
static IS_UPDATING: AtomicBool = AtomicBool::new(false);
/// The goggles have new firmware and need a restart.
static IS_UPDATED: AtomicBool = AtomicBool::new(false);
/// Part of the flash holds the new firmware and part does not, so the goggles may
/// not start again.
static IS_INCOMPLETE: AtomicBool = AtomicBool::new(false);

const CARD: &str = "/mnt/extsd";
const GOGGLE_FILES: &str = match (cfg!(feature = "goggle"), look::IS_SMALL) {
    (true, _) => "HDZERO_GOGGLE",
    (_, true) => "HDZERO_BOXPRO",
    _ => "HDZERO_GOGGLE2",
};
const GOGGLE_SCRIPT: &str = match (cfg!(feature = "goggle"), look::IS_SMALL) {
    (true, _) => "/mnt/app/script/update_goggle.sh",
    (_, true) => "/mnt/app/script/update_boxpro.sh",
    _ => "/mnt/app/script/update_goggle2.sh",
};

/// The dialog that asks which file to use.
struct Dialog {
    /// A part of the names of the files.
    files_with: &'static str,
    flash: fn(file: &str),
    files: Mutex<Vec<String>>,
    selected: AtomicUsize,
    /// The name of the selected one. LVGL does not make a copy.
    shown: Shared<[u8; 256]>,
    /// The list is open.
    is_choosing: AtomicBool,
    parts: Shared<DialogParts>,
    /// While the dialog is open these are in `ROWS`, and those of the page here.
    rows: Rows,
}

#[derive(Clone, Copy)]
struct DialogParts {
    message: Object,
    content: Object,
    dropdown: Object,
}

static GOGGLE: Dialog = Dialog::new(GOGGLE_FILES, flash_goggle);
static VTX: Dialog = Dialog::new("HDZERO_TX", flash_vtx);
static OPEN: Shared<Option<&'static Dialog>> = Shared::new(None);

const DIALOG_FILE_ROW: usize = 0;
const DIALOG_UPDATE_ROW: usize = 1;
const DIALOG_BACK_ROW: usize = 2;
const DIALOG_ROWS: usize = 3;

static DIALOG_GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[26, 106, 106, 106, 106, 106, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 40, 40, 40, LAST] }
} else {
    Grid { columns: &[40, 160, 160, 160, 160, 160, 160, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST] }
};

impl Dialog {
    const fn new(files_with: &'static str, flash: fn(&str)) -> Self {
        let none = DialogParts { message: Object::NONE, content: Object::NONE, dropdown: Object::NONE };
        Self {
            files_with,
            flash,
            files: Mutex::new(Vec::new()),
            selected: AtomicUsize::new(0),
            shown: Shared::new([0; 256]),
            is_choosing: AtomicBool::new(false),
            parts: Shared::new(none),
            rows: Rows::new(DIALOG_ROWS as i32),
        }
    }

    fn create(&'static self, device: &str) {
        let message = widgets::message_box(device, &format!("{}:", tr("Target")));
        let content = message.panel();
        content.set_position(0, 0);
        content.set_grid(&DIALOG_GRID);
        content.never_scroll();
        content.add_style(&style::CONTENT, MAIN);
        content.set_background(look::DARK_PANEL);
        self.rows.create(content);
        for row in 0..DIALOG_ROWS {
            self.rows.bar(row).set_background(rgb(0x44, 0x44, 0x44));
        }

        let look = Dropdown {
            columns: Cells(1, 4),
            row: DIALOG_FILE_ROW as _,
            size: if look::IS_SMALL { (400, 26) } else { (600, 40) },
            padding_top: 4,
            align: START,
            font: look::text_font(),
        };
        let dropdown = widgets::dropdown(content, "", &look);
        dropdown.add_style(&style::DROPDOWN, MAIN);
        let update = format!("{} {device}", tr("Update"));
        for (text, row) in [(update, DIALOG_UPDATE_ROW), (format!("< {}", tr("Back")), DIALOG_BACK_ROW)] {
            widgets::label(content, &text, 1, row as _, 4).add_style(&style::CONTENT, MAIN);
        }
        let list = dropdown.option_list();
        list.add_style(&style::DROPDOWN, MAIN);
        list.set_text_color_of(rgb(0, 0, 0), ffi::LV_PART_SELECTED | ffi::LV_STATE_CHECKED);

        self.parts.set(DialogParts { message, content, dropdown });
        self.show_files();
        message.show(false);
    }

    fn find_files(&self) {
        // macOS leaves a ._ copy of every file that it writes to a card, and the name
        // of the real file is in the name of the copy.
        let is_visible = |name: &str| !name.starts_with('.');
        let entries = std::fs::read_dir(CARD).into_iter().flatten().flatten();
        let files = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
        let names = files.filter_map(|entry| entry.file_name().into_string().ok());
        let names: Vec<_> = names.filter(|name| is_visible(name) && name.contains(self.files_with)).collect();
        // The one that was selected before may be gone.
        if self.selected.load(Relaxed) >= names.len() {
            self.selected.store(0, Relaxed);
        }
        *self.files.lock().unwrap() = names;
    }

    fn file(&self) -> Option<String> {
        self.files.lock().unwrap().get(self.selected.load(Relaxed)).cloned()
    }

    fn show_file(&'static self) {
        let mut shown = [0; 256];
        let name = self.file().unwrap_or_default();
        // The last byte stays 0. No name on a card is longer.
        for (to, from) in shown[..255].iter_mut().zip(name.bytes()) {
            *to = from;
        }
        self.shown.set(shown);
        self.parts.get().dropdown.set_dropdown_text(&self.shown);
    }

    /// In a dialog that is wide enough for their names.
    fn show_files(&'static self) {
        const MOST: i32 = if look::IS_SMALL { 550 } else { 825 };
        const LEAST: i32 = 600;
        let DialogParts { message, content, dropdown } = self.parts.get();
        let files = self.files.lock().unwrap().clone();
        if !files.is_empty() {
            dropdown.set_options(&files.join("\n"));
            dropdown.select_option(self.selected.load(Relaxed) as _);
            self.show_file();
        }
        let longest = files.iter().map(String::len).max().unwrap_or(0) as i32;
        let width = match longest / 10 * 175 + 200 {
            width if width > MOST => MOST,
            width if width < LEAST => LEAST,
            width => width,
        };
        content.set_size(width - 50, if look::IS_SMALL { 160 } else { 200 });
        message.set_width(width);
        dropdown.set_width(width - if look::IS_SMALL { 100 } else { 150 });
    }

    fn open(&'static self, device: &str) {
        self.find_files();
        let found = if self.files.lock().unwrap().is_empty() { "not found" } else { "SD Card" };
        self.show_files();
        let message = self.parts.get().message;
        message.message_title().set_text(&format!("{device} {} {}", tr("Firmware"), tr(found)));
        message.show(true);
        ROWS.exchange(&self.rows);
        OPEN.set(Some(self));
    }

    /// The page gets its own rows back.
    fn close(&'static self) {
        if self.is_choosing.load(Relaxed) {
            self.end_choosing();
        }
        let DialogParts { message, dropdown, .. } = self.parts.get();
        message.show(false);
        ROWS.mark(None);
        dropdown.add_style(&style::DROPDOWN, MAIN);
        ROWS.set_current(DIALOG_FILE_ROW);
        ROWS.exchange(&self.rows);
        OPEN.set(None);
    }

    fn end_choosing(&'static self) {
        self.is_choosing.store(false, Relaxed);
        self.parts.get().dropdown.send(ffi::LV_EVENT_RELEASED);
        self.show_file();
        ROWS.set_count(DIALOG_ROWS);
    }

    fn turn(&self, key: u8) {
        let dropdown = self.parts.get().dropdown;
        let row = ROWS.current();
        ROWS.mark(None);
        dropdown.remove_style(&style::DROPDOWN, MAIN);
        if self.is_choosing.load(Relaxed) {
            let last = self.files.lock().unwrap().len().saturating_sub(1);
            let selected = self.selected.load(Relaxed);
            // The other way round than numbers, as the list goes down.
            match u32::from(key) {
                ffi::DIAL_KEY_UP => {
                    self.selected.store((selected + 1).min(last), Relaxed);
                    dropdown.send_key(ffi::LV_KEY_DOWN as _);
                }
                ffi::DIAL_KEY_DOWN => {
                    self.selected.store(selected.saturating_sub(1), Relaxed);
                    dropdown.send_key(ffi::LV_KEY_UP as _);
                }
                _ => {}
            }
        }
        if row == DIALOG_FILE_ROW {
            dropdown.add_style(&style::DROPDOWN, MAIN);
        } else {
            ROWS.bar(row).show(true);
        }
    }

    fn click(&'static self, row: usize) {
        match row {
            DIALOG_FILE_ROW => {
                if self.is_choosing.load(Relaxed) {
                    self.end_choosing();
                } else if self.files.lock().unwrap().len() > 1 {
                    self.is_choosing.store(true, Relaxed);
                    self.parts.get().dropdown.open();
                    // The dial goes through the list.
                    ROWS.set_count(0);
                }
            }
            DIALOG_UPDATE_ROW => {
                if let Some(file) = self.file() {
                    self.close();
                    (self.flash)(&file);
                }
            }
            DIALOG_BACK_ROW => self.close(),
            _ => {}
        }
    }
}

fn create(menu: Object) -> Object {
    let layout = layout();
    let (page, section) = widgets::page(menu, tr("Firmware"));
    let content = widgets::content(section, &GRID, &ROWS);
    let label = |text: &str, row: usize| widgets::label(content, text, 1, row as _, 2);
    let bar = |row: usize| {
        let bar = content.bar();
        bar.set_size(look::MENU_PROGRESS_BAR.0, look::MENU_PROGRESS_BAR.1);
        bar.place((CENTER, CENTER), Cells(3, 3), Cells(row as _, 1));
        bar.show(false);
        bar
    };

    let version = widgets::label(content, tr("Current Version"), 1, VERSION_ROW as _, 3);
    let reset = label(tr("Reset all settings"), RESET_ROW);
    let (mut vtx, mut vtx_bar) = (Object::NONE, Object::NONE);
    if let Some(row) = layout.vtx {
        (vtx, vtx_bar) = (label(&update_text("VTX"), row), bar(row));
    }
    let (goggle, goggle_bar) = (label(&update_text(tr("Goggle")), layout.goggle), bar(layout.goggle));
    let (mut esp, mut esp_version, mut esp_bar) = (Object::NONE, Object::NONE, Object::NONE);
    if let Some(row) = layout.esp {
        esp = label(&update_text("ESP32"), row);
        esp_version = widgets::label(content, "", 3, row as _, 2);
        esp_bar = bar(row);
    }
    widgets::back(content, layout.back);

    let note = content.label();
    let mut lines = vec![tr(product(ffi::PRODUCT_DISCLAIMER)), tr(product(ffi::PRODUCT_BASED_ON))];
    lines.extend(Some(product(ffi::PRODUCT_URL)).filter(|url| !url.is_empty()));
    note.set_text(&lines.join("\n"));
    note.set_font(look::note_font());
    note.set_text_color(look::TEXT);
    note.place((START, START), Cells(1, 5), Cells(layout.back as u32 + 1, 1));

    let done = |title: &str, text: &str| {
        let text = format!("{}.\n{}.", tr(text), tr("Please repower goggle now"));
        let message = widgets::message_box(tr(title), &text);
        message.show(false);
        message
    };
    LABELS.set(Labels {
        version,
        reset,
        vtx,
        vtx_bar,
        goggle,
        goggle_bar,
        esp,
        esp_bar,
        esp_version,
        update_done: done("Update complete", "Goggle update completed successfully"),
        reset_done: done("Settings reset", "All settings have been reset"),
    });

    find_files();
    GOGGLE.create(tr("Goggle"));
    VTX.create("VTX");
    ROWS.set_count(layout.back + 1);
    page
}

/// A text of the C side, without the zero at its end.
fn product(text: &'static [u8]) -> &'static str {
    std::str::from_utf8(text).unwrap_or_default().trim_end_matches('\0')
}

fn update_text(device: &str) -> String {
    format!("{} {device}", tr("Update"))
}

fn find_files() {
    GOGGLE.find_files();
    if layout().vtx.is_some() {
        VTX.find_files();
    }
}

fn update(milliseconds: u32) {
    static PASSED: AtomicU32 = AtomicU32::new(0);
    if PASSED.fetch_add(milliseconds, Relaxed) + milliseconds > 5000 {
        PASSED.store(0, Relaxed);
        if IS_LOOKING_FOR_FILES.load(Relaxed) {
            find_files();
        }
    }
}

fn enter() {
    IS_LOOKING_FOR_FILES.store(false, Relaxed);
    show_texts();
    if layout().esp.is_some() {
        ask_for_esp_version();
    }
}

fn leave() {
    if let Some(dialog) = OPEN.get() {
        dialog.close();
    }
    IS_LOOKING_FOR_FILES.store(true, Relaxed);
}

/// Nobody else may use the ESP32 for so many seconds.
fn reserve_esp(seconds: u32) {
    // SAFETY: a plain number.
    unsafe { (&raw mut ffi::g_elrs_msp_busy_until).write_volatile(time_s().wrapping_add(seconds)) };
}

/// Up to 20 times.
fn ask_for_esp_version() {
    fn ask() {
        // SAFETY: LVGL's mutex is held, and there is nothing to send.
        unsafe {
            ffi::msp_send_packet(ffi::MSP_GET_BP_VERSION as _, ffi::MSP_PACKET_COMMAND, 0, std::ptr::null_mut());
        }
    }
    LABELS.get().esp_version.set_text("");
    reserve_esp(6);
    ask();
    Timer::repeat(250, 20, |timer| {
        let mut version = [0; 31];
        let mut size = version.len() as u16;
        // SAFETY: room for this many bytes.
        if !unsafe { ffi::msp_read_resposne(ffi::MSP_GET_BP_VERSION as _, &mut size, version.as_mut_ptr()) } {
            return ask();
        }
        timer.delete();
        let version = version.split(|&c| c == 0).next().unwrap_or_default();
        LABELS.get().esp_version.set_text(&format!("ver: {}", String::from_utf8_lossy(version)));
    });
}

fn turn(key: u8) {
    if let Some(dialog) = OPEN.get() {
        return dialog.turn(key);
    }
    show_texts();
    if IS_RESET_ASKED.swap(false, Relaxed) {
        LABELS.get().reset.set_text(tr("Reset all settings"));
    }
}

fn click(row: usize) {
    if let Some(dialog) = OPEN.get() {
        return dialog.click(row);
    }
    show_texts();
    let layout = layout();
    if row == VERSION_ROW {
        use_register_files();
    } else if row == RESET_ROW {
        click_reset();
    } else if Some(row) == layout.vtx {
        VTX.open("VTX");
    } else if row == layout.goggle && !IS_UPDATED.load(Relaxed) {
        GOGGLE.open(tr("Goggle"));
    } else if Some(row) == layout.esp {
        update_esp();
    }
}

fn click_reset() {
    let Labels { reset, reset_done, .. } = LABELS.get();
    if IS_RESET_ASKED.load(Relaxed) {
        // SAFETY: LVGL's mutex is held.
        unsafe { ffi::settings_reset() };
        reset.set_text(tr("Reset all settings"));
        reset_done.show(true);
        app::go_to(ffi::APP_STATE_USER_INPUT_DISABLED);
    } else {
        reset.set_text(&colored("FFFF00", tr("Click to confirm or Scroll to cancel")));
        IS_RESET_ASKED.store(true, Relaxed);
    }
}

fn colored(color: &str, text: &str) -> String {
    format!("#{color} {text}#")
}

/// Forget how the last update went, unless that is still important.
fn show_texts() {
    static HAS_VERSION: AtomicBool = AtomicBool::new(false);
    let labels = LABELS.get();
    if !HAS_VERSION.swap(true, Relaxed) {
        let version = read_version();
        labels.version.set_text(&format!("{} {}", tr("Current Version"), version.text));
    }
    labels.vtx.set_text(&update_text("VTX"));
    if IS_INCOMPLETE.load(Relaxed) {
        show_incomplete();
    } else if !IS_UPDATED.load(Relaxed) {
        labels.goggle.set_text(&update_text(tr("Goggle")));
    }
    labels.esp.set_text(&update_text("ESP32"));
}

/// It stays there until an update succeeds.
fn show_incomplete() {
    let failed = format!("{}. {}!", tr("FAILED"), tr("DO NOT POWER OFF"));
    LABELS.get().goggle.set_text(&format!("{} {}.", colored("FF0000", &failed), tr("Try again")));
}

/// For developers: numbers in hexadecimal in the files `/tmp/wr_reg` and
/// `/tmp/rd_reg` go to the receivers, and what they answer goes to the log.
fn use_register_files() {
    fn lines<const COUNT: usize>(file: &str) -> Vec<[u8; COUNT]> {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let number = |word: &str| u32::from_str_radix(word.trim_start_matches("0x"), 16).ok().map(|n| n as u8);
        let numbers = |line: &str| line.split_whitespace().map_while(number).take(COUNT).collect::<Vec<_>>();
        text.lines().filter_map(|line| numbers(line).try_into().ok()).collect()
    }
    for [page, register, value] in lines("/tmp/wr_reg") {
        // SAFETY: LVGL's mutex is held, which also keeps others off the receivers.
        unsafe { ffi::DM5680_WriteReg(page, register, value) };
        info!("DM5680 REG[{page:02x},{register:02x}]<-{value:02x}");
        std::thread::sleep(Duration::from_millis(100));
    }
    for [page, register] in lines("/tmp/rd_reg") {
        // SAFETY: as above.
        unsafe { ffi::DM5680_ReadReg(page, register) };
        std::thread::sleep(Duration::from_secs(1));
        // SAFETY: plain numbers.
        for (receiver, status) in unsafe { (&raw const ffi::rx_status).read_volatile() }.iter().enumerate() {
            info!("DM5680_{receiver} REG[{page:02x},{register:02x}]-> {:02x}", status.rx_regval);
        }
    }
}

// ------------------------------------------------------------------- the updates

fn beep() {
    // SAFETY: any thread may call it.
    unsafe { ffi::beep_dur(ffi::BEEP_SHORT as _) };
}

/// As one argument for the shell. The names come from the card.
fn quoted(text: &str) -> String {
    String::from_utf8(crate::util::quote(text.as_bytes())).unwrap_or_default()
}

/// Copy or unpack `file` from the card into the empty `folder`, and run `script`
/// with the name that it has there.
fn flash(folder: &str, name: &str, file: &str, script: &str) -> UpdateResult {
    extern "C" {
        fn update_monitor_run(command: *const c_char) -> UpdateResult;
    }
    let source = quoted(&format!("{CARD}/{file}"));
    let target = quoted(&format!("{folder}/{name}"));
    if app::execute(&format!("rm -rf {folder} && mkdir -p {folder}")) != 0 {
        return UpdateResult::Failed;
    }
    let copy = if file.contains(".zip") {
        format!("unzip {source} -d {}", quoted(folder))
    } else {
        format!("cp -a {source} {target}")
    };
    if app::execute(&copy) != 0 {
        return UpdateResult::Failed;
    }
    let Ok(command) = CString::new(format!("{script} {target}")) else { return UpdateResult::Failed };
    IS_UPDATING.store(true, Relaxed);
    // SAFETY: a C string.
    let result = unsafe { update_monitor_run(command.as_ptr()) };
    IS_UPDATING.store(false, Relaxed);
    result
}

fn flash_vtx(file: &str) {
    let Labels { vtx, vtx_bar, .. } = LABELS.get();
    vtx_bar.show(true);
    vtx.set_text(&format!("{}...", tr("Flashing")));
    app::draw();

    let result = flash("/tmp/VTX", "HDZERO_TX.bin", file, "/mnt/app/script/update_vtx.sh");
    let (written, read_back) = ("/tmp/HDZERO_TX.bin", "/tmp/HDZERO_TX_RB.bin");
    vtx.set_text(&match result {
        UpdateResult::Done if crate::util::same_content(Path::new(written), Path::new(read_back)) => {
            colored("00FF00", tr("SUCCESS"))
        }
        UpdateResult::Done => colored("FF0000", tr("Verification failed, try it again")),
        UpdateResult::NotFound => colored("FFFF00", &format!("{}.", tr("No firmware found"))),
        _ => colored("FF0000", &format!("{}...", tr("Failed, check connection"))),
    });
    app::draw();
    app::execute(&format!("rm {written}"));
    app::execute(&format!("rm {read_back}"));

    std::thread::sleep(Duration::from_secs(2));
    beep();
    std::thread::sleep(Duration::from_secs(2));
    vtx_bar.show(false);
}

fn flash_goggle(file: &str) {
    let Labels { goggle, goggle_bar, update_done, .. } = LABELS.get();
    goggle_bar.show(true);
    goggle.set_text(&format!("{}... {}... ", tr("WAIT"), tr("DO NOT POWER OFF")));
    app::draw();

    let result = flash("/tmp/GOGGLE", file, file, GOGGLE_SCRIPT);
    IS_INCOMPLETE.store(still_incomplete(IS_INCOMPLETE.load(Relaxed), result), Relaxed);
    goggle_bar.show(false);
    if result == UpdateResult::Done {
        update_done.show(true);
        app::draw();
        app::go_to(ffi::APP_STATE_USER_INPUT_DISABLED);
        beep();
        for _ in 0..2 {
            std::thread::sleep(Duration::from_secs(1));
            beep();
        }
        IS_UPDATED.store(true, Relaxed);
        app::draw();
    } else if IS_INCOMPLETE.load(Relaxed) {
        show_incomplete();
    } else {
        let sentence = |text| format!("{}.", tr(text));
        goggle.set_text(&match result {
            UpdateResult::NotFound => colored("FFFF00", &sentence("No firmware found")),
            UpdateResult::Ambiguous => {
                let found = sentence("Multiple versions been found");
                colored("FFFF00", &format!("{found} {}", sentence("Keep only one")))
            }
            _ => format!("{} {}", colored("FF0000", &sentence("FAILED")), sentence("Nothing was changed")),
        });
    }
}

/// Each file for the ESP32, and where it goes.
const ESP_FILES: [(&str, u32); 4] =
    [("bootloader.bin", 0x1000), ("partitions.bin", 0x8000), ("boot_app0.bin", 0xE000), ("firmware.bin", 0x10000)];

fn esp_path(file: &str) -> String {
    format!("{CARD}/ELRS/{file}")
}

fn update_esp() {
    let Labels { esp, esp_bar, esp_version, .. } = LABELS.get();
    if !ESP_FILES.iter().any(|(file, _)| Path::new(&esp_path(file)).exists()) {
        esp.set_text(&colored("FFFF00", &format!("{}.", tr("No firmware found"))));
        return;
    }
    esp_bar.show(true);
    esp_version.show(false);
    esp.set_text(&format!("{}...", tr("Flashing")));
    app::draw();

    // Keep the watchdog from "recovering" a chip that is offline on purpose, or has
    // just been started again.
    reserve_esp(120);
    // SAFETY, for all of these: LVGL's mutex is held.
    unsafe { ffi::disable_esp32() };
    let result = flash_esp();
    unsafe { ffi::loader_port_close() };
    if app::setting!(elrs.enable) {
        unsafe { ffi::enable_esp32() };
    }

    esp_bar.show(false);
    esp_version.show(true);
    // It resets the texts, so the result comes after it.
    enter();
    esp.set_text(&match result {
        Ok(()) => colored("00FF00", tr("SUCCESS")),
        Err(()) => colored("FF0000", tr("FAILED")),
    });
}

extern "C" {
    fn esp_loader_connect(arguments: *mut ConnectArguments) -> esp_loader_error_t;
    fn esp_loader_get_target() -> c_int;
    fn esp_loader_flash_start(offset: u32, size: u32, block: u32) -> esp_loader_error_t;
    fn esp_loader_flash_write(data: *mut c_void, size: u32) -> esp_loader_error_t;
    fn esp_loader_flash_finish(restart: bool) -> esp_loader_error_t;
}

/// `esp_loader_connect_args_t`
#[repr(C)]
struct ConnectArguments {
    timeout: u32,
    trials: i32,
}

/// `ESP32_CHIP`
const ESP32: c_int = 1;
const ESP_BLOCK: usize = 4096;

/// What a function of the loader answers, and what to call it in the log.
fn check(step: &str, result: esp_loader_error_t) -> Result<(), ()> {
    if result == ffi::ESP_LOADER_SUCCESS {
        return Ok(());
    }
    error!("ERR {step}: {result}");
    Err(())
}

fn flash_esp() -> Result<(), ()> {
    // SAFETY, for all of these: the chip is in its loader, and only this uses it.
    check("init", unsafe { ffi::loader_port_init() })?;
    let mut arguments = ConnectArguments { timeout: 100, trials: 10 };
    check("connect", unsafe { esp_loader_connect(&mut arguments) })?;
    if unsafe { esp_loader_get_target() } != ESP32 {
        return check("get_target", ffi::ESP_LOADER_ERROR_UNSUPPORTED_CHIP);
    }
    for (file, offset) in ESP_FILES {
        LABELS.get().esp_bar.set_value(0);
        flash_esp_file(file, offset)?;
    }
    check("finish", unsafe { esp_loader_flash_finish(true) })
}

/// It is fine if there is no such file.
fn flash_esp_file(name: &str, offset: u32) -> Result<(), ()> {
    let path = esp_path(name);
    let Ok(mut file) = std::fs::File::open(&path) else {
        info!("Firmware file does not exist {path}");
        return Ok(());
    };
    let Labels { esp, esp_bar, .. } = LABELS.get();
    esp.set_text(name);
    app::draw();

    let size = file.metadata().map_or(0, |data| data.len());
    // SAFETY, for both: as in `flash_esp`.
    check("start", unsafe { esp_loader_flash_start(offset, size as _, ESP_BLOCK as _) })?;
    let mut written = 0;
    loop {
        // Whole blocks, except for the last one.
        let mut block = Vec::with_capacity(ESP_BLOCK);
        if (&mut file).take(ESP_BLOCK as _).read_to_end(&mut block).is_err() {
            return check("read", ffi::ESP_LOADER_ERROR_FAIL);
        }
        if block.is_empty() {
            return Ok(());
        }
        check("write", unsafe { esp_loader_flash_write(block.as_mut_ptr().cast(), block.len() as _) })?;
        written += block.len() as u64;
        let percent = written * 100 / size.max(1);
        esp_bar.set_value(percent as _);
        app::draw();
        debug!("{written} {size} {percent}");
    }
}

// ------------------------------------------------------------------- the version

struct Version {
    text: String,
    app: [u8; 3],
    receivers: [u8; 2],
    va: u8,
}

fn read_version() -> Version {
    const FPGA: u8 = 0x64;
    let (name, version) = (product(ffi::PRODUCT_NAME), product(ffi::PRODUCT_VERSION));
    // SAFETY, for both: any thread may read.
    let va = unsafe { ffi::i2c_read(2, FPGA, 0xff) };
    let receivers = unsafe { (&raw const ffi::rx_status).read_volatile() }.map(|receiver| receiver.rx_ver);

    // What is installed. It is not what is running when the app was started from
    // the SD card, so only trust it for the commit if the versions agree.
    let installed = std::fs::read_to_string("/mnt/app/version").unwrap_or_default();
    let installed = match installed.lines().next().unwrap_or_default().trim_end_matches('\r') {
        "" => version.to_owned(),
        installed if installed.starts_with(version) => installed.to_owned(),
        installed => format!("{version} (installed: {installed})"),
    };
    let [rx0, rx1] = receivers;
    let text = format!("{name} {installed}  rx0: {rx0}  rx1: {rx1}  va: {va}");
    info!("{text}");

    let mut numbers = version.split('.').map(|number| crate::util::leading_number(number) as u8);
    let app = std::array::from_fn(|_| numbers.next().unwrap_or(0));
    Version { text, app, receivers, va }
}

/// Always 0. The backpack also asks for the version.
#[no_mangle]
unsafe extern "C" fn generate_current_version(to: *mut sys_version_t) -> c_int {
    let Version { text, app, receivers, va } = read_version();
    let mut version = sys_version_t {
        rx0: receivers[0],
        rx1: receivers[1],
        va,
        app_major: app[0],
        app_minor: app[1],
        app_patch: app[2],
        ..Default::default()
    };
    // SAFETY: the size is that of the field, and the caller passes a valid pointer.
    unsafe {
        crate::c::put(version.current.as_mut_ptr(), version.current.len() as _, &text);
        to.write(version);
    }
    0
}

// -------------------------------------------------------------------- the thread

/// How far the update of the goggles is. The script only says which step it is
/// doing and how long that should take.
struct Estimate {
    percent: i32,
    /// When each of the two long steps has begun, in seconds.
    starts: [Option<i32>; 2],
}

impl Estimate {
    /// `now` is in seconds.
    fn update(&mut self, progress: &Progress, now: i32) -> i32 {
        // From here to there in so many seconds, if the script does not know better.
        let (step, from, to, seconds) = match progress.goggle {
            0 => {
                self.percent = 0;
                return 0;
            }
            // First the receivers and then the FPGA, in one go.
            1 | 6 => (0, 1, 45, 44),
            45 => (1, 45, 99, 54),
            100 => {
                *self = Self { percent: 100, starts: [None; 2] };
                return 100;
            }
            _ => return self.percent,
        };
        let seconds = if progress.seconds > 0 { progress.seconds } else { seconds };
        let passed = now - *self.starts[step].get_or_insert(now);
        self.percent = (from + (to - from) * passed / seconds).min(to);
        self.percent
    }
}

/// Moves the bars of an update, and the one that waits for the video.
///
/// The bars of an update are moved without LVGL's mutex. That is fine only because
/// the main loop holds it all the time, and waits in `update_monitor_run`: so
/// nobody else draws.
#[no_mangle]
extern "C" fn thread_version(_: *mut c_void) -> *mut c_void {
    let mut estimate = Estimate { percent: 0, starts: [None; 2] };
    for tenths in 0.. {
        if IS_UPDATING.load(Relaxed) {
            // Not with a script: the partition with our scripts is erased meanwhile.
            let progress = Progress::read(Path::new("/tmp"));
            let Labels { vtx_bar, goggle_bar, .. } = LABELS.get();
            vtx_bar.set_value(progress.vtx);
            goggle_bar.set_value(estimate.update(&progress, tenths / 10));
            app::draw();
        } else {
            // An update that failed never gets to 100. Start the next one from zero.
            estimate.starts = [None; 2];
        }
        // SAFETY: it only needs what the menu has made before.
        unsafe { ffi::progress_bar_update() };
        std::thread::sleep(Duration::from_millis(100));
    }
    std::ptr::null_mut()
}

#[test]
fn the_bar_goes_on_and_waits_at_the_end_of_a_step() {
    let mut estimate = Estimate { percent: 0, starts: [None; 2] };
    let steps = [
        // Step, its seconds, now, percent.
        (0, 0, 5, 0),
        (1, 0, 10, 1),
        (1, 0, 20, 11),
        (6, 88, 30, 11),
        (6, 88, 98, 45),
        (6, 88, 200, 45),
        (45, 0, 200, 45),
        (45, 0, 227, 72),
        (45, 0, 999, 99),
        (7, 0, 999, 99),
        (100, 0, 1000, 100),
        (1, 0, 2000, 1),
    ];
    for (goggle, seconds, now, percent) in steps {
        assert_eq!(estimate.update(&Progress { vtx: 0, goggle, seconds }, now), percent, "step {goggle} at {now}");
    }
}
