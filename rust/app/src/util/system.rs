//! Runs shell commands on the goggles.
//!
//! The emulator only writes them to the log. They set up the display, Wi-Fi and
//! even the root password, which must never happen on someone's computer.

use std::ffi::{c_char, c_int, CStr};

use crate::log::{debug, info};

/// The answer is the raw exit status that C's `system` gives.
pub fn shell(command: &CStr) -> c_int {
    if cfg!(feature = "emulator") {
        info!("  [emulator] not executed (host-safe no-op)");
        return 0;
    }
    // SAFETY: a C string.
    unsafe { libc::system(command.as_ptr()) }
}

/// For a command that is written in this program.
#[cfg(not(feature = "goggle"))]
pub fn execute(command: &str) {
    info!("System Execute: {command}");
    if let Ok(command) = std::ffi::CString::new(command) {
        shell(&command);
    }
}

/// Run a script and copy what it prints to the log.
fn run_logged(command: &CStr) -> c_int {
    if cfg!(feature = "emulator") {
        return shell(command);
    }
    let command = command.to_bytes();
    let log = [b"/tmp/", super::filesystem::basename(command), b".log\0"].concat();
    let line = [command, b" > ", &log[..log.len() - 1], b" 2>&1\0"].concat();
    let (Ok(log), Ok(line)) = (CStr::from_bytes_with_nul(&log), CStr::from_bytes_with_nul(&line)) else { return -1 };
    let status = shell(line);
    // SAFETY: a C string.
    for line in std::fs::read(unsafe { crate::c::path(log.as_ptr()) }).unwrap_or_default().split(|&c| c == b'\n') {
        if !line.is_empty() {
            debug!("{}", String::from_utf8_lossy(line).trim_end_matches('\r'));
        }
    }
    status
}

#[no_mangle]
unsafe extern "C" fn system_exec(command: *const c_char) -> c_int {
    // SAFETY: the caller passes a C string.
    let command = unsafe { CStr::from_ptr(command) };
    info!("System Execute: {}", command.to_string_lossy());
    shell(command)
}

#[no_mangle]
unsafe extern "C" fn system_script(command: *const c_char) -> c_int {
    // SAFETY: the caller passes a C string.
    let command = unsafe { CStr::from_ptr(command) };
    info!("System Script: {}", command.to_string_lossy());
    run_logged(command)
}

#[cfg(not(feature = "emulator"))]
#[test]
fn a_script_leaves_its_output_and_status() {
    let script = std::env::temp_dir().join(format!("script-{}.sh", std::process::id()));
    std::fs::write(&script, "echo out; echo err >&2; exit 3").unwrap();
    let command = std::ffi::CString::new(format!("sh {}", script.display())).unwrap();
    assert_eq!(libc::WEXITSTATUS(run_logged(&command)), 3);
    let log = format!("/tmp/{}.log", script.file_name().unwrap().to_str().unwrap());
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "out\nerr\n");
    std::fs::remove_file(log).unwrap();
    std::fs::remove_file(script).unwrap();
}
