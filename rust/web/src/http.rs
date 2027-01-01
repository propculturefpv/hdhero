//! As much of HTTP as browsers need: one thread for each connection.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hdhero_common::{error, warning};

use crate::card::Watch;

const MOST_CONNECTIONS: usize = 32;
const LONGEST_REQUEST: usize = 16 * 1024;
/// For a browser that keeps its connection, but asks for nothing.
const QUIET: Duration = Duration::from_secs(10);
/// How long one piece may wait before the card is looked at again.
const WRITE_WAIT: Duration = Duration::from_millis(500);
/// A browser that takes nothing for so long is gone, or its video is paused. It asks
/// again when it goes on.
const STUCK: Duration = Duration::from_secs(60);

pub fn listen(port: u16) -> Result<TcpListener> {
    TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)).or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)))
}

pub fn serve(listener: TcpListener, talk: impl Fn(TcpStream) + Send + Sync + 'static) -> ! {
    struct Place(Arc<AtomicUsize>);
    impl Drop for Place {
        fn drop(&mut self) {
            self.0.fetch_sub(1, SeqCst);
        }
    }
    let count = Arc::new(AtomicUsize::new(0));
    let talk = Arc::new(talk);
    loop {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) => {
                error!("connection: {e}");
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let place = Place(Arc::clone(&count));
        if count.fetch_add(1, SeqCst) >= MOST_CONNECTIONS {
            warning!("too many connections");
            continue;
        }
        let talk = Arc::clone(&talk);
        let thread = std::thread::Builder::new().name("browser".into()).stack_size(256 * 1024).spawn(move || {
            let _place = place;
            let _ = stream.set_nodelay(true);
            let _ = stream.set_read_timeout(Some(QUIET));
            let _ = stream.set_write_timeout(Some(WRITE_WAIT));
            talk(stream);
        });
        if let Err(e) = thread {
            error!("browser thread: {e}");
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    /// Decoded, and without what follows a question mark.
    pub path: String,
    query: BTreeMap<String, String>,
    headers: BTreeMap<String, String>,
}

fn decode(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut plain = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        plain.push(match byte {
            b'%' => {
                let mut digit = || (bytes.next()? as char).to_digit(16);
                (digit()? * 16 + digit()?) as u8
            }
            byte => byte,
        });
    }
    String::from_utf8(plain).ok()
}

impl Request {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (method, target, version) = (first.next()?, first.next()?, first.next()?);
        if first.next().is_some() || !version.starts_with("HTTP/1.") || !target.starts_with('/') {
            return None;
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let mut request = Self { method: method.into(), path: decode(path)?, ..Self::default() };
        for part in query.split('&').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            request.query.insert(decode(name)?, decode(value)?);
        }
        for line in lines.filter(|line| !line.is_empty()) {
            let (name, value) = line.split_once(':')?;
            request.headers.insert(name.to_ascii_lowercase(), value.trim().into());
        }
        Some(request)
    }

    pub fn query(&self, name: &str) -> &str {
        self.query.get(name).map_or("", String::as_str)
    }

    /// The name in small letters.
    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }

    /// From where to where, of a file with this size. `Err`: there is nothing there.
    pub fn range(&self, size: u64) -> std::result::Result<Option<(u64, u64)>, ()> {
        let Some(range) = self.header("range").strip_prefix("bytes=") else { return Ok(None) };
        // More than one at a time is allowed to get the whole file.
        let Some((from, to)) = range.split_once('-').filter(|_| !range.contains(',')) else { return Ok(None) };
        let (from, to) = match (from.trim().parse::<u64>(), to.trim().parse::<u64>()) {
            (Ok(from), Ok(to)) if from <= to => (from, to.saturating_add(1).min(size)),
            (Ok(from), Err(_)) if to.trim().is_empty() => (from, size),
            (Err(_), Ok(last)) if from.trim().is_empty() => (size.saturating_sub(last), size),
            _ => return Ok(None),
        };
        if from < to {
            Ok(Some((from, to)))
        } else {
            Err(())
        }
    }
}

