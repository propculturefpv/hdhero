//! The versions, a reset of all settings, and updates from the SD card.
//!
//! An update keeps the whole menu waiting. Meanwhile `thread_version` moves the
//! bar that shows how far it is.

use std::ffi::{c_char, c_int, c_void, CString};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

use super::app;
#[cfg(feature = "boxpro")]
use super::app::setting;
use super::look;
use super::menu::{self, Page};
use super::question::{self, Fact, Question};
use super::widgets::{self, Rows, Stepper, Summary};
use crate::ffi::{self, esp_loader_error_t, lv_color_t, sys_version_t};
use crate::language::tr;
use crate::log::{debug, error, info};
use crate::lvgl::{Object, Timer};
use crate::shared::Shared;
use crate::util::{still_incomplete, time_s, Progress, UpdateResult};

const VERSION_ROW: usize = 0;

pub static PAGE: Page =
    Page { summary, back: cancel, enter, leave, update, turn, click, ..Page::new("Firmware", &ROWS, create) };
/// How many there are is known when the page is made.
static ROWS: Rows = Rows::new(0);

/// Where the rows are that not all goggles have.
#[derive(Clone, Copy)]
struct Layout {
    goggle: usize,
    vtx: Option<usize>,
    esp: Option<usize>,
    /// The last one is after it.
    reset: usize,
}

#[cfg(not(feature = "boxpro"))]
fn layout() -> Layout {
    Layout { goggle: 1, vtx: Some(2), esp: Some(3), reset: 4 }
}

/// The smaller model has no ESP32.
#[cfg(feature = "boxpro")]
fn layout() -> Layout {
    if setting!(has_all_features) {
        Layout { goggle: 1, vtx: None, esp: Some(2), reset: 3 }
    } else {
        Layout { goggle: 1, vtx: None, esp: None, reset: 2 }
    }
}

#[derive(Clone, Copy)]
struct Labels {
    /// What is installed.
    version: Object,
    esp_version: Object,
}
static LABELS: Shared<Labels> = Shared::new(Labels { version: Object::NONE, esp_version: Object::NONE });

/// While the pilot is not on the page, look for files from time to time.
static IS_LOOKING_FOR_FILES: AtomicBool = AtomicBool::new(true);
/// The update that is going on. `thread_version` moves its bar, and holds this
/// meanwhile.
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Running {
    is_goggle: bool,
    progress: question::Progress,
}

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

/// Something that is updated with a file from the card.
struct Device {
    /// A part of the names of the files.
    files_with: &'static str,
    flash: fn(file: &str),
    files: Mutex<Vec<String>>,
    /// The file. The dial goes through them if there are several.
    file: Stepper,
}

static GOGGLE: Device = Device::new(GOGGLE_FILES, flash_goggle);
static VTX: Device = Device::new("HDZERO_TX", flash_vtx);
/// The one whose file the dial changes.
static OPEN: Shared<Option<&'static Device>> = Shared::new(None);

impl Device {
    const fn new(files_with: &'static str, flash: fn(&str)) -> Self {
        Self { files_with, flash, files: Mutex::new(Vec::new()), file: Stepper::new() }
    }

