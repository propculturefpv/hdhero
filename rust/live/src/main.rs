//! The live stream server, `rtspLive`. The Wi-Fi scripts start it, and viewers
//! open `rtsp://<goggles>:8554/hdzero`.
//!
//! `rtspLive web` is another program in the same file: the page with the recordings, see
//! `rust/web`. Both run side by side.
//!
//! The recorder encodes the picture, and only while `Reader` says that someone
//! wants it.

mod media;
mod net;
mod rtp;
mod rtsp;
mod server;

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use hdhero_common::gogglemsg::{self, Command, Inbox};
use hdhero_common::ini::Ini;
use hdhero_common::{debug, error, lock, log, record_conf};

use media::Codec;
use server::{Server, Settings};

const LOCK: &str = "/tmp/live.pid";
const LONGEST_NAME: usize = 16;

static ENDED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    ENDED.store(true, Relaxed);
}

fn settings(ini: &Ini) -> Settings {
    let name = ini.get("live", "name").filter(|name| !name.is_empty()).unwrap_or("hdzero".into());
    Settings {
        codec: if ini.bool("venc_live", "h265", true) { Codec::H265 } else { Codec::H264 },
        name: name.chars().take(LONGEST_NAME).collect(),
        port: ini.int("live", "port", 8554) as u16,
        multicast: ini.bool("live", "multicast", true),
    }
}

fn run() -> Result<(), String> {
    let _lock = match lock::only_one(LOCK) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Err("already running".into()),
        Err(e) => return Err(format!("{LOCK}: {e}")),
    };
    // The Wi-Fi script ends us with a signal. Without a word to the recorder it
    // would go on encoding for nobody.
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: the handler only sets a flag.
        unsafe { libc::signal(signal, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
    let config = record_conf::find();
    debug!("live stream: config {config}");
    let mut server = Server::new(settings(&Ini::load(&config))).map_err(|e| format!("cannot listen: {e}"))?;
    let inbox = Inbox::open(gogglemsg::LIVE_STREAM).map_err(|e| error!("no command queue: {e}")).ok();
    while !ENDED.load(Relaxed) {
        server.step();
        match inbox.as_ref().and_then(Inbox::receive) {
            Some(Command::Quit) => break,
            Some(Command::Start) => server.tell(true),
            Some(Command::Stop) => server.tell(false),
            _ => {}
        }
    }
    debug!("live stream: end");
    Ok(())
}

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("-v") {
        println!("version: {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if std::env::args().nth(1).as_deref() == Some("web") {
        return web::main(std::env::args().skip(2));
    }
    let result = run();
    if let Err(reason) = &result {
        error!("live stream: {reason}");
    }
    log::flush();
    if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