/// The next request. `None`: there is none, or it makes no sense.
pub fn next(stream: &mut TcpStream, rest: &mut Vec<u8>) -> Option<Request> {
    let started = Instant::now();
    loop {
        if let Some(end) = rest.windows(4).position(|end| end == b"\r\n\r\n") {
            let head: Vec<u8> = rest.drain(..end + 4).collect();
            let request = Request::parse(std::str::from_utf8(&head).ok()?)?;
            // Nothing here needs a body.
            let has_body = !matches!(request.header("content-length"), "" | "0");
            return (!has_body && request.header("transfer-encoding").is_empty()).then_some(request);
        }
        if rest.len() > LONGEST_REQUEST || started.elapsed() > 2 * QUIET {
            return None;
        }
        let mut buffer = [0; 4096];
        match stream.read(&mut buffer) {
            Ok(0) => return None,
            Ok(count) => rest.extend_from_slice(&buffer[..count]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// The lines before an answer. `extra` has lines of its own, each with its end.
pub fn head(status: &str, kind: &str, length: Option<u64>, extra: &str) -> String {
    let mut text = format!("HTTP/1.1 {status}\r\n");
    if !kind.is_empty() {
        let _ = write!(text, "Content-Type: {kind}\r\n");
    }
    let _ = match length {
        Some(length) => write!(text, "Content-Length: {length}\r\n"),
        None => write!(text, "Transfer-Encoding: chunked\r\n"),
    };
    // Other pages must not use what is here.
    text + "X-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\n\
            X-Frame-Options: DENY\r\n"
        + extra
        + "\r\n"
}

/// Send all of it. With a watch, stop as soon as the card is needed.
pub fn send(stream: &mut TcpStream, mut data: &[u8], mut watch: Option<&mut Watch>) -> Result<()> {
    let mut moved = Instant::now();
    while !data.is_empty() {
        if let Some(watch) = &mut watch {
            watch.check()?;
        }
        match stream.write(data) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(count) => {
                data = &data[count..];
                moved = Instant::now();
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                if moved.elapsed() > STUCK {
                    return Err(Error::new(ErrorKind::TimedOut, "the browser takes nothing"));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// A piece of an answer without a length. An empty one ends it.
pub fn send_chunk(stream: &mut TcpStream, data: &[u8], watch: &mut Watch) -> Result<()> {
    send(stream, format!("{:x}\r\n", data.len()).as_bytes(), Some(watch))?;
    send(stream, data, Some(watch))?;
    send(stream, b"\r\n", Some(watch))
}

/// A text in JSON, with its quotes.
pub fn quoted(text: &str) -> String {
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            c if c < ' ' => {
                let _ = write!(quoted, "\\u{:04x}", c as u32);
            }
            c => quoted.push(c),
        }
    }
    quoted + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests() {
        let text = "GET /file/a%20b.ts?save&to=x%26y HTTP/1.1\r\nHost: hdzero.local\r\nRANGE: bytes=5-\r\n\r\n";
        let request = Request::parse(text).unwrap();
        assert_eq!((request.method.as_str(), request.path.as_str()), ("GET", "/file/a b.ts"));
        assert_eq!((request.query("to"), request.query("from")), ("x&y", ""));
        assert!(request.query.contains_key("save"));
        assert_eq!(request.header("host"), "hdzero.local");
        for text in [
            "",
            "GET /",
            "GET / HTTP/2",
            "GET x HTTP/1.1",
            "GET /%4 HTTP/1.1",
            "GET /%ff HTTP/1.1",
            "GET / HTTP/1.1\r\nno colon",
            "GET /a b HTTP/1.1",
        ] {
            assert_eq!(Request::parse(text), None, "{text}");
        }
    }

    #[test]
    fn ranges() {
        let range = |text: &str| Request::parse(&format!("GET / HTTP/1.1\r\nRange: {text}")).unwrap().range(100);
        for (text, expected) in [
            ("bytes=0-", Ok(Some((0, 100)))),
            ("bytes=10-19", Ok(Some((10, 20)))),
            ("bytes=90-500", Ok(Some((90, 100)))),
            ("bytes=-30", Ok(Some((70, 100)))),
            ("bytes=-300", Ok(Some((0, 100)))),
            ("bytes=100-", Err(())),
            ("bytes=-0", Err(())),
            ("bytes=20-10", Ok(None)),
            ("bytes=0-1,5-6", Ok(None)),
            ("bytes=x-y", Ok(None)),
            ("lines=1-2", Ok(None)),
        ] {
            assert_eq!(range(text), expected, "{text}");
        }
    }

    #[test]
    fn texts() {
        assert_eq!(quoted("a\"\\\n é"), "\"a\\\"\\\\\\u000a é\"");
    }
}
