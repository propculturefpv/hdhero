//! Requests from the app to the recorder, with an answer once the work is
//! really done. Same layout as `lib/log/include/log/record_control.h`.

use std::io::{Error, Result};

use crate::sysv;

const KEY: libc::key_t = 0x4844_5203;
const REQUEST: libc::c_long = 3;
const MAGIC: u32 = 0x4844_5202;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Hello,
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
            // SAFETY: no arguments.
            if sysv::owner(old)? != (unsafe { libc::geteuid() }, 0o600) {
                return Err(Error::from_raw_os_error(libc::EACCES));
            }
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
    fn sizes_match_the_c_header() {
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

    #[test]
    #[cfg(target_os = "linux")]
    fn a_reply_carries_the_request_back() {
        let server = Server::open().unwrap();
        sysv::send(server.0, &request()).unwrap();
        let received = server.receive().unwrap();
        assert!(server.receive().is_none());
        server.reply(&received, 5, false).unwrap();
        let (reply, n) = sysv::receive::<RawReply>(server.0, 7 + 1024, 0).unwrap();
        assert_eq!(n, RawReply::PAYLOAD);
        assert_eq!((reply.cookie, reply.sequence, reply.error, reply.recording), (77, 1, 5, 0));
        assert_eq!(reply.recorder, std::process::id());
    }
}