    fn name(&self) -> &'static str {
        if std::ptr::eq(self, &GOGGLE) {
            tr("Goggle")
        } else {
            "VTX"
        }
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
        if self.file.selected() >= names.len() {
            self.file.select(0);
        }
        names.clone_into(&mut self.files.lock().unwrap());
        self.file.set_options(names);
    }

    fn file(&self) -> Option<String> {
        self.files.lock().unwrap().get(self.file.selected()).cloned()
    }

    fn click(&'static self) {
        if OPEN.get().is_some() {
            self.file.accept();
            OPEN.set(None);
            app::select_row();
            return self.ask();
        }
        self.find_files();
        // Not in the `match`, which would keep it locked while `ask` needs it.
        let count = self.files.lock().unwrap().len();
        match count {
            0 => tell(
                &format!("{} {} {}", self.name(), tr("Firmware"), tr("not found")),
                &format!("{} {}", tr("Copy this file to the SD card:"), self.files_with),
            ),
            1 => self.ask(),
            _ => {
                self.file.open();
                OPEN.set(Some(self));
                app::change_value();
            }
        }
    }

    fn ask(&'static self) {
        let Some(file) = self.file() else { return };
        let mut facts = vec![(tr("New").to_owned(), file, look::WHITE)];
        if std::ptr::eq(self, &GOGGLE) {
            facts.insert(0, (tr("Now").to_owned(), installed_app(), look::WHITE));
        }
        facts.push(battery());
        let run: fn() = if std::ptr::eq(self, &GOGGLE) { || GOGGLE.start() } else { || VTX.start() };
        ask_for_update(self.name(), facts, run);
    }

    fn start(&self) {
        if let Some(file) = self.file() {
            (self.flash)(&file);
        }
    }

    /// Instead of the file, until something else is shown there.
    fn show(&self, text: &str, color: lv_color_t) {
        self.file.label().set_text(text);
        self.file.label().set_text_color(color);
    }

    fn show_file(&self) {
        self.file.label().set_text_color(look::LIGHT);
        self.file.select(self.file.selected());
    }
}

/// The voltage, and whether it is below what the pilot wants to be warned about.
fn battery() -> Fact {
    // SAFETY: LVGL's mutex is held.
    let (word, color) = if unsafe { ffi::battery_is_low() } { ("low", look::BAD) } else { ("OK", look::GOOD) };
    (tr("Battery").to_owned(), format!("{}, {}", super::status_bar::voltage(), tr(word)), color)
}

fn ask_for_update(device: &str, facts: Vec<Fact>, run: fn()) {
    let text = "Keep the goggles powered until they say the update is done.";
    let question = Question {
        title: format!("{}?", update_text(device)),
        facts,
        text: tr(text).to_owned(),
        yes: Some((tr("Update").to_owned(), run)),
    };
    menu::ask(&PAGE, question);
}

fn tell(title: &str, text: &str) {
    let (title, text) = (title.to_owned(), text.to_owned());
    menu::ask(&PAGE, Question { title, facts: Vec::new(), text, yes: None });
}

fn create(menu: Object) -> Object {
    let layout = layout();
    let (page, content) = widgets::page(menu, tr("Firmware"));
    let mut lines = vec![tr(product(ffi::PRODUCT_DISCLAIMER)), tr(product(ffi::PRODUCT_BASED_ON))];
    lines.extend(Some(product(ffi::PRODUCT_URL)).filter(|url| !url.is_empty()));
    let note = widgets::note(content, &lines.join("\n"));
    ROWS.create(content, layout.reset + 2, widgets::space(note));

    let version = ROWS.text_at_end(VERSION_ROW, tr("Installed"), "");
    GOGGLE.file.create(&ROWS, &update_text(GOGGLE.name()), layout.goggle);
    if let Some(row) = layout.vtx {
        VTX.file.create(&ROWS, &update_text(VTX.name()), row);
    }
    let esp_version = layout.esp.map_or(Object::NONE, |row| ROWS.text_at_end(row, &update_text("ESP32"), ""));
    ROWS.text(layout.reset, tr("Reset all settings"));
    ROWS.back(layout.reset + 1);
    LABELS.set(Labels { version, esp_version });

    find_files();
    ROWS.set_count(layout.reset + 2);
    page
}

/// Without asking the chips, as the list shows it all the time.
fn summary(_: &'static Rows) -> Summary {
    let version = format!("{} {}", product(ffi::PRODUCT_NAME), product(ffi::PRODUCT_VERSION));
    let mut all = vec![(tr("Installed").to_owned(), version)];
    all.extend(GOGGLE.file().map(|file| (update_text(GOGGLE.name()), file)));
    all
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
    cancel();
    IS_LOOKING_FOR_FILES.store(true, Relaxed);
}

/// The dial does not go through the files any more.
fn cancel() -> bool {
    let Some(device) = OPEN.get() else { return false };
    device.file.cancel();
    OPEN.set(None);
    app::select_row();
    true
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
    match OPEN.get() {
        Some(device) => device.file.turn(key),
        None => show_texts(),
    }
}

