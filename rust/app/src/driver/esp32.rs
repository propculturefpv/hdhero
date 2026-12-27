//! The ESP32, which runs the ExpressLRS backpack. The app talks MSP with it.

use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use super::{gpio, uart};
use crate::ffi;
use crate::log::{debug, error, info};

struct Running {
    fd: c_int,
    stop: Arc<AtomicBool>,
    reader: JoinHandle<()>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
/// Someone waits for the reader to end.
static STOPPING: AtomicBool = AtomicBool::new(false);

/// Whether the reader should give up what it waits for. The thread that switches
/// the ESP32 off may hold the very lock.
pub fn is_stopping() -> bool {
    STOPPING.load(Relaxed)
}

#[no_mangle]
pub extern "C" fn enable_esp32() {
    let mut running = RUNNING.lock().unwrap();
    if running.is_some() {
        return;
    }
    let fd = uart::uart_open(3);
    if fd == -1 {
        return;
    }
    info!("ESP32: power on");
    gpio::set(ffi::GPIO_ESP32_EN, false);
    gpio::set(ffi::GPIO_ESP32_BOOT0, true);
    let stop = Arc::new(AtomicBool::new(false));
    let reader = std::thread::spawn({
        let stop = stop.clone();
        move || listen(fd, &stop)
    });
    super::sleep_us(50_000);
    gpio::set(ffi::GPIO_ESP32_EN, true);
    // SAFETY: only stores the number.
    unsafe { ffi::esp32_handler_set_uart(fd as u32) };
    *running = Some(Running { fd, stop, reader });
}

#[no_mangle]
pub extern "C" fn disable_esp32() {
    // The reader may be in a handler that wants to call these functions, so do
    // not hold the lock while it finishes.
    let Some(Running { fd, stop, reader }) = RUNNING.lock().unwrap().take() else { return };
    info!("ESP32: power off");
    gpio::set(ffi::GPIO_ESP32_EN, false);
    stop.store(true, Relaxed);
    STOPPING.store(true, Relaxed);
    let _ = reader.join();
    STOPPING.store(false, Relaxed);
    uart::uart_close(fd);
}

fn listen(fd: c_int, stop: &AtomicBool) {
    let mut bytes = [0; 128];
    let mut line = Vec::new();
    while !stop.load(Relaxed) {
        let mut wait = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid entry.
        match unsafe { libc::poll(&mut wait, 1, 100) } {
            // SAFETY: this is the thread it expects.
            0 => unsafe { ffi::esp32_handler_timeout() },
            1.. => match uart::read(fd, &mut bytes) {
                // Ready, but nothing there: the port is gone.
                Ok(0) => super::sleep_us(100_000),
                Ok(n) => bytes[..n].iter().for_each(|&byte| handle(byte, &mut line)),
                Err(e) => return error!("ESP32: {e}"),
            },
            _ => {
                let e = std::io::Error::last_os_error();
                if e.kind() != std::io::ErrorKind::Interrupted {
                    return error!("ESP32: {e}");
                }
            }
        }
    }
}

/// What is not part of an MSP packet is text for the log.
fn handle(byte: u8, line: &mut Vec<u8>) {
    // SAFETY: only the reader thread calls it.
    let used = unsafe { ffi::esp32_handler_process_byte(byte) };
    if !used {
        line.push(byte);
    }
    if !line.is_empty() && (used || byte == b'\n' || line.len() == 80) {
        debug!("[ESP] {}", String::from_utf8_lossy(line).trim_ascii_end());
        line.clear();
    }
}
