//! Keeps the Wi-Fi chip awake. When it saves power it misses most of what goes to
//! everyone in the network, and the questions "who has this address?" and "who is
//! hdzero.local?" are such messages. Then nobody finds the goggles any more, although
//! they are connected.
//!
//! This is `iw dev wlan0 set power_save off`; the goggles do not have `iw`.

use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::fd::{AsRawFd, FromRawFd};

// From linux/netlink.h and linux/genetlink.h.
const ERROR: u16 = 2;
const REQUEST: u16 = 1;
const ACKNOWLEDGE: u16 = 4;
/// Lengths of the two headers.
const MESSAGE: usize = 16;
const GENERIC: usize = 4;
/// The family that knows the numbers of the others.
const CONTROL: u16 = 16;
const GET_FAMILY: u8 = 3;
const FAMILY_ID: u16 = 1;
const FAMILY_NAME: u16 = 2;
// From linux/nl80211.h.
const SET_POWER_SAVE: u8 = 61;
const INTERFACE: u16 = 3;
const POWER_SAVE: u16 = 93;
const OFF: u32 = 0;

/// Only a station can save power, so this fails for goggles that have their own network.
pub fn stay_awake(interface: &str) -> Result<()> {
    let number: u32 = std::fs::read_to_string(format!("/sys/class/net/{interface}/ifindex"))?
        .trim()
        .parse()
        .map_err(|_| ErrorKind::InvalidData)?;
    let mut socket = open()?;
    let family = family(&mut socket, "nl80211")?;
    let wanted = [(INTERFACE, &number.to_ne_bytes()[..]), (POWER_SAVE, &OFF.to_ne_bytes())];
    ask(&mut socket, &message(family, REQUEST | ACKNOWLEDGE, SET_POWER_SAVE, &wanted)).map(drop)
}

fn open() -> Result<File> {
    // SAFETY: the new socket belongs to the `File` from the start.
    let socket = unsafe {
        let socket = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_GENERIC);
        if socket < 0 {
            return Err(Error::last_os_error());
        }
        File::from_raw_fd(socket)
    };
    let patience = libc::timeval { tv_sec: 2, tv_usec: 0 };
    // SAFETY: the value is valid during the call, with its size.
    unsafe {
        let (value, size) = ((&raw const patience).cast(), size_of_val(&patience) as _);
        libc::setsockopt(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_RCVTIMEO, value, size);
    }
    Ok(socket)
}

fn family(socket: &mut File, name: &str) -> Result<u16> {
    let name = [name.as_bytes(), b"\0"].concat();
    let answer = ask(socket, &message(CONTROL, REQUEST, GET_FAMILY, &[(FAMILY_NAME, &name)]))?;
    value_of(&answer, FAMILY_ID).ok_or(ErrorKind::InvalidData.into())
}

fn message(family: u16, flags: u16, command: u8, values: &[(u16, &[u8])]) -> Vec<u8> {
    let mut out = vec![0; 4];
    out.extend([family, flags].iter().flat_map(|number| number.to_ne_bytes()));
    out.extend([0; 8]); // Number and sender: there is only one question at a time.
    out.extend([command, 0, 0, 0]);
    for (kind, value) in values {
        out.extend([value.len() as u16 + 4, *kind].iter().flat_map(|number| number.to_ne_bytes()));
        out.extend(*value);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let length = out.len() as u32;
    out[..4].copy_from_slice(&length.to_ne_bytes());
    out
}

fn ask(socket: &mut File, question: &[u8]) -> Result<Vec<u8>> {
    socket.write_all(question)?;
    let mut answer = vec![0; 8192];
    let length = socket.read(&mut answer)?;
    answer.truncate(length);
    match problem(&answer) {
        Some(0) | None => Ok(answer),
        Some(code) => Err(Error::from_raw_os_error(-code)),
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

/// What an answer of the kind "error" says. 0 is none.
fn problem(answer: &[u8]) -> Option<i32> {
    let code = answer.get(MESSAGE..MESSAGE + 4)?;
    (u16_at(answer, 4)? == ERROR).then(|| i32::from_ne_bytes(code.try_into().unwrap_or_default()))
}

fn value_of(answer: &[u8], wanted: u16) -> Option<u16> {
    let mut at = MESSAGE + GENERIC;
    loop {
        let (length, kind) = (u16_at(answer, at)?, u16_at(answer, at + 2)?);
        if kind == wanted {
            return u16_at(answer, at + 4);
        }
        at += usize::from(length.max(4)).next_multiple_of(4);
    }
}

#[test]
fn messages() {
    let question = message(CONTROL, REQUEST, GET_FAMILY, &[(FAMILY_NAME, b"nl80211\0"), (FAMILY_ID, &[7, 7])]);
    assert_eq!(question.len(), 40);
    assert_eq!(question[..4], 40_u32.to_ne_bytes());
    assert_eq!(value_of(&question, FAMILY_ID), Some(0x0707));
    assert_eq!(value_of(&question, 9), None);
    assert_eq!(problem(&question), None);
    let refused = [&20_u32.to_ne_bytes()[..], &ERROR.to_ne_bytes(), &[0; 10], &(-95_i32).to_ne_bytes()].concat();
    assert_eq!(problem(&refused), Some(-95));
}

/// The kernel of the computer that runs the tests understands the questions.
#[cfg(target_os = "linux")]
#[test]
fn the_kernel_answers() {
    assert_eq!(family(&mut open().unwrap(), "nlctrl").unwrap(), CONTROL);
    assert_eq!(stay_awake("nothing").unwrap_err().kind(), ErrorKind::NotFound);
    // `lo` is no Wi-Fi, or there is no nl80211 at all.
    let refused = stay_awake("lo").unwrap_err();
    assert!(refused.raw_os_error().is_some(), "{refused}");
}
