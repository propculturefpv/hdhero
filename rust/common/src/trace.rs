//! The pilot's optional DVR trace, `/mnt/extsd/dvr_dbg.log`.
//!
//! Off by default. Best effort and bounded: a caller never waits for the card
//! or for a busy lock. The app writes to the same file from its own process.

use std::collections::VecDeque;
use std::fmt::Arguments;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use crate::time::{now, LocalTime};

const PATH: &str = "/mnt/extsd/dvr_dbg.log";
const QUEUE: usize = 64;
const TEXT: usize = 479;

struct Record {
    when: i64,
    generation: u32,
    text: String,
}

#[derive(Default)]
pub struct Trace {
    queue: Mutex<VecDeque<Record>>,
    /// Odd while tracing is on. Any change makes the queued records stale.
    generation: AtomicU32,
    running: AtomicU32,
    dropped: AtomicU32,
    errors: AtomicU32,
    written: AtomicU32,
}

impl Trace {
    pub fn start(self: &Arc<Self>, path: PathBuf) {
        if self.running.swap(1, SeqCst) != 0 {
            return;
        }
        let trace = self.clone();
        let worker = std::thread::Builder::new().name("trace".into()).spawn(move || trace.work(&path));
        if worker.is_err() {
            self.running.store(0, SeqCst);
            self.errors.fetch_add(1, SeqCst);
        }
    }

    pub fn enabled(&self) -> bool {
        self.generation.load(SeqCst) & 1 == 1
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut queue = self.queue.lock().unwrap();
        if self.enabled() != enabled {
            self.generation.fetch_add(1, SeqCst);
            queue.clear();
        }
    }

    pub fn write(&self, role: &str, message: Arguments) {
        let generation = self.generation.load(SeqCst);
        if generation & 1 == 0 {
            return;
        }
        if self.running.load(SeqCst) == 0 {
            self.dropped.fetch_add(1, SeqCst);
            return;
        }
        let mut text = format!("[{role}] {message}");
        if text.len() > TEXT {
            let mut cut = TEXT - 3;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push_str("...");
        }
        let Ok(mut queue) = self.queue.try_lock() else {
            self.dropped.fetch_add(1, SeqCst);
            return;
        };
        if generation != self.generation.load(SeqCst) {
            // The switch changed while the record was being formatted.
        } else if queue.len() == QUEUE {
            self.dropped.fetch_add(1, SeqCst);
        } else {
            queue.push_back(Record { when: now(), generation, text });
        }
    }

