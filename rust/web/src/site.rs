//! What can be asked for.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Result, Seek, SeekFrom};
use std::net::{IpAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;

use hdhero_common::{debug, info};

use crate::card::{Card, Use, Watch};
use crate::clips::{self, Clip};
use crate::http::{head, next, quoted, send, send_chunk, Request};
use crate::play;
use crate::ts::Index;

const JSON: &str = "application/json";
/// A changed page has to show at once after an update.
const FRESH: &str = "Cache-Control: no-cache\r\n";
const SAFE: &str = "Content-Security-Policy: default-src 'self'; media-src 'self' blob:; frame-ancestors 'none'\r\n\
                    Referrer-Policy: no-referrer\r\n";

/// The parts of the page itself.
const PAGE: [(&str, &str, &[u8]); 7] = [
    ("/", "text/html; charset=utf-8", include_bytes!("page/index.html")),
    ("/style.css", "text/css; charset=utf-8", include_bytes!("page/style.css")),
    ("/page.js", "text/javascript; charset=utf-8", include_bytes!("page/page.js")),
    ("/player.js", "text/javascript; charset=utf-8", include_bytes!("page/player.js")),
    ("/medium.woff2", "font/woff2", include_bytes!("page/medium.woff2")),
    ("/bold.woff2", "font/woff2", include_bytes!("page/bold.woff2")),
    ("/icon.svg", "image/svg+xml", include_bytes!("../../../site/public/icon.svg")),
];

pub struct Site {
    card: Card,
    name: Mutex<String>,
    /// How many files are on their way to a browser.
    downloads: AtomicUsize,
    /// Reading the length takes a moment.
    seconds: Mutex<BTreeMap<String, (Clip, Option<f64>)>>,
    /// One change at a time.
    change: Mutex<()>,
}

/// Counts for as long as it lives.
struct Counted<'a>(&'a AtomicUsize);

impl<'a> Counted<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, SeqCst);
        Self(count)
    }
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

/// A short answer: its status, and what is wrong.
type Problem = (&'static str, &'static str);

const NOT_FOUND: Problem = ("404 Not Found", "This clip is not on the card");
const NOT_ALLOWED: Problem = ("403 Forbidden", "Open the page of the goggles for this");

/// A page somewhere in the internet can send a browser here under a name of its own, and
/// then see and do all that we allow. So only names that exist at home are good.
fn is_own_name(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(rest) => return rest.split_once(']').is_some_and(|(address, _)| address.parse::<IpAddr>().is_ok()),
        None => host.split(':').next().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase(),
    };
    const AT_HOME: [&str; 7] = [".local", ".lan", ".home", ".home.arpa", ".localdomain", ".internal", ".fritz.box"];
    !name.is_empty()
        && (!name.contains('.') || name.parse::<IpAddr>().is_ok() || AT_HOME.iter().any(|end| name.ends_with(end)))
}

