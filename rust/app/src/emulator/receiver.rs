//! Pretends to be the two DM5680 receivers, at the far end of their serial ports.
//! The app asks them for their version, whether there is a channel, and how good
//! the signal is. All else needs no answer.
//!
//! - to a receiver: `AA 55 length command data...`
//! - from a receiver: `CC 33 length command data...`

use std::ffi::c_int;

use crate::driver::uart;
use crate::log::info;

/// As `uart_init` opens them.
const PORTS: [c_int; 2] = [1, 2];

const VERSION: u8 = 0x0f;
/// Two antennas, then how much arrives in percent, then a status.
const SIGNAL: [u8; 4] = [90, 88, 100, 0];
const TRANSMITTER: [u8; 3] = [1, 1, 1];

pub fn start() {
    let mut count = 0;
    for port in PORTS {
        let fd = uart::far_end(port);
        if fd >= 0 && std::thread::Builder::new().spawn(move || serve(fd)).is_ok() {
            count += 1;
        }
    }
    info!("mock receiver attached on {count} UART(s) (version, valid channel, RSSI)");
}

fn answer(command: u8) -> Option<Vec<u8>> {
    let with_sum = |data: &[u8]| {
        let sum = data.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        [&[command], data, &[sum]].concat()
    };
    match command {
        0x01 => Some(vec![command, VERSION]),
        0x11 => Some(vec![command, super::world::has_picture().into()]),
        0x12 => Some(with_sum(&SIGNAL)),
        0x14 => Some(with_sum(&TRANSMITTER)),
        _ => None,
    }
}

enum Expects {
    Start,
    SecondStart,
    Length,
    Command { length: u8 },
    Data { length: u8 },
}

/// Waits without using the processor, as with a real port.
fn serve(fd: c_int) {
    let mut expects = Expects::Start;
    let mut buffer = [0; 128];
    loop {
        let data = match uart::read(fd, &mut buffer) {
            Ok(0) => return, // The app closed it.
            Ok(n) => &buffer[..n],
            Err(_) => {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            }
        };
        for &byte in data {
            expects = match expects {
                Expects::Start if byte == 0xaa => Expects::SecondStart,
                Expects::SecondStart if byte == 0x55 => Expects::Length,
                Expects::Start | Expects::SecondStart => Expects::Start,
                Expects::Length if byte > 0 => Expects::Command { length: byte },
                Expects::Command { length } => {
                    if let Some(answer) = answer(byte) {
                        uart::write(fd, &[&[0xcc, 0x33, answer.len() as u8], &answer[..]].concat());
                    }
                    if length > 1 {
                        Expects::Data { length: length - 1 }
                    } else {
                        Expects::Start
                    }
                }
                Expects::Data { length } if length > 1 => Expects::Data { length: length - 1 },
                Expects::Length | Expects::Data { .. } => Expects::Start,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;

    #[test]
    fn answers_questions_only() {
        let (mut app, receiver) = UnixStream::pair().unwrap();
        let thread = std::thread::spawn(move || super::serve(receiver.as_raw_fd()));
        // Noise, a fan speed whose data looks like a question, and an empty command.
        app.write_all(&[0xaa, 1, 0xaa, 0x55, 4, 2, 0xaa, 0x55, 1, 0xaa, 0x55, 0]).unwrap();
        for command in [0x01, 0x11, 0x12, 0x14] {
            app.write_all(&[0xaa, 0x55, 1, command]).unwrap();
        }
        app.shutdown(std::net::Shutdown::Write).unwrap();
        thread.join().unwrap();
        let mut got = Vec::new();
        app.read_to_end(&mut got).unwrap();
        let expected = [
            &[0xcc, 0x33, 2, 0x01, 0x0f][..],
            &[0xcc, 0x33, 2, 0x11, 1],
            &[0xcc, 0x33, 6, 0x12, 90, 88, 100, 0, 22],
            &[0xcc, 0x33, 5, 0x14, 1, 1, 1, 3],
        ];
        assert_eq!(got, expected.concat());
    }
}
