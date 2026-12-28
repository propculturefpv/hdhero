//! The SD card: format, repair, and clear it.
//!
//! The card is also repaired after the start and when another one is put in, by
//! a thread that ends when it is done. Formatting keeps the whole menu waiting.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use super::app::{self, save_setting, setting};
use super::look;
use super::menu::{Page, StartUp};
use super::widgets::{self, Choice, Rows};
use crate::ffi;
use crate::language::tr;
use crate::log::info;
use crate::lvgl::{Grid, Lock, Object, Timer, LAST};
use crate::shared::Shared;

const LOGGING_ROW: usize = 0;
const FORMAT_ROW: usize = 1;
const REPAIR_ROW: usize = 2;
const CLEAR_ROW: usize = 3;
const BACK_ROW: usize = 4;
const NOTE_ROW: usize = 5;

pub static PAGE: Page = Page {
    enter: cancel,
    leave,
    turn,
    click,
    start_up: Some(StartUp { order: 50, run: repair_at_start }),
    ..Page::new("Storage", &ROWS, create)
};
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 106, 106, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 26, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 160, 160, 160, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 40, LAST] }
};

/// The rows that do something to the card.
const ACTIONS: [(usize, &str); 3] =
    [(FORMAT_ROW, "Format SD Card"), (REPAIR_ROW, "Repair SD Card"), (CLEAR_ROW, "Clear DVR Folder")];

/// How far one of them is. The pilot has to confirm each.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Idle,
    Asked,
    Running,
    Done,
}

#[derive(Clone, Copy)]
struct Labels {
    /// In the order of `ACTIONS`.
    actions: [Object; 3],
    note: Object,
    result: Object,
}

static LOGGING: Choice = Choice::new();
static LABELS: Shared<Labels> =
    Shared::new(Labels { actions: [Object::NONE; 3], note: Object::NONE, result: Object::NONE });
static STEPS: Shared<[Step; 3]> = Shared::new([Step::Idle; 3]);
static IS_RESULT_SHOWN: AtomicBool = AtomicBool::new(false);
/// Someone else uses the card.
static IS_LOCKED: AtomicBool = AtomicBool::new(false);
static IS_REPAIRING: AtomicBool = AtomicBool::new(false);
static IS_FORMATTING: AtomicBool = AtomicBool::new(false);
/// By the thread, also when it found nothing to do.
static WAS_CHECKED: AtomicBool = AtomicBool::new(false);
static IS_THREAD_REPAIRING: AtomicBool = AtomicBool::new(false);

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Storage"));
    let content = widgets::content(section, &GRID, &ROWS);
    LOGGING.create(content, tr("Logging"), &[tr("On"), tr("Off")], LOGGING_ROW as _);
    LOGGING.select(i32::from(!setting!(storage.logging)));
    let actions = ACTIONS.map(|(row, name)| widgets::label(content, tr(name), 1, row as _, 3));
    widgets::back(content, BACK_ROW);
    let note = widgets::note(content, "", NOTE_ROW);
    let result = widgets::message_box(tr("Status"), tr("None"));
    result.show(false);
    LABELS.set(Labels { actions, note, result });
    update_rows();
    page
}

fn lock_rows(locked: bool) {
    IS_LOCKED.store(locked, Relaxed);
    for row in LOGGING_ROW..BACK_ROW {
        ROWS.allow(row, !locked);
    }
    LOGGING.enable(!locked);
    for action in LABELS.get().actions {
        action.enable(!locked);
    }
}

/// The card cannot be touched while the app runs from it.
fn update_rows() {
    let (develop, app) = (text(ffi::DEVELOP_SCRIPT), text(ffi::APP_BIN_FILE));
    let all_disabled = tr("All storage options are disabled");
    let reason = if setting!(storage.selftest) {
        Some(format!("{},{all_disabled}.", tr("Self-Test is enabled")))
    } else if Path::new(develop).exists() || Path::new(app).exists() {
        let detected = tr("Detected files being accessed by SD Card");
        let remove = tr("Remove the following files from the SD Card and try again");
        Some(format!("{detected}, {all_disabled}.\n{remove}:\n{develop}\n{app}"))
    } else {
        None
    };
    LABELS.get().note.set_text(reason.as_deref().unwrap_or_default());
    lock_rows(reason.is_some());
}