    fn work(&self, path: &Path) {
        let mut reported = (0, 0);
        loop {
            let record = self.queue.lock().unwrap().pop_front();
            match record {
                Some(record) => self.store(path, &record, &mut reported),
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    fn store(&self, path: &Path, record: &Record, reported: &mut (u32, u32)) {
        if record.generation != self.generation.load(SeqCst) {
            return;
        }
        let stamp = LocalTime::at(record.when).stamp();
        let lost = (self.dropped.load(SeqCst), self.errors.load(SeqCst));
        let mut line = String::new();
        if lost != *reported {
            line = format!("{stamp} [trace] dropped={} errors={}\n", lost.0, lost.1);
        }
        line += &format!("{stamp} {}\n", record.text);
        // Open for each record, so that an old descriptor cannot pin a card
        // that was taken out. Never sync: this is not recording data.
        let result = OpenOptions::new().append(true).create(true).open(path).and_then(|mut file| {
            // Opening can take long, and logging may be off by now.
            if record.generation != self.generation.load(SeqCst) {
                return Ok(());
            }
            file.write_all(line.as_bytes())
        });
        if record.generation != self.generation.load(SeqCst) {
            return;
        }
        if result.is_ok() {
            *reported = lost;
            self.written.fetch_add(1, SeqCst);
        } else {
            self.errors.fetch_add(1, SeqCst);
        }
    }
}

fn global() -> &'static Arc<Trace> {
    static TRACE: OnceLock<Arc<Trace>> = OnceLock::new();
    TRACE.get_or_init(Default::default)
}

pub fn start() {
    global().start(PATH.into());
}

pub fn enabled() -> bool {
    global().enabled()
}

pub fn set_enabled(enabled: bool) {
    global().set_enabled(enabled);
}

pub fn write(role: &str, message: Arguments) {
    global().write(role, message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_bounded_and_reports_losses() {
        let dir = std::env::temp_dir().join(format!("trace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("trace.log");
        let trace = Arc::new(Trace::default());

        trace.write("rec", format_args!("disabled"));
        assert_eq!(trace.dropped.load(SeqCst), 0);
        trace.set_enabled(true);
        trace.write("rec", format_args!("no worker yet"));
        assert_eq!(trace.dropped.load(SeqCst), 1);

        trace.running.store(1, SeqCst); // Pretend, so that nothing drains the queue.
        for i in 0..1024 {
            trace.write("rec", format_args!("queued {i}"));
        }
        assert_eq!(trace.queue.lock().unwrap().len(), QUEUE);
        assert_eq!(trace.dropped.load(SeqCst), 1 + 1024 - QUEUE as u32);
        trace.set_enabled(false);
        assert!(trace.queue.lock().unwrap().is_empty());

        trace.set_enabled(true);
        trace.write("rec", format_args!("first {}", "x".repeat(600)));
        trace.running.store(0, SeqCst);
        trace.start(path.clone());
        while trace.written.load(SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[trace] dropped=961 errors=0\n") && text.contains(" [rec] first xxx"));
        assert!(text.ends_with("...\n") && !text.contains("queued"));

        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap(); // Nothing can be written here.
        trace.write("rec", format_args!("unwritable"));
        while trace.errors.load(SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A card that hangs: opening a pipe that nobody reads never returns.
    #[test]
    fn a_stuck_card_never_stops_the_caller() {
        let dir = std::env::temp_dir().join(format!("trace-stuck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pipe");
        let name = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        // SAFETY: a C string.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let trace = Arc::new(Trace::default());
        trace.start(path.clone());
        trace.start(path.clone()); // Once is enough.
        trace.set_enabled(true);
        // The caller drops a record rather than wait for a busy lock, so try until
        // one is queued. Only one: the worker takes no other while it is stuck.
        loop {
            let dropped = trace.dropped.load(SeqCst);
            trace.write("app", format_args!("stale"));
            if trace.dropped.load(SeqCst) == dropped {
                break;
            }
        }
        while !trace.queue.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(50)); // Now the worker is stuck.
        let before = trace.dropped.load(SeqCst);
        let began = std::time::Instant::now();
        for i in 0..1024 {
            trace.write("app", format_args!("queued {i}"));
        }
        assert!(began.elapsed() < Duration::from_secs(1));
        assert_eq!(trace.queue.lock().unwrap().len(), QUEUE);
        assert_eq!(trace.dropped.load(SeqCst) - before, 1024 - QUEUE as u32);
        assert_eq!(trace.written.load(SeqCst), 0);
        trace.set_enabled(false);
        trace.write("app", format_args!("disabled"));
        assert!(!trace.enabled() && trace.queue.lock().unwrap().is_empty());
        trace.set_enabled(true);
        trace.write("app", format_args!("first"));

        let mut reader = std::io::BufReader::new(std::fs::File::open(&path).unwrap());
        let mut read = || {
            let mut line = String::new();
            // Between two records nobody has the pipe open.
            while std::io::BufRead::read_line(&mut reader, &mut line).unwrap() == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            line
        };
        // The stale record is not written, though its file was being opened.
        let lines = [read(), read()];
        assert!(lines[0].contains(" [trace] dropped=") && lines[1].ends_with(" [app] first\n"), "{lines:?}");
        while trace.written.load(SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(trace.written.load(SeqCst), 1);
        std::fs::remove_dir_all(&dir).unwrap();
        trace.set_enabled(false);
        trace.write("app", format_args!("no file for this"));
        assert!(!path.exists());
    }
}
