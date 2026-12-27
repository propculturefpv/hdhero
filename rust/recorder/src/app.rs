//! The recorder process: start, commands, end.

use std::fs;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use hdhero_common::gogglemsg::{self, Inbox};
use hdhero_common::time::tick_ms;
use hdhero_common::{control, debug, error, trace};

use crate::recorder::Recorder;
use crate::{status, venc};

/// Told by the scripts and the app. Do not change without them.
const VERSION: &str = "1.0.0929";
const OLD_CONFIG: &str = "/data/confs/record.conf";
const CONTROL_FOLDER: &str = "/tmp/hdz-dvr-control";
const TICK_MS: u32 = 500;

pub fn main() -> ExitCode {
    let argument = std::env::args().nth(1);
    if argument.as_deref() == Some("-v") {
        println!("version: {VERSION}");
        return ExitCode::SUCCESS;
    }
    debug!("record start");
    let _lock = match status::only_one() {
        Ok(Some(lock)) => lock,
        Ok(None) => return fail("already running"),
        Err(e) => return fail(&format!("{}: {e}", status::LOCK)),
    };
    trace::start();

    let config = argument.as_ref().filter(|path| Path::new(path).is_file()).cloned().unwrap_or_else(find_config);
    debug!("config: {config}");
    let requests = control::Server::open().map_err(|e| error!("no control queue: {e}")).ok();
    let mut recorder = Recorder::new(config);
    if venc::init().is_ok() {
        serve(&mut recorder, requests.as_ref(), argument.is_none());
    }
    debug!("exit");
    recorder.shut_down();
    venc::exit();
    // Only now, with everything closed: a request still waiting then fails at
    // once, and the app goes to our successor.
    drop(requests);
    hdhero_common::log::flush();
    ExitCode::SUCCESS
}

fn fail(reason: &str) -> ExitCode {
    error!("{reason}");
    hdhero_common::log::flush();
    ExitCode::FAILURE
}

/// Prefer the file next to the program, which the app writes before every
/// recording. The one in /data is an old copy and may name another file type.
fn find_config() -> String {
    let folder =
        std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_str()?.to_owned())).unwrap_or_default();
    let ours = format!("{folder}/confs/record.conf");
    if Path::new(&ours).is_file() {
        ours
    } else if Path::new(OLD_CONFIG).is_file() {
        trace::write("rec", format_args!("config_select FALLBACK conf='{OLD_CONFIG}' appConf='{ours}'"));
        OLD_CONFIG.into()
    } else {
        format!("{folder}/record.conf")
    }
}

