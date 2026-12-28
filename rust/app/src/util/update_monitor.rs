//! Runs a firmware update script and works out what happened.

use std::ffi::{c_char, c_int, CStr};
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::path::Path;

use super::quote::quote;
use crate::c;
use crate::log::{error, info};

/// `update_result_t`. The scripts say what each exit status means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum UpdateResult {
    /// Refused or failed, and nothing was changed.
    Failed,
    /// Finished and checked.
    Done,
    /// No firmware file.
    NotFound,
    /// More than one firmware file.
    Ambiguous,
    /// Failed part way. The goggles need another try.
    Incomplete,
}

/// `update_progress_t`
#[repr(C)]
pub struct Progress {
    /// In percent.
    pub vtx: c_int,
    /// The step that the script does: 0, 1, 6, 45 or 100.
    pub goggle: c_int,
    /// How long the step should take, or 0.
    pub seconds: c_int,
}

impl Progress {
    /// The files that the scripts write to `folder`.
    pub fn read(folder: &Path) -> Self {
        Self {
            vtx: number(&folder.join("progress_vtx")),
            goggle: number(&folder.join("progress_goggle")),
            seconds: number(&folder.join("progress_goggle_secs")),
        }
    }
}

/// Whether the flash is still half updated after a run that ended in `result`.
/// Only a finished update clears it: a second try that is refused before it
/// touches anything changes nothing about the first.
pub fn still_incomplete(before: bool, result: UpdateResult) -> bool {
    result == UpdateResult::Incomplete || (before && result != UpdateResult::Done)
}

/// A longer line than this, with its end, is never an answer.
const LONGEST_ANSWER: usize = 127;

/// Hands each line of a command's output to `line`, and waits for its end. The
/// answer is its exit code, or the raw status if it did not exit by itself.
///
/// Not `std::process::Command`: that needs a newer C library than the goggles'.
fn run_lines(command: &CStr, mut line: impl FnMut(&[u8])) -> io::Result<Result<c_int, c_int>> {
    // SAFETY: two C strings.
    let stream = unsafe { libc::popen(command.as_ptr(), c"r".as_ptr()) };
    if stream.is_null() {
        return Err(io::Error::last_os_error());
    }
    // Read to the very end. Closing the pipe early kills the script on its next
    // line of output, which could be in the middle of writing flash.
    // SAFETY: the stream is open. It owns the descriptor, so this must not close it.
    let output = ManuallyDrop::new(unsafe { File::from_raw_fd(libc::fileno(stream)) });
    let mut output = BufReader::new(&*output);
    let mut text = Vec::new();
    while matches!(output.read_until(b'\n', &mut text), Ok(1..)) {
        line(&text);
        text.clear();
    }
    // SAFETY: opened by popen, and not used after this.
    let status = unsafe { libc::pclose(stream) };
    Ok(if status != -1 && libc::WIFEXITED(status) { Ok(libc::WEXITSTATUS(status)) } else { Err(status) })
}

/// Blocks until the command has ended, so `Done` means there is no work left.
fn run(command: &CStr) -> UpdateResult {
    info!("---{}---", command.to_string_lossy());
    let mut last = Vec::new();
    let status = run_lines(command, |line| {
        let text = line.split(|c| matches!(c, b'\r' | b'\n')).next().unwrap_or_default();
        if !text.is_empty() {
            info!("{}", String::from_utf8_lossy(text));
            last.clear();
            // Only a whole line counts.
            if line.ends_with(b"\n") && line.len() <= LONGEST_ANSWER {
                last.extend_from_slice(text);
            }
        }
    });
    let code = match status {
        Ok(Ok(code)) => code,
        Ok(Err(status)) => {
            error!("update script did not exit normally ({status})");
            return UpdateResult::Incomplete;
        }
        Err(error) => {
            error!("update script did not start: {error}");
            return UpdateResult::Failed;
        }
    };
    info!("update script exited with {code}");
    match (code, last.as_slice()) {
        (2, _) => UpdateResult::Incomplete,
        (0, b"all done") => UpdateResult::Done,
        (0, b"skip") => UpdateResult::NotFound,
        (0, b"repeat") => UpdateResult::Ambiguous,
        _ => UpdateResult::Failed,
    }
}

/// A file that is missing or damaged counts as 0. The script empties it before
/// it writes the next value.
fn number(file: &Path) -> c_int {
    super::leading_number(&std::fs::read_to_string(file).unwrap_or_default()).max(0)
}

#[no_mangle]
unsafe extern "C" fn update_monitor_run(command: *const c_char) -> UpdateResult {
    // SAFETY: the caller passes a C string.
    run(unsafe { CStr::from_ptr(command) })
}

#[no_mangle]
extern "C" fn update_still_incomplete(before: bool, result: UpdateResult) -> bool {
    still_incomplete(before, result)
}

#[no_mangle]
unsafe extern "C" fn update_progress_read(dir: *const c_char, progress: *mut Progress) {
    // SAFETY: the caller passes a C string and a valid pointer.
    unsafe { *progress = Progress::read(&c::path(dir)) }
}

#[no_mangle]
unsafe extern "C" fn update_command_append(command: *mut c_char, size: usize, text: *const c_char) -> c_int {
    // SAFETY: the caller passes a C string in a buffer of `size` bytes, and
    // another C string.
    unsafe {
        let used = c::bytes(command).len();
        let argument = quote(c::bytes(text));
        if used + 1 + argument.len() + 1 > size {
            *command = 0;
            return -1;
        }
        let end = command.cast::<u8>().add(used);
        *end = b' ';
        end.add(1).copy_from_nonoverlapping(argument.as_ptr(), argument.len());
        *end.add(1 + argument.len()) = 0;
    }
    0
}
