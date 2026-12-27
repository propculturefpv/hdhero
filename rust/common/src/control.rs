//! Requests from the app to the recorder, with an answer once the work is
//! really done.

use std::io::{Error, Result};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::sysv;

/// Tests run next to those of the app, which use the real one.
const KEY: libc::key_t = if cfg!(test) { 0x4844_52ff } else { 0x4844_5203 };
const REQUEST: libc::c_long = 3;
const MAGIC: u32 = 0x4844_5202;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Command {
    Hello = 1,
    Start,
    Stop,
    LiveStop,
    Config,
    Pause,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawRequest {
    kind: libc::c_long,
    magic: u32,
    owner: u32,
    cookie: u32,
    sequence: u32,
    command: u32,
    trace_enabled: u32,
    config: [u8; 160],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawReply {
    kind: libc::c_long,
    magic: u32,
    owner: u32,
    cookie: u32,
    sequence: u32,
    command: u32,
    recorder: u32,
    error: i32,
    recording: i32,
}

// SAFETY: a long and then 32-bit words and bytes; no padding, any bits are fine.
unsafe impl sysv::Message for RawRequest {}
unsafe impl sysv::Message for RawReply {}

pub struct Request {
    raw: RawRequest,
    pub command: Command,
    pub config: String,
}

impl Request {
    pub fn owner(&self) -> u32 {
        self.raw.owner
    }

    pub fn trace_enabled(&self) -> bool {
        self.raw.trace_enabled == 1
    }
}

/// The recorder's end. The queue goes away when this is dropped, and a request
/// still waiting on it then fails at once.
pub struct Server(libc::c_int);

impl Server {
    /// Call only after the check that no other recorder runs: this throws away
    /// whatever the last one left behind.
    pub fn open() -> Result<Self> {
        if let Ok(old) = sysv::open(KEY, 0) {
            private(old)?;
            sysv::remove(old)?;
        }
        Ok(Self(sysv::open(KEY, libc::IPC_CREAT | libc::IPC_EXCL | 0o600)?))
    }

    /// The next valid request. Anything malformed is thrown away.
    pub fn receive(&self) -> Option<Request> {
        let (raw, n) = sysv::receive::<RawRequest>(self.0, REQUEST, libc::MSG_NOERROR).ok()?;
        parse(raw, n)
    }

    pub fn reply(&self, request: &Request, error: i32, recording: bool) -> Result<()> {
        let raw = &request.raw;
        sysv::send(
            self.0,
            &RawReply {
                kind: raw.owner as libc::c_long + 1024,
                magic: MAGIC,
                owner: raw.owner,
                cookie: raw.cookie,
                sequence: raw.sequence,
                command: raw.command,
                recorder: std::process::id(),
                error,
                recording: recording as i32,
            },
        )
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = sysv::remove(self.0);
    }
}

/// A request that the app is about to send. Only its own answer counts.
pub struct Order(RawRequest);

impl Order {
    pub fn new(command: Command, config: &str, trace_enabled: bool) -> Self {
        static SEQUENCE: AtomicU32 = AtomicU32::new(0);
        let owner = std::process::id();
        let mut raw = RawRequest {
            kind: REQUEST,
            magic: MAGIC,
            owner,
            cookie: (owner ^ crate::time::now() as u32).max(1),
            sequence: SEQUENCE.fetch_add(1, Relaxed) + 1,
            command: command as u32,
            trace_enabled: trace_enabled.into(),
            config: [0; 160],
        };
        let length = config.len().min(raw.config.len() - 1);
        raw.config[..length].copy_from_slice(&config.as_bytes()[..length]);
        Self(raw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The process that answered.
    pub recorder: u32,
    /// 0, or what went wrong.
    pub error: i32,
    pub recording: bool,
}

/// The app's end.
pub struct Client(libc::c_int);

impl Client {
    pub fn open() -> Result<Self> {
        let queue = sysv::open(KEY, 0)?;
        private(queue)?;
        Ok(Self(queue))
    }

    pub fn send(&self, order: &Order) -> Result<()> {
        sysv::send(self.0, &order.0)
    }

    /// `None`: not yet. An answer to an earlier request is thrown away.
    pub fn answer(&self, order: &Order) -> Result<Option<Answer>> {
        let order = &order.0;
        let (raw, n) = match sysv::receive::<RawReply>(self.0, order.owner as libc::c_long + 1024, libc::MSG_NOERROR) {
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOMSG | libc::EINTR)) => return Ok(None),
            received => received?,
        };
        let valid = n == <RawReply as sysv::Message>::PAYLOAD
            && (raw.magic, raw.owner, raw.cookie, raw.sequence, raw.command)
                == (MAGIC, order.owner, order.cookie, order.sequence, order.command)
            && raw.recorder != 0
            && matches!(raw.recording, 0 | 1)
            && raw.error >= 0;
        Ok(valid.then_some(Answer { recorder: raw.recorder, error: raw.error, recording: raw.recording == 1 }))
    }
}

/// The queue must be ours alone.
fn private(queue: libc::c_int) -> Result<()> {
    // SAFETY: no arguments.
    if sysv::owner(queue)? == (unsafe { libc::geteuid() }, 0o600) {
        Ok(())
    } else {
        Err(Error::from_raw_os_error(libc::EACCES))
    }
}

fn parse(raw: RawRequest, n: usize) -> Option<Request> {
    let command = match raw.command {
        1 => Command::Hello,
        2 => Command::Start,
        3 => Command::Stop,
        4 => Command::LiveStop,
        5 => Command::Config,
        6 => Command::Pause,
        _ => return None,
    };
    let valid = n == <RawRequest as sysv::Message>::PAYLOAD
        && raw.magic == MAGIC
        && raw.owner != 0
        && raw.cookie != 0
        && raw.sequence != 0
        && raw.trace_enabled <= 1;
    let end = raw.config.iter().position(|&b| b == 0)?;
    let config = std::str::from_utf8(&raw.config[..end]).ok()?.to_owned();
    valid.then_some(Request { raw, command, config })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sysv::Message;

    fn request() -> RawRequest {
        let mut config = [0; 160];
        config[..5].copy_from_slice(b"/tmp/");
        RawRequest {
            kind: REQUEST,
            magic: MAGIC,
            owner: 7,
            cookie: 77,
            sequence: 1,
            command: 3,
            trace_enabled: 1,
            config,
        }
    }

    #[test]
    fn sizes_stay_as_they_are() {
        let long = std::mem::size_of::<libc::c_long>();
        assert_eq!(std::mem::size_of::<RawRequest>(), long + 184);
        assert_eq!(std::mem::size_of::<RawReply>(), long + 32);
    }

    #[test]
    fn malformed_requests_are_refused() {
        let good = parse(request(), RawRequest::PAYLOAD).unwrap();
        assert_eq!((good.command, good.config.as_str(), good.trace_enabled()), (Command::Stop, "/tmp/", true));
        let mut cases = [request(); 7];
        cases[0].magic -= 1;
        cases[1].config = [b'x'; 160]; // No end.
        cases[2].owner = 0;
        cases[3].command = 7;
        cases[4].trace_enabled = 2;
        cases[5].sequence = 0;
        cases[6].command = 0;
        assert!(cases.iter().all(|raw| parse(*raw, RawRequest::PAYLOAD).is_none()));
        assert!(parse(request(), RawRequest::PAYLOAD - 1).is_none());
    }

    /// One test, as there is only one such queue.
    #[test]
    #[cfg(target_os = "linux")]
    fn only_the_answer_to_this_request_counts() {
        assert!(Client::open().is_err());
        let server = Server::open().unwrap();
        let client = Client::open().unwrap();
        assert_eq!(client.0, server.0);
        let order = Order::new(Command::Stop, "/tmp/x", true);
        client.send(&order).unwrap();
        let received = server.receive().unwrap();
        assert_eq!(
            (received.command, received.config.as_str(), received.trace_enabled()),
            (Command::Stop, "/tmp/x", true)
        );
        assert_eq!(received.raw.sequence, order.0.sequence);
        assert!(server.receive().is_none());
        assert_eq!(client.answer(&order).unwrap(), None); // Received is not done.
        for wrong in 0..3 {
            let mut stale = Request { raw: received.raw, command: received.command, config: String::new() };
            stale.raw.cookie += u32::from(wrong == 0);
            stale.raw.sequence += u32::from(wrong == 1);
            stale.raw.command += u32::from(wrong == 2);
            server.reply(&stale, 0, false).unwrap();
            assert_eq!(client.answer(&order).unwrap(), None);
        }
        server.reply(&received, libc::EIO, false).unwrap();
        let answer = Answer { recorder: std::process::id(), error: libc::EIO, recording: false };
        assert_eq!(client.answer(&order).unwrap(), Some(answer));

        let mut bad = Order::new(Command::Stop, "", false);
        bad.0.magic -= 1;
        client.send(&bad).unwrap();
        assert!(server.receive().is_none());
        bad.0.magic = MAGIC;
        bad.0.config = [b'x'; 160];
        client.send(&bad).unwrap();
        assert!(server.receive().is_none());
        assert_ne!(Order::new(Command::Stop, &"x".repeat(200), false).0.sequence, order.0.sequence);
        assert_eq!(Order::new(Command::Stop, &"x".repeat(200), false).0.config[159], 0);

        // Room for one request only: the second does not wait.
        let mut limits = std::mem::MaybeUninit::<libc::msqid_ds>::zeroed();
        // SAFETY: the pointer is valid, and the kernel fills it in.
        unsafe {
            assert_eq!(libc::msgctl(server.0, libc::IPC_STAT, limits.as_mut_ptr()), 0);
            (*limits.as_mut_ptr()).msg_qbytes = RawRequest::PAYLOAD as _;
            assert_eq!(libc::msgctl(server.0, libc::IPC_SET, limits.as_mut_ptr()), 0);
        }
        client.send(&order).unwrap();
        assert_eq!(client.send(&order).unwrap_err().raw_os_error(), Some(libc::EAGAIN));

        drop(server);
        assert!(client.answer(&order).is_err() && client.send(&order).is_err());
    }
}