fn serve(recorder: &mut Recorder, requests: Option<&control::Server>, retry_config: bool) {
    let inbox = match Inbox::open() {
        Ok(inbox) => Some(inbox),
        Err(e) => {
            error!("no command queue: {e}");
            None
        }
    };
    let mut last_tick = 0;
    let mut now = 0;
    loop {
        if let Some((server, request)) = requests.and_then(|server| Some((server, server.receive()?))) {
            answer(recorder, server, &request);
            continue;
        }
        match inbox.as_ref().and_then(Inbox::receive) {
            Some(gogglemsg::Command::Quit) => return,
            Some(gogglemsg::Command::Start) if !recorder.paused => {
                if recorder.encoding() {
                    trace::write(
                        "rec",
                        format_args!("START while recording: skip reload, packType='{}'", recorder.params.kind),
                    );
                } else {
                    if retry_config && recorder.config == OLD_CONFIG {
                        recorder.config = find_config();
                    }
                    recorder.load_params();
                }
                recorder.want_start();
                last_tick = now;
            }
            Some(gogglemsg::Command::Stop) => {
                recorder.want_stop();
                last_tick = now;
            }
            Some(gogglemsg::Command::Save) => {
                // The app owns its own files and may be deleting them.
                if !recorder.config.starts_with(CONTROL_FOLDER) {
                    recorder.save_config();
                }
            }
            Some(gogglemsg::Command::AudioStart) => recorder.play_sound(),
            Some(gogglemsg::Command::AudioStop) => recorder.stop_sound(),
            Some(gogglemsg::Command::LiveStart) if !recorder.paused => {
                recorder.stream_enabled = true;
                recorder.start_stream();
            }
            Some(gogglemsg::Command::LiveStop) => {
                // Sent when the video input is switched. Capture and encoder
                // have to start again for the new picture size. The stream
                // comes back by itself if someone watches.
                recorder.want_stop();
                recorder.stop_stream();
            }
            _ => {
                recorder.stream_if_watched();
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        now = tick_ms();
        if now.wrapping_sub(last_tick) >= TICK_MS {
            recorder.tick();
            last_tick = now;
        }
    }
}

/// Do what the app asks, and answer when it is really done: after a stop, the
/// file is finished and closed.
fn answer(recorder: &mut Recorder, server: &control::Server, request: &control::Request) {
    // SAFETY: signal 0 only asks if the process exists.
    if unsafe { libc::kill(request.owner() as libc::pid_t, 0) } != 0 {
        return;
    }
    trace::set_enabled(request.trace_enabled());
    // After a refusal stay with the last good file, so that the app can delete
    // all the others it wrote.
    let accepted = recorder.config.clone();
    let result = carry_out(recorder, request);
    if result.is_err() {
        recorder.config = accepted;
    }
    if let Err(e) = server.reply(request, result.err().unwrap_or(0), recorder.recording()) {
        error!("could not answer the app: {e}");
    }
}

fn carry_out(recorder: &mut Recorder, request: &control::Request) -> Result<(), i32> {
    use control::Command::*;
    if matches!(request.command, Start | Config | LiveStop) {
        check_config(&request.config, request.owner())?;
        recorder.config = request.config.clone();
    }
    match request.command {
        Hello | Config => Ok(()),
        Start => {
            if recorder.recording() {
                return Err(libc::EBUSY);
            }
            // Refuse rather than record in another format than asked for.
            if !matches!(recorder.ini().get("record", "type").as_deref(), Some("ts" | "mp4")) {
                return Err(libc::EINVAL);
            }
            recorder.load_params();
            recorder.check_disk();
            recorder.want_start();
            if !recorder.recording() {
                return Err(libc::EIO);
            }
            recorder.paused = false;
            Ok(())
        }
        Stop | Pause | LiveStop => {
            recorder.close_failed = false;
            recorder.want_stop();
            if request.command != Stop {
                recorder.paused = request.command == Pause;
                recorder.stop_stream();
            }
            if recorder.recording() {
                Err(libc::EBUSY)
            } else if recorder.close_failed {
                Err(libc::EIO)
            } else {
                Ok(())
            }
        }
    }
}

/// Only take a file that the app wrote for this, in its own private folder.
fn check_config(path: &str, owner: u32) -> Result<(), i32> {
    let folder = format!("{CONTROL_FOLDER}/{owner}");
    let number = path
        .strip_prefix(&folder)
        .and_then(|rest| rest.strip_prefix("/record-"))
        .and_then(|rest| rest.strip_suffix(".conf"))
        .filter(|number| number.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|number| number.parse::<u32>().ok());
    if number.is_none_or(|n| n == 0) {
        return Err(libc::EINVAL);
    }
    // SAFETY: no arguments.
    let me = unsafe { libc::geteuid() };
    let info = fs::symlink_metadata(&folder).map_err(|_| libc::EACCES)?;
    if !info.is_dir() || info.uid() != me || info.mode() & 0o077 != 0 {
        return Err(libc::EACCES);
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|e| e.raw_os_error().unwrap_or(libc::EIO))?;
    let info = file.metadata().map_err(|_| libc::EINVAL)?;
    if !info.is_file() || info.uid() != me || !(1..=65536).contains(&info.len()) {
        return Err(libc::EINVAL);
    }
    Ok(())
}
