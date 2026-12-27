//! RTSP requests and answers (RFC 2326) as text.

use std::fmt::Write;
use std::net::IpAddr;

use crate::media::{Codec, Headers};

pub const METHODS: &str = "OPTIONS, DESCRIBE, SETUP, TEARDOWN, PLAY, PAUSE, GET_PARAMETER, SET_PARAMETER";
pub const TIMEOUT_SECS: u64 = 65;
pub const TRACK: &str = "track1";
const LONGEST: usize = 20_000;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub version: String,
    headers: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Request(Request),
    /// Not a request at all.
    Rubbish,
    /// RTP or RTCP from the viewer, between the requests.
    Data,
    /// The rest is still on its way.
    Wait,
    /// Too long. There is no telling where the next one starts.
    Hopeless,
}

/// Take the next thing out of what a viewer sent.
pub fn next(input: &mut Vec<u8>) -> Input {
    let skip = input.iter().take_while(|b| **b == b'\r' || **b == b'\n').count();
    input.drain(..skip);
    if input.first() == Some(&b'$') {
        if input.len() < 4 {
            return Input::Wait;
        }
        let end = 4 + u16::from_be_bytes([input[2], input[3]]) as usize;
        if input.len() < end {
            return Input::Wait;
        }
        input.drain(..end);
        return Input::Data;
    }
    let Some(head) = input.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if input.len() > LONGEST { Input::Hopeless } else { Input::Wait };
    };
    if head > LONGEST {
        return Input::Hopeless;
    }
    let text = String::from_utf8_lossy(&input[..head]).into_owned();
    let request = parse(&text);
    // What follows a tunnel's POST is the tunnel, whatever length it claims.
    let tunnel = request.as_ref().is_some_and(|r| r.method == "POST");
    let body = match request.as_ref().and_then(|r| r.header("Content-Length")) {
        Some(length) if !tunnel => length.parse().unwrap_or(usize::MAX),
        _ => 0,
    };
    if body > LONGEST {
        return Input::Hopeless;
    }
    if input.len() < head + 4 + body {
        return Input::Wait;
    }
    input.drain(..head + 4 + body);
    request.map_or(Input::Rubbish, Input::Request)
}

