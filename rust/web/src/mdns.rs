//! Answers when someone in the network asks for `hdzero.local`: multicast DNS, as in
//! RFC 6762, with a single name that has a single address.

use std::io::{Error, ErrorKind, Result};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd};
use std::time::{Duration, Instant};

use hdhero_common::{debug, warning};

const NAME: &str = "hdzero";
const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const PORT: u16 = 5353;

const A: u16 = 1;
const AAAA: u16 = 28;
/// Says which kinds of records there are, so that nobody waits for others.
const NSEC: u16 = 47;
const ANY: u16 = 255;
const INTERNET: u16 = 1;
/// Forget what you knew about this name.
const FLUSH: u16 = 0x8000;
const ANSWER: u16 = 0x8400;
/// How long others may keep an answer, in seconds.
const KEEP: u32 = 120;

/// The address can change or go away at any time.
const LOOK_AGAIN: Duration = Duration::from_secs(2);
const PROBES: u32 = 3;
const PROBE_WAIT: Duration = Duration::from_millis(250);

/// Ends only with an error.
pub fn run(address: impl Fn() -> Option<Ipv4Addr>, mut on_name: impl FnMut(&str)) -> Result<()> {
    let mut number = 1;
    loop {
        let Some(own) = address() else {
            std::thread::sleep(LOOK_AGAIN);
            continue;
        };
        let socket = match open(own) {
            Ok(socket) => socket,
            // The network may just have gone.
            Err(_) if address() != Some(own) => continue,
            Err(e) => return Err(e),
        };
        while is_taken(&socket, &name(number), own)? {
            debug!("{}.local is taken", name(number));
            number += 1;
        }
        let name = name(number);
        on_name(&name);
        if let Ending::Taken = answer(&socket, &name, own, &address)? {
            warning!("{name}.local belongs to other goggles now");
            number += 1;
        }
    }
}

/// The second pair of goggles in a network is `hdzero-2`.
fn name(number: u32) -> String {
    if number == 1 {
        NAME.into()
    } else {
        format!("{NAME}-{number}")
    }
}