/// A text of the C side, without the zero at its end.
fn text(text: &'static [u8]) -> &'static str {
    std::str::from_utf8(text).unwrap_or_default().trim_end_matches('\0')
}

fn cancel() {
    STEPS.set([Step::Idle; 3]);
    for (label, (_, name)) in LABELS.get().actions.into_iter().zip(ACTIONS) {
        label.set_text(tr(name));
    }
}

fn show_result(title: &str, message: &str, exit: &str) {
    let result = LABELS.get().result;
    result.message_title().set_text(tr(title));
    result.message_text().set_text(&format!("{}.\n{}.", tr(message), tr(exit)));
    result.show(true);
    IS_RESULT_SHOWN.store(true, Relaxed);
    ROWS.set_count(0);
}

fn close_result() {
    LABELS.get().result.show(false);
    IS_RESULT_SHOWN.store(false, Relaxed);
    ROWS.set_count(BACK_ROW + 1);
}

fn leave() {
    close_result();
    cancel();
}

fn turn(_: u8) {
    if !STEPS.get().contains(&Step::Running) && !IS_RESULT_SHOWN.load(Relaxed) {
        cancel();
    }
}

fn click(row: usize) {
    if IS_RESULT_SHOWN.load(Relaxed) {
        close_result();
    } else if row >= BACK_ROW {
        cancel();
    } else if IS_LOCKED.load(Relaxed) {
        // Nothing can be changed.
    } else if row == LOGGING_ROW {
        let is_on = LOGGING.select_next() == 0;
        // SAFETY, for all of this: LVGL's mutex is held.
        unsafe { ffi::dvr_trace_set_enabled(is_on) };
        save_setting!(storage.logging = is_on);
        let is_open = unsafe { ffi::log_file_opened() };
        if is_on && !is_open {
            unsafe { ffi::settings_open_app_log() };
        } else if !is_on && is_open {
            unsafe { ffi::log_file_close() };
        }
    } else {
        click_action(row - FORMAT_ROW);
    }
}

fn click_action(action: usize) {
    let (row, name) = ACTIONS[action];
    let label = LABELS.get().actions[action];
    let show = |color: &str, text: &str| label.set_text(&format!("{} #{color} {}#", tr(name), text));
    let set_step = |step| STEPS.update(|steps| steps[action] = step);
    if STEPS.get()[action] == Step::Idle {
        set_step(Step::Asked);
        let color = if row == CLEAR_ROW { "FF0000" } else { "FFFF00" };
        show(color, &format!("{}...", tr("Click to confirm or Scroll to cancel")));
        return;
    }
    set_step(Step::Running);
    match row {
        FORMAT_ROW => {
            Timer::once(1000, || {
                show_result("SD Card Format Status", format_card(), "Press click to exit");
                cancel();
            });
            show("FF0000", &format!("{}...", tr("Formatting")));
        }
        REPAIR_ROW => {
            Timer::once(1000, || {
                show_result("SD Card Repair Status", repair_card(), "Press click to exit.");
                cancel();
            });
            show("FF0000", &format!("{}...", tr("Repairing")));
        }
        _ => {
            show("FF0000", &format!("{}...", tr("Removing")));
            app::draw();
            info!("Clear dvr folder");
            app::execute(&format!("rm -rf {}{}/*", text(ffi::REC_diskPATH), text(ffi::REC_packPATH)));
            show("FFFF00", tr("Done"));
            info!("Clear done");
            set_step(Step::Done);
            // SAFETY: a plain flag.
            unsafe { (&raw mut ffi::g_sdcard_det_req).write_volatile(true) };
        }
    }
}

/// Look once a second, this many times.
fn wait(times: u32, is_ready: impl Fn() -> bool) {
    for _ in 1..times {
        if is_ready() {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Run a script that writes `/tmp/NAME.log` when it starts and
/// `/tmp/NAME.result` when it is done. The app's own log is on the card, so
/// that is closed until `then` is over.
fn run_script<T>(script: &str, name: &str, then: impl FnOnce(Result<i32, &'static str>) -> T) -> T {
    // SAFETY, for all of this: any thread may call these.
    let had_log = unsafe { ffi::log_file_opened() };
    if had_log {
        unsafe { ffi::log_file_close() };
    }
    let log = format!("/tmp/{name}.log");
    let result = format!("/tmp/{name}.result");
    let _ = std::fs::remove_file(&result);
    app::execute(&format!("/mnt/app/script/{script}.sh > /tmp/{script}.log 2>&1 &"));
    wait(5, || Path::new(&log).exists());
    wait(60, || Path::new(&result).exists());
    let answer = then(read_result(&result));
    if had_log && setting!(storage.selftest) {
        unsafe { ffi::log_file_open(ffi::SELF_TEST_FILE.as_ptr().cast()) };
    } else if had_log {
        unsafe { ffi::settings_open_app_log() };
    }
    answer
}

/// The exit code that a script has written, or what to tell the pilot.
fn read_result(path: &str) -> Result<i32, &'static str> {
    let text = std::fs::read_to_string(path).map_err(|_| "Failed to access results")?;
    let text = text.trim_ascii_start();
    let digits = text.trim_start_matches(['-', '+']);
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return Err("Failed to extract results");
    }
    Ok(crate::util::leading_number(text))
}

/// Says how it went.
fn format_card() -> &'static str {
    // SAFETY, for all of this: LVGL's mutex is held.
    if !unsafe { ffi::sdcard_inserted() } {
        return "Please insert a SD Card";
    }
    // The card goes away and comes back meanwhile. Nobody may repair it then.
    IS_FORMATTING.store(true, Relaxed);
    let message = run_script("formatsd", "mkfs", |result| {
        unsafe {
            super::playback::forget_clips();
            ffi::sdcard_update_free_size();
        }
        match result {
            Ok(0) => "Format was successful",
            Ok(_) => "Format has failed",
            Err(message) => message,
        }
    });
    IS_FORMATTING.store(false, Relaxed);
    message
}

/// Says how it went.
fn repair_card() -> &'static str {
    // SAFETY, for both: any thread may ask.
    let is_mounted = || unsafe { ffi::sdcard_mounted() };
    if !is_mounted() {
        return "Please insert a SD Card";
    }
    IS_REPAIRING.store(true, Relaxed);
    let message = run_script("chkfixsd", "fsck", |result| {
        wait(10, is_mounted);
        if result.is_ok() {
            app::execute("mkdir /mnt/extsd/FSCK; mv /mnt/extsd/FSCK*.REC /mnt/extsd/FSCK/");
        }
        match result {
            Ok(0) => "Filesystem is OK",
            Ok(1) => "Filesystem was modified and fixed",
            Ok(_) => "The card could not be repaired",
            Err(message) => message,
        }
    });
    IS_REPAIRING.store(false, Relaxed);
    message
}

fn repair_at_start(done: extern "C" fn()) {
    page_storage_init_auto_sd_repair();
    // SAFETY: the thread that looks after the card calls it once, later.
    unsafe { (&raw mut ffi::sdcard_ready_cb).write_volatile(Some(done)) };
}

/// A card was put in, or was there at the start.
#[no_mangle]
extern "C" fn page_storage_init_auto_sd_repair() {
    update_rows();
    if IS_LOCKED.load(Relaxed) {
        WAS_CHECKED.store(true, Relaxed);
    } else if !IS_THREAD_REPAIRING.load(Relaxed) {
        let _ = std::thread::Builder::new().spawn(repair_if_needed);
    }
}

fn repair_if_needed() {
    if IS_LOCKED.load(Relaxed) {
        return;
    }
    WAS_CHECKED.store(true, Relaxed);
    // A card that was removed properly has nothing to repair, and the check takes
    // long. The pilot can still ask for it.
    // SAFETY: any thread may ask.
    if !unsafe { ffi::sdcard_filesystem_dirty() } {
        info!("SD filesystem clean - automatic integrity check skipped");
        return;
    }
    IS_THREAD_REPAIRING.store(true, Relaxed);
    let lock = Lock::new();
    lock_rows(true);
    let is_active = tr("SD Card integrity check is active");
    let wait = tr("controls are disabled until process has completed");
    LABELS.get().note.set_text(&format!("{is_active}, {wait}."));
    drop(lock);

    repair_card();

    let lock = Lock::new();
    lock_rows(false);
    LABELS.get().note.set_text("");
    drop(lock);
    IS_THREAD_REPAIRING.store(false, Relaxed);
}

#[no_mangle]
extern "C" fn page_storage_was_sd_repair_invoked() -> bool {
    WAS_CHECKED.load(Relaxed)
}

#[no_mangle]
extern "C" fn page_storage_is_sd_repair_active() -> bool {
    IS_REPAIRING.load(Relaxed)
}

#[no_mangle]
extern "C" fn page_storage_is_sd_format_active() -> bool {
    IS_FORMATTING.load(Relaxed)
}