fn parse(text: &str) -> Option<Request> {
    let mut lines = text.split("\r\n");
    let mut words = lines.next()?.split_whitespace();
    let mut word = || Some(words.next()?.to_owned());
    let mut request = Request { method: word()?, url: word()?, version: word()?, headers: Vec::new() };
    request.headers =
        lines.filter_map(|line| line.split_once(':')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect();
    let known = request.version.starts_with("RTSP/") || request.version.starts_with("HTTP/");
    known.then_some(request)
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// The session's number, without what may follow it.
    pub fn session(&self) -> Option<&str> {
        self.header("Session")?.split(';').next().map(str::trim)
    }

    /// The URL without the server.
    pub fn path(&self) -> &str {
        let path = match self.url.split_once("://") {
            Some((_, rest)) => rest.split_once('/').map_or("", |(_, path)| path),
            None => self.url.trim_start_matches('/'),
        };
        path.split('?').next().unwrap_or_default()
    }

    /// The first way to send that we know, too.
    pub fn transport(&self) -> Option<Transport> {
        self.header("Transport")?.split(',').find_map(|choice| {
            let mut parts = choice.split(';').map(str::trim);
            let kind = parts.next()?.to_ascii_uppercase();
            let pair = |name: &str| {
                let value = parts.clone().find_map(|part| part.strip_prefix(name)?.strip_prefix('='))?;
                let (first, second) = value.split_once('-').unwrap_or((value, ""));
                let first: u16 = first.parse().ok()?;
                Some((first, second.parse().unwrap_or(first.wrapping_add(1))))
            };
            match kind.as_str() {
                "RTP/AVP/TCP" => {
                    let (rtp, rtcp) = pair("interleaved").unwrap_or((0, 1));
                    Some(Transport::Tcp(rtp.try_into().ok()?, rtcp.try_into().ok()?))
                }
                "RTP/AVP" | "RTP/AVP/UDP" => Some(Transport::Udp(pair("client_port").filter(|(port, _)| *port != 0))),
                _ => None,
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    /// Channel numbers for RTP and RTCP.
    Tcp(u8, u8),
    /// The viewer's ports.
    Udp(Option<(u16, u16)>),
}

/// An answer to a request. `extra` is whole lines, and may have a body.
pub fn answer(status: &str, cseq: Option<&str>, extra: &str) -> String {
    let cseq = cseq.map_or(String::new(), |n| format!("CSeq: {n}\r\n"));
    let extra = if extra.contains("\r\n\r\n") { extra.to_owned() } else { format!("{extra}\r\n") };
    format!("RTSP/1.0 {status}\r\n{cseq}Date: {}\r\n{extra}", date(hdhero_common::time::now()))
}

/// `Sun, 27 Dec 2026 10:30:37 GMT`
pub fn date(seconds: i64) -> String {
    // SAFETY: the pointers are valid during the calls; zeros are a valid tm.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::gmtime_r(&(seconds as _), &mut tm);
        let mut text = [0u8; 40];
        let format = c"%a, %d %b %Y %H:%M:%S GMT";
        let length = libc::strftime(text.as_mut_ptr().cast(), text.len(), format.as_ptr(), &tm);
        String::from_utf8_lossy(&text[..length]).into_owned()
    }
}

/// An address in a URL.
pub fn host(address: IpAddr) -> String {
    match address {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

pub struct Description<'a> {
    pub name: &'a str,
    pub codec: Codec,
    pub headers: &'a Headers,
    /// Our address as this viewer sees it.
    pub own: IpAddr,
    /// Group and port when everyone gets the same packets.
    pub group: Option<(IpAddr, u16)>,
    /// When the server started. It tells one description from the next.
    pub started: u64,
}

impl Description<'_> {
    /// The answer to DESCRIBE: a session description (RFC 4566).
    pub fn text(&self) -> String {
        const TITLE: &str = "Session streamed by \"HDZERO\"";
        let family = |address: IpAddr| if address.is_ipv4() { "IP4" } else { "IP6" };
        let (name, own, kind) = (self.name, self.own, family(self.own));
        let mut text = format!(
            "v=0\r\no=- {} 1 IN {kind} {own}\r\ns={TITLE}\r\ni={name}\r\nt=0 0\r\na=tool:HD Hero\r\n\
             a=type:broadcast\r\na=control:*\r\n",
            self.started
        );
        if self.group.is_some() {
            let _ = write!(text, "a=source-filter: incl IN {kind} * {own}\r\na=rtcp-unicast: reflection\r\n");
        }
        let _ = write!(text, "a=range:npt=now-\r\na=x-qt-text-nam:{TITLE}\r\na=x-qt-text-inf:{name}\r\n");
        let _ = match self.group {
            Some((group, port)) => {
                write!(text, "m=video {port} RTP/AVP 96\r\nc=IN {} {group}/255\r\nb=AS:4000\r\n", family(group))
            }
            None => {
                let any = if own.is_ipv4() { "0.0.0.0" } else { "::" };
                write!(text, "m=video 0 RTP/AVP 96\r\nc=IN {kind} {any}\r\nb=AS:4000\r\n")
            }
        };
        let codec = match self.codec {
            Codec::H264 => "H264",
            Codec::H265 => "H265",
        };
        let _ = write!(text, "a=rtpmap:96 {codec}/90000\r\n");
        let format = self.headers.format(self.codec);
        if !format.is_empty() {
            let _ = write!(text, "a=fmtp:96 {format}\r\n");
        }
        text + "a=control:" + TRACK + "\r\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requests(text: &str) -> Vec<Input> {
        let mut input = text.as_bytes().to_vec();
        let mut found = Vec::new();
        loop {
            match next(&mut input) {
                Input::Wait => return found,
                Input::Hopeless => return vec![Input::Hopeless],
                thing => found.push(thing),
            }
        }
    }

    fn one(text: &str) -> Request {
        match requests(text).remove(0) {
            Input::Request(request) => request,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn requests_come_in_any_pieces() {
        let text = b"\r\nOPTIONS * RTSP/1.0\r\ncseq:  7\r\n\r\n$\x01\x00\x03abcPLAY rtsp://h/x RTSP/1.0\r\nContent-Length: 2\r\n\r\nhi";
        for size in 1..text.len() {
            let (mut input, mut found) = (Vec::new(), Vec::new());
            for piece in text.chunks(size) {
                input.extend_from_slice(piece);
                loop {
                    match next(&mut input) {
                        Input::Wait => break,
                        thing => found.push(thing),
                    }
                }
            }
            assert!(input.is_empty());
            let [Input::Request(first), Input::Data, Input::Request(second)] = &found[..] else { panic!("{found:?}") };
            assert_eq!((first.header("CSeq"), second.path()), (Some("7"), "x"));
        }
        assert_eq!(requests("rubbish\r\n\r\nA B C\r\n\r\n"), [Input::Rubbish, Input::Rubbish]);
        assert_eq!(next(&mut vec![b'a'; LONGEST + 1]), Input::Hopeless);
        assert_eq!(requests(&format!("A B RTSP/1.0\r\nX: {}\r\n\r\n", "a".repeat(LONGEST))), [Input::Hopeless]);
        for length in ["99999999999999999999", "-1", "20001"] {
            assert_eq!(requests(&format!("A B RTSP/1.0\r\nContent-Length: {length}\r\n\r\n"))[0], Input::Hopeless);
        }
    }

    #[test]
    fn paths_and_sessions() {
        for (url, path) in [
            ("rtsp://1.2.3.4:8554/hdzero/track1", "hdzero/track1"),
            ("rtsp://[::1]:8554/hdzero", "hdzero"),
            ("rtsp://1.2.3.4", ""),
            ("/hdzero?x=1", "hdzero"),
            ("*", "*"),
        ] {
            assert_eq!(one(&format!("A {url} RTSP/1.0\r\n\r\n")).path(), path);
        }
        assert_eq!(one("A * RTSP/1.0\r\nSession: 1F ;timeout=65\r\n\r\n").session(), Some("1F"));
    }

    #[test]
    fn transports() {
        let of = |text: &str| one(&format!("SETUP * RTSP/1.0\r\nTransport: {text}\r\n\r\n")).transport();
        assert_eq!(of("RTP/AVP;unicast;client_port=5000-5001"), Some(Transport::Udp(Some((5000, 5001)))));
        assert_eq!(of("RTP/AVP/UDP;client_port=5000"), Some(Transport::Udp(Some((5000, 5001)))));
        assert_eq!(of("RTP/AVP;multicast"), Some(Transport::Udp(None)));
        assert_eq!(of("RTP/AVP/TCP;unicast;interleaved=4-5"), Some(Transport::Tcp(4, 5)));
        assert_eq!(of("RTP/AVP/TCP"), Some(Transport::Tcp(0, 1)));
        assert_eq!(of("RTP/AVP/TCP;interleaved=300-301"), None);
        assert_eq!(of("RTP/SAVP;client_port=1-2, RTP/AVP/TCP;interleaved=2-3"), Some(Transport::Tcp(2, 3)));
        assert_eq!(of("RAW/RAW/UDP;client_port=1-2"), None);
    }

    #[test]
    fn dates() {
        assert_eq!(date(1_798_367_437), "Sun, 27 Dec 2026 10:30:37 GMT");
    }
}