fn click(row: usize) {
    if OPEN.get().is_none() {
        show_texts();
    }
    let layout = layout();
    if row == VERSION_ROW {
        use_register_files();
    } else if row == layout.reset {
        ask_for_reset();
    } else if Some(row) == layout.vtx {
        VTX.click();
    } else if row == layout.goggle && !IS_UPDATED.load(Relaxed) {
        GOGGLE.click();
    } else if Some(row) == layout.esp {
        click_esp();
    }
}

fn ask_for_reset() {
    let question = Question {
        title: format!("{}?", tr("Reset all settings")),
        facts: Vec::new(),
        text: tr("All settings go back to how they were when the goggles were new.").to_owned(),
        yes: Some((tr("Reset").to_owned(), || {
            // SAFETY: LVGL's mutex is held.
            unsafe { ffi::settings_reset() };
            tell_the_end("Settings reset", "All settings have been reset");
        })),
    };
    menu::ask(&PAGE, question);
}

/// Nothing works any more until the next start.
fn tell_the_end(title: &str, text: &str) {
    question::tell(menu::root(), tr(title), &format!("{}.\n{}.", tr(text), tr("Please repower goggle now")));
    app::go_to(ffi::APP_STATE_USER_INPUT_DISABLED);
    menu::show_frame();
}

/// Forget how the last update went, unless that is still important.
fn show_texts() {
    static HAS_VERSION: AtomicBool = AtomicBool::new(false);
    if !HAS_VERSION.swap(true, Relaxed) {
        LABELS.get().version.set_text(&read_version().short);
    }
    VTX.show_file();
    if IS_INCOMPLETE.load(Relaxed) {
        show_incomplete();
    } else if !IS_UPDATED.load(Relaxed) {
        GOGGLE.show_file();
    }
}

fn incomplete_text() -> String {
    format!("{}. {}! {}.", tr("FAILED"), tr("DO NOT POWER OFF"), tr("Try again"))
}