/// Others on this computer may use the port too.
fn open(own: Ipv4Addr) -> Result<UdpSocket> {
    fn check(code: i32) -> Result<()> {
        if code < 0 {
            Err(Error::last_os_error())
        } else {
            Ok(())
        }
    }
    // SAFETY: the socket belongs to the `UdpSocket` from the start, and all pointers are
    // valid during the calls, with their sizes.
    let socket = unsafe {
        let socket = libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        check(socket)?;
        let socket = UdpSocket::from_raw_fd(socket);
        let set = |level, option, value: *const libc::c_void, size: usize| {
            check(libc::setsockopt(socket.as_raw_fd(), level, option, value, size as _))
        };
        libc::fcntl(socket.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
        let on: libc::c_int = 1;
        set(libc::SOL_SOCKET, libc::SO_REUSEADDR, (&raw const on).cast(), size_of_val(&on))?;
        let _ = set(libc::SOL_SOCKET, libc::SO_REUSEPORT, (&raw const on).cast(), size_of_val(&on));
        let from = libc::in_addr { s_addr: u32::from(own).to_be() };
        // Without it the default route decides, which is nearly always the same. The
        // emulated ARM of the tests does not know it.
        if let Err(e) = set(libc::IPPROTO_IP, libc::IP_MULTICAST_IF, (&raw const from).cast(), size_of_val(&from)) {
            debug!("mdns: cannot choose the interface: {e}");
        }
        let mut all: libc::sockaddr_in = std::mem::zeroed();
        all.sin_family = libc::AF_INET as _;
        all.sin_port = PORT.to_be();
        check(libc::bind(socket.as_raw_fd(), (&raw const all).cast(), size_of_val(&all) as _))?;
        socket
    };
    socket.join_multicast_v4(&GROUP, &own)?;
    socket.set_multicast_ttl_v4(255)?;
    Ok(socket)
}

/// Wait for one message, at most until then.
fn receive(socket: &UdpSocket, until: Instant) -> Result<Option<(Message, SocketAddr)>> {
    let mut buffer = [0; 9000];
    loop {
        let wait = until.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return Ok(None);
        }
        socket.set_read_timeout(Some(wait))?;
        match socket.recv_from(&mut buffer) {
            Ok((size, from)) => {
                if let Some(message) = Message::parse(&buffer[..size]) {
                    return Ok(Some((message, from)));
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
    }
}

/// Without a network nobody hears it. The next look at the address finds out.
fn say(socket: &UdpSocket, message: &[u8], to: SocketAddr) {
    if let Err(e) = socket.send_to(message, to) {
        debug!("mdns: {e}");
    }
}

fn everyone() -> SocketAddr {
    (GROUP, PORT).into()
}

fn is_taken(socket: &UdpSocket, name: &str, own: Ipv4Addr) -> Result<bool> {
    for _ in 0..PROBES {
        say(socket, &question(name), everyone());
        let until = Instant::now() + PROBE_WAIT;
        while let Some((message, _)) = receive(socket, until)? {
            if message.other_address(name, own).is_some() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

enum Ending {
    /// There is another address now, or none.
    Moved,
    Taken,
}

fn answer(socket: &UdpSocket, name: &str, own: Ipv4Addr, address: &impl Fn() -> Option<Ipv4Addr>) -> Result<Ending> {
    let to_all = records(name, own, None);
    say(socket, &to_all, everyone());
    let mut is_repeated = false;
    loop {
        let until = Instant::now() + LOOK_AGAIN;
        while let Some((message, from)) = receive(socket, until)? {
            if let Some(other) = message.other_address(name, own) {
                // Both came into the network at the same time. One has to give in.
                if other > own {
                    return Ok(Ending::Taken);
                }
                say(socket, &to_all, everyone());
            } else if let Some(question) = message.question_for(name) {
                if from.port() == PORT {
                    say(socket, &to_all, everyone());
                } else {
                    // A simple program that knows only ordinary DNS.
                    say(socket, &records(name, own, Some((message.id, question))), from);
                }
            }
        }
        if address() != Some(own) {
            return Ok(Ending::Moved);
        }
        if !std::mem::replace(&mut is_repeated, true) {
            say(socket, &to_all, everyone());
        }
    }
}

// -------------------------------------------------------------------- messages

fn put_name(out: &mut Vec<u8>, name: &str) {
    for part in [name, "local"] {
        out.push(part.len() as u8);
        out.extend(part.as_bytes());
    }
    out.push(0);
}

fn put(out: &mut Vec<u8>, numbers: &[u16]) {
    numbers.iter().for_each(|number| out.extend(number.to_be_bytes()));
}

fn question(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put(&mut out, &[0, 0, 1, 0, 0, 0]);
    put_name(&mut out, name);
    put(&mut out, &[ANY, INTERNET]);
    out
}

/// The address, and that there is nothing else. `to`: the number and the kind of a
/// question from ordinary DNS, which wants to see them again.
fn records(name: &str, own: Ipv4Addr, to: Option<(u16, u16)>) -> Vec<u8> {
    let mut out = Vec::new();
    let (id, flush, keep) = match to {
        Some((id, _)) => (id, 0, 10),
        None => (0, FLUSH, KEEP),
    };
    let has_address = to.is_none_or(|(_, kind)| kind != AAAA);
    put(&mut out, &[id, ANSWER, to.is_some().into(), has_address.into(), 0, 1]);
    if let Some((_, kind)) = to {
        put_name(&mut out, name);
        put(&mut out, &[kind, INTERNET]);
    }
    if has_address {
        put_name(&mut out, name);
        put(&mut out, &[A, INTERNET | flush, 0, keep as u16, 4]);
        out.extend(own.octets());
    }
    put_name(&mut out, name);
    let mut next = Vec::new();
    put_name(&mut next, name);
    next.extend([0, 1, 0x40]); // The first 8 kinds of records: only number 1.
    put(&mut out, &[NSEC, INTERNET | flush, 0, keep as u16, next.len() as u16]);
    out.extend(next);
    out
}

/// What matters here of a message.
#[derive(Debug, Default)]
struct Message {
    id: u16,
    /// Names in small letters, and the kind that is wanted.
    questions: Vec<(String, u16)>,
    addresses: Vec<(String, Ipv4Addr)>,
}

impl Message {
    fn parse(data: &[u8]) -> Option<Self> {
        let number = |at: usize| Some(u16::from_be_bytes(*data.get(at..)?.first_chunk()?));
        let is_answer = number(2)? & 0x8000 != 0;
        let mut message = Self { id: number(0)?, ..Self::default() };
        let mut at = 12;
        for _ in 0..number(4)? {
            let (name, end) = read_name(data, at)?;
            if !is_answer {
                message.questions.push((name, number(end)?));
            }
            at = end + 4;
        }
        if !is_answer {
            return Some(message); // What follows is what the other one knows already.
        }
        for _ in 0..u32::from(number(6)?) + u32::from(number(8)?) + u32::from(number(10)?) {
            let (name, end) = read_name(data, at)?;
            let size = usize::from(number(end + 8)?);
            let value = data.get(end + 10..end + 10 + size)?;
            if let (A, &[a, b, c, d]) = (number(end)?, value) {
                message.addresses.push((name, Ipv4Addr::new(a, b, c, d)));
            }
            at = end + 10 + size;
        }
        Some(message)
    }

    fn question_for(&self, name: &str) -> Option<u16> {
        let name = format!("{name}.local");
        self.questions.iter().find(|(asked, kind)| *asked == name && matches!(*kind, A | AAAA | ANY)).map(|q| q.1)
    }

    fn other_address(&self, name: &str, own: Ipv4Addr) -> Option<Ipv4Addr> {
        let name = format!("{name}.local");
        self.addresses.iter().find(|(known, address)| *known == name && *address != own).map(|a| a.1)
    }
}

/// A name, and where it ends. Its last part may be somewhere before it.
fn read_name(data: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    let mut end = None;
    for _ in 0..64 {
        let size = usize::from(*data.get(at)?);
        match size {
            0 => return Some((name, end.unwrap_or(at + 1))),
            1..=63 => {
                let part = data.get(at + 1..at + 1 + size)?;
                if !name.is_empty() {
                    name.push('.');
                }
                name += &String::from_utf8_lossy(part).to_ascii_lowercase();
                at += 1 + size;
            }
            192.. => {
                end = end.or(Some(at + 2));
                at = (size & 63) << 8 | usize::from(*data.get(at + 1)?);
            }
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 7);
    const OTHER: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 8);

    #[test]
    fn names() {
        assert_eq!((name(1).as_str(), name(2).as_str()), ("hdzero", "hdzero-2"));
    }

    #[test]
    fn questions_and_answers() {
        let asked = Message::parse(&question("hdzero")).unwrap();
        assert_eq!(asked.question_for("hdzero"), Some(ANY));
        assert_eq!(asked.question_for("hdzero-2"), None);

        let told = Message::parse(&records("hdzero", OWN, None)).unwrap();
        assert_eq!(told.addresses, [("hdzero.local".to_owned(), OWN)]);
        assert_eq!(told.other_address("hdzero", OWN), None);
        assert_eq!(told.other_address("hdzero", OTHER), Some(OWN));
        assert_eq!(told.other_address("hdzero-2", OTHER), None);
        assert_eq!(told.question_for("hdzero"), None);

        let direct = records("hdzero", OWN, Some((77, A)));
        assert_eq!(Message::parse(&direct).unwrap().id, 77);
        let none = Message::parse(&records("hdzero", OWN, Some((77, AAAA)))).unwrap();
        assert_eq!(none.addresses, []);
    }

    #[test]
    fn short_forms_of_names() {
        // "Local" at 12, and "HDZero" followed by a pointer to it.
        let data = [&[0; 12][..], b"\x05Local\0", b"\x06HDZero\xc0\x0c", b"?"].concat();
        assert_eq!(read_name(&data, 19), Some(("hdzero.local".into(), 28)));
        let endless = [0xc0, 0];
        assert_eq!(read_name(&endless, 0), None);
    }

    #[test]
    fn damaged_messages() {
        let whole = records("hdzero", OWN, Some((1, A)));
        for size in 0..whole.len() {
            Message::parse(&whole[..size]);
        }
        for at in 0..whole.len() {
            for byte in [0, 1, 63, 64, 192, 255] {
                let mut data = whole.clone();
                data[at] = byte;
                Message::parse(&data);
            }
        }
    }
}