fn encoded(text: &str) -> String {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte);
    text.bytes().map(|byte| if is_plain(byte) { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

fn mark(clip: &Clip) -> String {
    format!("\"{:x}-{:x}\"", clip.size, clip.time)
}

impl Site {
    pub fn new(card: Card) -> Self {
        Self {
            card,
            name: Mutex::default(),
            downloads: AtomicUsize::new(0),
            seconds: Mutex::default(),
            change: Mutex::default(),
        }
    }

    pub fn set_name(&self, name: &str) {
        *self.name.lock().unwrap() = format!("{name}.local");
    }

    /// Everything that one connection asks for.
    pub fn talk(&self, mut stream: TcpStream) {
        let mut rest = Vec::new();
        while let Some(request) = next(&mut stream, &mut rest) {
            let result = self.answer(&mut stream, &request);
            if let Err(e) = &result {
                debug!("{} {}: {e}", request.method, request.path);
            }
            // After half an answer, nothing else can follow.
            if result.is_err() || request.header("connection").eq_ignore_ascii_case("close") {
                break;
            }
        }
    }

    fn answer(&self, stream: &mut TcpStream, request: &Request) -> Result<()> {
        match self.route(stream, request)? {
            Ok(()) => Ok(()),
            Err((status, reason)) => {
                let text = format!("{{\"error\":{}}}", quoted(reason));
                send(stream, head(status, JSON, Some(text.len() as u64), FRESH).as_bytes(), None)?;
                send(stream, text.as_bytes(), None)
            }
        }
    }

    /// The outer error ends the connection. The inner one is an answer.
    fn route(&self, stream: &mut TcpStream, request: &Request) -> Result<std::result::Result<(), Problem>> {
        if !is_own_name(request.header("host")) {
            return Ok(Err(NOT_ALLOWED));
        }
        let json = |stream: &mut TcpStream, text: String| {
            send(stream, head("200 OK", JSON, Some(text.len() as u64), FRESH).as_bytes(), None)?;
            send(stream, text.as_bytes(), None).map(Ok)
        };
        let path = request.path.as_str();
        match request.method.as_str() {
            "GET" => {}
            "POST" => {
                // Other pages cannot send this header without asking us first, and we
                // do not answer such a question.
                if request.header("x-goggles").is_empty() {
                    return Ok(Err(NOT_ALLOWED));
                }
                return match self.change(path, request) {
                    Ok(text) => json(stream, text),
                    Err(problem) => Ok(Err(problem)),
                };
            }
            _ => return Ok(Err(("405 Method Not Allowed", "Only GET and POST"))),
        }
        if let Some((_, kind, data)) = PAGE.iter().find(|(name, ..)| *name == path) {
            let extra = format!("{FRESH}{SAFE}");
            send(stream, head("200 OK", kind, Some(data.len() as u64), &extra).as_bytes(), None)?;
            return send(stream, data, None).map(Ok);
        }
        match path {
            "/api/status" => return json(stream, self.status()),
            "/api/clips" => {
                return match self.card.now() {
                    Use::Busy => json(stream, "[]".into()),
                    _ => json(stream, self.list()),
                }
            }
            _ => {}
        }
        let Some((kind, file)) = path.strip_prefix('/').and_then(|path| path.split_once('/')) else {
            return Ok(Err(("404 Not Found", "There is no such page")));
        };
        // The small pictures do not disturb a recording.
        let is_picture = kind == "picture";
        if let Err(problem) = self.may_use(is_picture) {
            return Ok(Err(problem));
        }
        let Some(clip) = clips::find(&self.card.folder, file) else { return Ok(Err(NOT_FOUND)) };
        match kind {
            "picture" => self.picture(stream, &clip),
            "about" => match self.about(&clip) {
                Some(text) => json(stream, text),
                None => Ok(Err(("422 Unprocessable Content", "This clip is damaged"))),
            },
            "file" => self.file(stream, &clip, request),
            "play" if clip.is_ts() => self.play(stream, &clip, request.query("from").parse().unwrap_or(0.0)),
            _ => Ok(Err(("404 Not Found", "There is no such page"))),
        }
    }

    fn may_use(&self, is_small: bool) -> std::result::Result<(), Problem> {
        match self.card.now() {
            Use::Recording if !is_small => Err(("503 Service Unavailable", "The goggles are recording")),
            Use::Busy => Err(("503 Service Unavailable", "The goggles are working on the card")),
            _ if !self.card.is_there() => Err(("503 Service Unavailable", "There is no card with clips")),
            _ => Ok(()),
        }
    }

    fn status(&self) -> String {
        let now = self.card.now();
        let (free, all) = if now == Use::Busy { None } else { self.card.space() }.unwrap_or_default();
        format!(
            "{{\"recording\":{},\"busy\":{},\"card\":{},\"free\":{free},\"size\":{all},\"downloads\":{},\"name\":{}}}",
            now == Use::Recording,
            now == Use::Busy,
            self.card.is_there(),
            self.downloads.load(SeqCst),
            quoted(&self.name.lock().unwrap()),
        )
    }

    fn list(&self) -> String {
        let current = (self.card.now() == Use::Recording).then(|| self.card.current()).flatten();
        let clips: Vec<String> = clips::all(&self.card.folder)
            .into_iter()
            .filter(|clip| Some(&clip.file) != current.as_ref())
            .map(|clip| format!("{{\"file\":{},\"size\":{},\"time\":{}}}", quoted(&clip.file), clip.size, clip.time))
            .collect();
        format!("[{}]", clips.join(","))
    }

    fn change(&self, path: &str, request: &Request) -> std::result::Result<String, Problem> {
        let _one = self.change.lock().unwrap();
        self.may_use(false)?;
        let folder = &self.card.folder;
        let clip = clips::find(folder, request.query("file")).ok_or(NOT_FOUND)?;
        let failed = |reason| ("409 Conflict", reason);
        match path {
            "/api/delete" => {
                clips::delete(folder, &clip).map_err(failed)?;
                info!("{} deleted", clip.file);
                Ok("{}".into())
            }
            "/api/rename" => {
                let file = clips::rename(folder, &clip, request.query("to")).map_err(failed)?;
                info!("{} is now {file}", clip.file);
                Ok(format!("{{\"file\":{}}}", quoted(&file)))
            }
            _ => Err(("404 Not Found", "There is no such page")),
        }
    }

    fn picture(&self, stream: &mut TcpStream, clip: &Clip) -> Result<std::result::Result<(), Problem>> {
        let Ok(data) = std::fs::read(self.card.folder.join(format!("{}.jpg", clip.name()))) else {
            return Ok(Err(("404 Not Found", "This clip has no picture")));
        };
        // The page asks with the size and time of the clip, so another clip with the same
        // name is another picture.
        let extra = "Cache-Control: private, max-age=604800\r\n";
        send(stream, head("200 OK", "image/jpeg", Some(data.len() as u64), extra).as_bytes(), None)?;
        send(stream, &data, None).map(Ok)
    }

    /// Its length, and for a clip that we have to turn into something else, what a
    /// browser must know for that.
    fn about(&self, clip: &Clip) -> Option<String> {
        let path = self.card.folder.join(&clip.file);
        let known = self.seconds.lock().unwrap().get(&clip.file).filter(|(known, _)| known == clip).map(|k| k.1);
        let seconds = known.unwrap_or_else(|| {
            let seconds = clips::seconds(&path, clip);
            self.seconds.lock().unwrap().insert(clip.file.clone(), (clip.clone(), seconds));
            seconds
        })?;
        Some(format!("{{\"seconds\":{seconds:.3}}}"))
    }

    fn file(&self, stream: &mut TcpStream, clip: &Clip, request: &Request) -> Result<std::result::Result<(), Problem>> {
        let Ok(mut file) = File::open(self.card.folder.join(&clip.file)) else { return Ok(Err(NOT_FOUND)) };
        let (mark, size) = (mark(clip), clip.size);
        // A download that goes on must be of the same clip.
        let is_same = matches!(request.header("if-range"), "") || request.header("if-range") == mark;
        let Ok(range) = (if is_same { request.range(size) } else { Ok(None) }) else {
            let extra = format!("Content-Range: bytes */{size}\r\n");
            return send(stream, head("416 Range Not Satisfiable", "", Some(0), &extra).as_bytes(), None).map(Ok);
        };
        let mut extra = format!("Accept-Ranges: bytes\r\nETag: {mark}\r\n{FRESH}");
        let _counted = request.query("save").eq("1").then(|| {
            extra += &format!("Content-Disposition: attachment; filename*=UTF-8''{}\r\n", encoded(&clip.file));
            Counted::new(&self.downloads)
        });
        let (from, to) = range.unwrap_or((0, size));
        let status = if range.is_some() {
            extra += &format!("Content-Range: bytes {from}-{}/{size}\r\n", to - 1);
            "206 Partial Content"
        } else {
            "200 OK"
        };
        let kind = if clip.is_ts() { "video/mp2t" } else { "video/mp4" };
        send(stream, head(status, kind, Some(to - from), &extra).as_bytes(), None)?;

        file.seek(SeekFrom::Start(from))?;
        let mut file = file.take(to - from);
        let mut watch = Watch::new(&self.card);
        let mut buffer = vec![0; 128 * 1024];
        loop {
            match file.read(&mut buffer)? {
                0 if file.limit() > 0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                0 => return Ok(Ok(())),
                count => send(stream, &buffer[..count], Some(&mut watch))?,
            }
        }
    }

    fn play(&self, stream: &mut TcpStream, clip: &Clip, from: f64) -> Result<std::result::Result<(), Problem>> {
        let Ok(mut file) = File::open(self.card.folder.join(&clip.file)) else { return Ok(Err(NOT_FOUND)) };
        let Ok(index) = Index::new(&mut file) else {
            return Ok(Err(("422 Unprocessable Content", "This clip is damaged")));
        };
        let kind = format!("video/mp4; codecs=\"{}\"", play::codecs(&index));
        let extra = "Cache-Control: no-store\r\n";
        send(stream, head("200 OK", &kind, None, extra).as_bytes(), None)?;
        let mut watch = Watch::new(&self.card);
        play::play(&mut file, &index, from, |piece| send_chunk(stream, piece, &mut watch))?;
        send_chunk(stream, &[], &mut watch).map(Ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_at_home() {
        for host in [
            "hdzero.local",
            "HDZero-2.local:80",
            "hdzero",
            "hdzero.lan",
            "192.168.2.122",
            "192.168.2.122:8080",
            "[fe80::1]:80",
            "localhost:8080",
            "hdzero.local.",
        ] {
            assert!(is_own_name(host), "{host}");
        }
        for host in
            ["", "example.com", "hdzero.local.example.com", "192.168.2.1.example.com", "[x]", ":80", "hdzero.evil"]
        {
            assert!(!is_own_name(host), "{host}");
        }
    }

    #[test]
    fn names_of_files() {
        assert_eq!(encoded("a-1_b.ts"), "a-1_b.ts");
        assert_eq!(encoded("a\"\r\n é"), "a%22%0D%0A%20%C3%A9");
    }
}