/// It stays there until an update succeeds.
fn show_incomplete() {
    GOGGLE.show(&incomplete_text(), look::BAD);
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
fn flash(is_goggle: bool, folder: &str, name: &str, file: &str, script: &str) -> UpdateResult {
    // First, as copying takes long too.
    let warning = tr("DO NOT POWER OFF");
    let device = if is_goggle { GOGGLE.name() } else { VTX.name() };
    let progress = question::Progress::show(menu::root(), &update_text(device), warning);
    app::draw();
    let result = copy_and_run(is_goggle, folder, name, file, script, progress);
    progress.close();
    result
}

fn copy_and_run(
    is_goggle: bool,
    folder: &str,
    name: &str,
    file: &str,
    script: &str,
    progress: question::Progress,
) -> UpdateResult {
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
    *RUNNING.lock().unwrap() = Some(Running { is_goggle, progress });
    // SAFETY: a C string.
    let result = unsafe { update_monitor_run(command.as_ptr()) };
    // After this, `thread_version` does not touch it any more.
    *RUNNING.lock().unwrap() = None;
    result
}

fn flash_vtx(file: &str) {
    let result = flash(false, "/tmp/VTX", "HDZERO_TX.bin", file, "/mnt/app/script/update_vtx.sh");
    let (written, read_back) = ("/tmp/HDZERO_TX.bin", "/tmp/HDZERO_TX_RB.bin");
    let sentence = |text| format!("{}.", tr(text));
    let (text, color) = match result {
        UpdateResult::Done if crate::util::same_content(Path::new(written), Path::new(read_back)) => {
            (tr("SUCCESS").to_owned(), look::GOOD)
        }
        UpdateResult::Done => (sentence("Verification failed, try it again"), look::BAD),
        UpdateResult::NotFound => (sentence("No firmware found"), look::BAD),
        _ => (sentence("Failed, check connection"), look::BAD),
    };
    VTX.show(&text, color);
    tell(&update_text(VTX.name()), &text);
    app::draw();
    app::execute(&format!("rm {written}"));
    app::execute(&format!("rm {read_back}"));

    std::thread::sleep(Duration::from_secs(2));
    beep();
    std::thread::sleep(Duration::from_secs(2));
}

fn flash_goggle(file: &str) {
    let result = flash(true, "/tmp/GOGGLE", file, file, GOGGLE_SCRIPT);
    IS_INCOMPLETE.store(still_incomplete(IS_INCOMPLETE.load(Relaxed), result), Relaxed);
    let sentence = |text| format!("{}.", tr(text));
    let text = if result == UpdateResult::Done {
        tell_the_end("Update complete", "Goggle update completed successfully");
        app::draw();
        beep();
        for _ in 0..2 {
            std::thread::sleep(Duration::from_secs(1));
            beep();
        }
        IS_UPDATED.store(true, Relaxed);
        app::draw();
        return;
    } else if IS_INCOMPLETE.load(Relaxed) {
        incomplete_text()
    } else {
        match result {
            UpdateResult::NotFound => sentence("No firmware found"),
            UpdateResult::Ambiguous => {
                format!("{} {}", sentence("Multiple versions been found"), sentence("Keep only one"))
            }
            _ => format!("{} {}", sentence("FAILED"), sentence("Nothing was changed")),
        }
    };
    GOGGLE.show(&text, look::BAD);
    tell(&update_text(GOGGLE.name()), &text);
}

/// Each file for the ESP32, and where it goes.
const ESP_FILES: [(&str, u32); 4] =
    [("bootloader.bin", 0x1000), ("partitions.bin", 0x8000), ("boot_app0.bin", 0xE000), ("firmware.bin", 0x10000)];

fn esp_path(file: &str) -> String {
    format!("{CARD}/ELRS/{file}")
}

fn click_esp() {
    if ESP_FILES.iter().any(|(file, _)| Path::new(&esp_path(file)).exists()) {
        ask_for_update("ESP32", vec![battery()], update_esp);
    } else {
        tell(&update_text("ESP32"), &format!("{}.", tr("No firmware found")));
    }
}

fn update_esp() {
    let progress = question::Progress::show(menu::root(), &update_text("ESP32"), tr("DO NOT POWER OFF"));
    app::draw();

    // Keep the watchdog from "recovering" a chip that is offline on purpose, or has
    // just been started again.
    reserve_esp(120);
    // SAFETY, for all of these: LVGL's mutex is held.
    unsafe { ffi::disable_esp32() };
    let result = flash_esp(progress);
    unsafe { ffi::loader_port_close() };
    if app::setting!(elrs.enable) {
        unsafe { ffi::enable_esp32() };
    }

    progress.close();
    enter();
    tell(&update_text("ESP32"), tr(if result.is_ok() { "SUCCESS" } else { "FAILED" }));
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

fn flash_esp(progress: question::Progress) -> Result<(), ()> {
    // SAFETY, for all of these: the chip is in its loader, and only this uses it.
    check("init", unsafe { ffi::loader_port_init() })?;
    let mut arguments = ConnectArguments { timeout: 100, trials: 10 };
    check("connect", unsafe { esp_loader_connect(&mut arguments) })?;
    if unsafe { esp_loader_get_target() } != ESP32 {
        return check("get_target", ffi::ESP_LOADER_ERROR_UNSUPPORTED_CHIP);
    }
    for (file, offset) in ESP_FILES {
        progress.set_percent(0);
        flash_esp_file(progress, file, offset)?;
    }
    check("finish", unsafe { esp_loader_flash_finish(true) })
}

/// It is fine if there is no such file.
fn flash_esp_file(progress: question::Progress, name: &str, offset: u32) -> Result<(), ()> {
    let path = esp_path(name);
    let Ok(mut file) = std::fs::File::open(&path) else {
        info!("Firmware file does not exist {path}");
        return Ok(());
    };
    progress.set_note(name);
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
        progress.set_percent(percent as _);
        app::draw();
        debug!("{written} {size} {percent}");
    }
}

// ------------------------------------------------------------------- the version

struct Version {
    text: String,
    /// For the page.
    short: String,
    app: [u8; 3],
    receivers: [u8; 2],
    va: u8,
}

/// It is not what is running when the app was started from the SD card, so only
/// trust it for the commit if the versions agree.
fn installed_version() -> String {
    let version = product(ffi::PRODUCT_VERSION);
    let installed = std::fs::read_to_string("/mnt/app/version").unwrap_or_default();
    match installed.lines().next().unwrap_or_default().trim_end_matches('\r') {
        "" => version.to_owned(),
        installed if installed.starts_with(version) => installed.to_owned(),
        installed => format!("{version} (installed: {installed})"),
    }
}

fn installed_app() -> String {
    format!("{} {}", product(ffi::PRODUCT_NAME), installed_version())
}

fn read_version() -> Version {
    const FPGA: u8 = 0x64;
    let version = product(ffi::PRODUCT_VERSION);
    // SAFETY, for both: any thread may read.
    let va = unsafe { ffi::i2c_read(2, FPGA, 0xff) };
    let receivers = unsafe { (&raw const ffi::rx_status).read_volatile() }.map(|receiver| receiver.rx_ver);

    let installed = installed_app();
    let [rx0, rx1] = receivers;
    let text = format!("{installed}  rx0: {rx0}  rx1: {rx1}  va: {va}");
    let rx = if rx0 == rx1 { rx0.to_string() } else { format!("{rx0} / {rx1}") };
    let short = format!("{installed}, RX {rx}, VA {va}");
    info!("{text}");

    Version { text, short, app: short_numbers(version), receivers, va }
}

/// What the ELRS backpack gets, which has one byte for each number. So a year is sent
/// without its century: 27.1.2 for 2027.01.02.
fn short_numbers(version: &str) -> [u8; 3] {
    let mut numbers = version.split('.').map(crate::util::leading_number);
    std::array::from_fn(|_| {
        let number = numbers.next().unwrap_or(0);
        let short = if number >= 1000 { number % 100 } else { number };
        u8::try_from(short).unwrap_or(0)
    })
}

#[test]
fn the_backpack_gets_whole_numbers() {
    assert_eq!(short_numbers("2027.01.02-beta"), [27, 1, 2]);
    assert_eq!(short_numbers("2031.12.31"), [31, 12, 31]);
    assert_eq!(short_numbers("0.1.0-rc1"), [0, 1, 0]);
    assert_eq!(short_numbers("9.5"), [9, 5, 0]);
    // The one that is built now. Nothing of it may be cut off.
    let version = product(ffi::PRODUCT_VERSION);
    let parts: Vec<i32> = version.split('.').map(crate::util::leading_number).collect();
    assert_eq!(parts.len(), 3, "{version}");
    for (part, sent) in parts.into_iter().zip(short_numbers(version)) {
        assert!(part == i32::from(sent) || part == 2000 + i32::from(sent), "{version}: {part} is sent as {sent}");
    }
}

/// Always 0. The backpack also asks for the version.
#[no_mangle]
unsafe extern "C" fn generate_current_version(to: *mut sys_version_t) -> c_int {
    let Version { text, app, receivers, va, .. } = read_version();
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

/// Moves the bar of an update, and the one that waits for the video.
///
/// The bar of an update is moved without LVGL's mutex. That is fine only because
/// the main loop holds it all the time, and waits in `update_monitor_run`: so
/// nobody else draws.
#[no_mangle]
extern "C" fn thread_version(_: *mut c_void) -> *mut c_void {
    let mut estimate = Estimate { percent: 0, starts: [None; 2] };
    for tenths in 0.. {
        let running = RUNNING.lock().unwrap();
        if let Some(Running { is_goggle, progress: shown }) = *running {
            // Not with a script: the partition with our scripts is erased meanwhile.
            let progress = Progress::read(Path::new("/tmp"));
            let percent = estimate.update(&progress, tenths / 10);
            shown.set_percent(if is_goggle { percent } else { progress.vtx });
            app::draw();
        } else {
            // An update that failed never gets to 100. Start the next one from zero.
            estimate.starts = [None; 2];
        }
        drop(running);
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
