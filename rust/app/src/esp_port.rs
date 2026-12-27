//! What `lib/esp-loader` needs to write new firmware to the ESP32: the serial
//! port, the two pins and a clock.

use std::os::fd::RawFd;
use std::sync::atomic::{AtomicI32, AtomicI64, Ordering::Relaxed};
use std::time::Duration;

use crate::driver::{gpio, uart};
use crate::ffi::{self, esp_loader_error_t};
use crate::log::error;

static PORT: AtomicI32 = AtomicI32::new(-1);
static DEADLINE: AtomicI64 = AtomicI64::new(0);

/// The time that this program has used the processor for, in microseconds. All
/// limits in the library were tried out with this clock. It is slower than a real
/// one, so they are longer than they look.
fn clock() -> i64 {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the pointer is valid.
    unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) };
    i64::from(time.tv_sec) * 1_000_000 + i64::from(time.tv_nsec) / 1000
}

#[no_mangle]
extern "C" fn loader_port_delay_ms(ms: u32) {
    std::thread::sleep(Duration::from_millis(ms.into()));
}

/// The ESP32 looks at BOOT0 when it starts.
#[no_mangle]
extern "C" fn loader_port_enter_bootloader() {
    gpio::set(ffi::GPIO_ESP32_EN, false);
    gpio::set(ffi::GPIO_ESP32_BOOT0, false);
    loader_port_delay_ms(100);
    gpio::set(ffi::GPIO_ESP32_BOOT0, false);
    gpio::set(ffi::GPIO_ESP32_EN, true);
    loader_port_delay_ms(100);
}

#[no_mangle]
extern "C" fn loader_port_reset_target() {
    gpio::set(ffi::GPIO_ESP32_EN, false);
    gpio::set(ffi::GPIO_ESP32_BOOT0, true);
    loader_port_delay_ms(100);
    gpio::set(ffi::GPIO_ESP32_EN, true);
}

#[no_mangle]
extern "C" fn loader_port_start_timer(ms: u32) {
    DEADLINE.store(clock() + i64::from(ms) * 1000, Relaxed);
}

#[no_mangle]
extern "C" fn loader_port_remaining_time() -> u32 {
    ((DEADLINE.load(Relaxed) - clock()) / 1000).max(0) as u32
}

#[no_mangle]
unsafe extern "C" fn loader_port_serial_write(data: *const u8, size: u16, _timeout: u32) -> esp_loader_error_t {
    // SAFETY: the caller passes this many bytes.
    match unsafe { libc::write(PORT.load(Relaxed), data.cast(), size.into()) } {
        ..0 => ffi::ESP_LOADER_ERROR_FAIL,
        written if (written as usize) < usize::from(size) => ffi::ESP_LOADER_ERROR_TIMEOUT,
        _ => ffi::ESP_LOADER_SUCCESS,
    }
}

/// Read one byte, and wait for it until the timer ends.
fn read_byte(port: RawFd) -> Result<u8, esp_loader_error_t> {
    let mut poll = libc::pollfd { fd: port, events: libc::POLLIN, revents: 0 };
    // SAFETY: one descriptor.
    match unsafe { libc::poll(&mut poll, 1, loader_port_remaining_time() as i32) } {
        0 => return Err(ffi::ESP_LOADER_ERROR_TIMEOUT),
        ..0 => return Err(ffi::ESP_LOADER_ERROR_FAIL),
        _ => {}
    }
    let mut byte = [0];
    match uart::read(port, &mut byte) {
        Ok(1..) => Ok(byte[0]),
        Ok(0) => Err(ffi::ESP_LOADER_ERROR_TIMEOUT),
        Err(_) => Err(ffi::ESP_LOADER_ERROR_FAIL),
    }
}

#[no_mangle]
unsafe extern "C" fn loader_port_serial_read(data: *mut u8, size: u16, _timeout: u32) -> esp_loader_error_t {
    for index in 0..usize::from(size) {
        match read_byte(PORT.load(Relaxed)) {
            // SAFETY: the caller passes room for this many bytes.
            Ok(byte) => unsafe { data.add(index).write(byte) },
            Err(error) => return error,
        }
    }
    ffi::ESP_LOADER_SUCCESS
}

fn set_speed(speed: u32) -> bool {
    let result = uart::set_options(PORT.load(Relaxed), speed as i32, 8, b'N', 1);
    if let Err(error) = &result {
        error!("ESP32 port at {speed}: {error}");
    }
    result.is_ok()
}

/// Always a success: if the port does not work, the first answer is missing.
#[no_mangle]
extern "C" fn loader_port_init() -> esp_loader_error_t {
    match uart::open(3) {
        Ok(port) => {
            PORT.store(port, Relaxed);
            set_speed(230_400);
        }
        Err(error) => error!("ESP32 port: {error}"),
    }
    ffi::ESP_LOADER_SUCCESS
}

#[no_mangle]
extern "C" fn loader_port_close() {
    let port = PORT.swap(-1, Relaxed);
    if port >= 0 {
        uart::uart_close(port);
    }
}

#[no_mangle]
extern "C" fn loader_port_change_baudrate(speed: u32) -> esp_loader_error_t {
    if set_speed(speed) {
        ffi::ESP_LOADER_SUCCESS
    } else {
        ffi::ESP_LOADER_ERROR_FAIL
    }
}
