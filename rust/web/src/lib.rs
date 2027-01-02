//! The page with the recordings. The Wi-Fi scripts start it as `rtspLive web`, and
//! browsers on the same network open <http://hdzero.local>.
//!
//! Anyone on the network may use it, so it can only do what the Playback page can:
//! look at clips, rename them and delete them. It leaves the card alone while the
//! goggles record: see `card.rs`.

mod card;
mod clips;
mod codec;
mod http;
mod mdns;
mod mp4;
mod play;
mod power;
mod site;
mod ts;

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use hdhero_common::{error, info, lock, log, network, warning};

use card::Card;
use site::Site;

const LOCK: &str = "/tmp/web_page.pid";

struct Options {
    folder: PathBuf,
    /// Files that say what the recorder and the app are doing.
    state: PathBuf,
    port: u16,
    interface: String,
    /// Come back as soon as it listens, so that the next program finds the port taken.
    background: bool,
}

/// Other values than those of the goggles are for tests.
fn options(mut arguments: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        folder: "/mnt/extsd/DCIM/100HDZRO".into(),
        state: "/tmp".into(),
        port: 80,
        interface: "wlan0".into(),
        background: false,
    };
    while let Some(name) = arguments.next() {
        if name == "--background" {
            options.background = true;
            continue;
        }
        let value = arguments.next().ok_or(format!("{name} needs a value"))?;
        match name.as_str() {
            "--folder" => options.folder = value.into(),
            "--state" => options.state = value.into(),
            "--port" => options.port = value.parse().map_err(|_| "the port has to be a number")?,
            "--interface" => options.interface = value,
            _ => return Err(format!("{name} is not known")),
        }
    }
    Ok(options)
}

/// Returns in a child process. The parent ends when the child has dropped what it gets,
/// or has ended itself. Only for the start, when there is one thread.
fn go_to_background() -> Result<OwnedFd, String> {
    let mut ends = [0; 2];
    // SAFETY: there is room for both.
    if unsafe { libc::pipe(ends.as_mut_ptr()) } < 0 {
        return Err(format!("pipe: {}", io::Error::last_os_error()));
    }
    // SAFETY: both are open, and nobody else has them.
    let [wait, tell] = ends.map(|end| unsafe { OwnedFd::from_raw_fd(end) });
    // SAFETY: there are no other threads that could hold a lock.
    match unsafe { libc::fork() } {
        -1 => Err(format!("fork: {}", io::Error::last_os_error())),
        0 => Ok(tell),
        _ => {
            drop(tell);
            let _ = File::from(wait).read(&mut [0]);
            std::process::exit(0);
        }
    }
}

fn run(arguments: impl Iterator<Item = String>) -> Result<(), String> {
    let options = options(arguments)?;
    let starting = options.background.then(go_to_background).transpose()?;
    let is_for_goggles = options.port == 80;
    let _lock = match is_for_goggles.then(|| lock::only_one(LOCK)) {
        None => None,
        Some(Ok(Some(lock))) => Some(lock),
        Some(Ok(None)) => return Err("already running".into()),
        Some(Err(e)) => return Err(format!("{LOCK}: {e}")),
    };
    // Video comes first, always.
    // SAFETY: changes only how this program is scheduled.
    unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, 10) };

    let listener = http::listen(options.port).map_err(|e| format!("port {}: {e}", options.port))?;
    drop(starting);
    let card = Card::new(options.folder, options.state.clone());
    let site = Arc::new(Site::new(card));
    info!("web page on port {}", options.port);

    let names = Arc::clone(&site);
    let (interface, state) = (options.interface, options.state);
    let responder = std::thread::Builder::new().name("mdns".into()).spawn(move || loop {
        let said = mdns::run(
            || network::address_of(&interface),
            |name| {
                info!("the name is {name}.local");
                // Each time that the goggles get an address.
                match power::stay_awake(&interface) {
                    Ok(()) => info!("{interface} stays awake"),
                    Err(e) => info!("{interface} decides itself when it sleeps: {e}"),
                }
                names.set_name(name);
                // For the WiFi page of the menu.
                let _ = std::fs::write(state.join("web_page.name"), format!("{name}.local"));
            },
        );
        // The address still works. Port 5353 may be free later.
        warning!("no name in the network: {said:?}");
        std::thread::sleep(Duration::from_secs(10));
    });
    if let Err(e) = responder {
        error!("mdns thread: {e}");
    }
    http::serve(listener, move |stream| site.talk(stream))
}

/// `arguments` are those after the name of the program.
pub fn main(arguments: impl Iterator<Item = String>) -> ExitCode {
    let result = run(arguments);
    if let Err(reason) = &result {
        error!("web page: {reason}");
    }
    log::flush();
    ExitCode::from(u8::from(result.is_err()))
}
