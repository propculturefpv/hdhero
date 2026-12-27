//! The serial ports. In the emulator each is a pair of sockets, with a fake
//! device on the other end.

use std::ffi::{c_char, c_int};
use std::io;

#[cfg(not(feature = "emulator"))]
pub use port::{open, set_options};

#[cfg(feature = "emulator")]
pub use emulated::{open, set_options};

#[cfg(not(feature = "emulator"))]
mod port {
    use std::fs::OpenOptions;
    use std::io;
    use std::os::fd::{AsRawFd, IntoRawFd, RawFd};

    pub fn open(port: i32) -> io::Result<RawFd> {
        let file = OpenOptions::new().read(true).write(true).open(format!("/dev/ttyS{port}"))?;
        let _ = set_options(file.as_raw_fd(), 115_200, 8, b'N', 1);
        Ok(file.into_raw_fd())
    }

    /// Raw bytes: no line editing, no conversion. Reads never wait.
    pub fn set_options(fd: RawFd, speed: i32, bits: i32, parity: u8, stop: i32) -> io::Result<()> {
        let mut flags = libc::CLOCAL | libc::CREAD;
        let mut input = 0;
        match bits {
            7 => flags |= libc::CS7,
            8 => flags |= libc::CS8,
            _ => {}
        }
        match parity {
            b'O' => {
                flags |= libc::PARENB | libc::PARODD;
                input = libc::INPCK | libc::ISTRIP;
            }
            b'E' => {
                flags |= libc::PARENB;
                input = libc::INPCK | libc::ISTRIP;
            }
            _ => {}
        }
        if stop == 2 {
            flags |= libc::CSTOPB;
        }
        let speed = match speed {
            2400 => libc::B2400,
            4800 => libc::B4800,
            115_200 => libc::B115200,
            230_400 => libc::B230400,
            460_800 => libc::B460800,
            _ => libc::B9600,
        };
        // SAFETY: zeros are a valid termios, and all pointers are valid.
        unsafe {
            let mut old: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut old) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut new: libc::termios = std::mem::zeroed();
            new.c_cflag = flags;
            new.c_iflag = input;
            libc::cfsetispeed(&mut new, speed);
            libc::cfsetospeed(&mut new, speed);
            libc::tcflush(fd, libc::TCIFLUSH);
            if libc::tcsetattr(fd, libc::TCSANOW, &new) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

#[cfg(feature = "emulator")]
mod emulated {
    use std::ffi::c_int;
    use std::io;
    use std::os::fd::{IntoRawFd, RawFd};
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

    static DEVICES: [AtomicI32; 4] = [const { AtomicI32::new(-1) }; 4];

    pub fn open(port: i32) -> io::Result<RawFd> {
        let device = usize::try_from(port).ok().and_then(|port| DEVICES.get(port)).ok_or(io::ErrorKind::NotFound)?;
        let (app, other) = UnixStream::pair()?;
        device.store(other.into_raw_fd(), Relaxed);
        Ok(app.into_raw_fd())
    }

    pub fn set_options(_fd: RawFd, _speed: i32, _bits: i32, _parity: u8, _stop: i32) -> io::Result<()> {
        Ok(())
    }

    /// The end that a fake device reads and writes, or -1.
    #[no_mangle]
    extern "C" fn uart_emu_peer_fd(port: c_int) -> c_int {
        usize::try_from(port).ok().and_then(|port| DEVICES.get(port)).map_or(-1, |device| device.load(Relaxed))
    }
}

/// -1 if the port cannot be opened.
#[no_mangle]
pub extern "C" fn uart_open(port: c_int) -> c_int {
    open(port).unwrap_or(-1)
}

#[no_mangle]
extern "C" fn uart_set_opt(fd: c_int, speed: c_int, bits: c_int, parity: c_char, stop: c_int) -> c_int {
    set_options(fd, speed, bits, parity as u8, stop).map_or(-1, |()| 0)
}

/// 0 bytes means that nothing has arrived.
pub fn read(fd: c_int, data: &mut [u8]) -> io::Result<usize> {
    // SAFETY: the buffer is valid. A bad descriptor is an error, no more.
    let n = unsafe { libc::read(fd, data.as_mut_ptr().cast(), data.len()) };
    usize::try_from(n).map_err(|_| io::Error::last_os_error())
}

/// The chips expect one byte at a time.
pub fn write_each(fd: c_int, data: &[u8]) {
    for byte in data {
        // SAFETY: the pointer is valid for one byte.
        unsafe { libc::write(fd, (byte as *const u8).cast(), 1) };
    }
}

pub fn write(fd: c_int, data: &[u8]) {
    // SAFETY: the buffer is valid. A bad descriptor is an error, no more.
    unsafe { libc::write(fd, data.as_ptr().cast(), data.len()) };
}

#[no_mangle]
unsafe extern "C" fn uart_read(fd: c_int, data: *mut u8, length: c_int) -> c_int {
    // SAFETY: the caller passes a buffer of this length.
    unsafe { libc::read(fd, data.cast(), length as usize) as c_int }
}

#[no_mangle]
unsafe extern "C" fn uart_write(fd: c_int, data: *const u8, length: c_int) -> c_int {
    // SAFETY: the caller passes a buffer of this length.
    unsafe { libc::write(fd, data.cast(), length as usize) as c_int }
}

#[no_mangle]
extern "C" fn uart_write_byte(fd: c_int, byte: u8) -> c_int {
    // SAFETY: the pointer is valid for one byte.
    unsafe { libc::write(fd, (&raw const byte).cast(), 1) as c_int }
}

#[no_mangle]
pub extern "C" fn uart_close(fd: c_int) {
    // SAFETY: the caller gives up a descriptor that uart_open gave it.
    unsafe { libc::close(fd) };
}
