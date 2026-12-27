//! The old one-word commands, still sent by `gogglecmd` and the scripts.

use std::io::Result;

use crate::sysv;

/// Each program has a queue of its own, one key after the other.
const KEY: libc::key_t = 0x5680;
pub const RECORDER: u8 = 1;
pub const LIVE_STREAM: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Quit,
    Start,
    Stop,
    LiveStart,
    LiveStop,
    Save,
    AudioStart,
    AudioStop,
    Unknown,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Raw {
    kind: libc::c_long,
    command: libc::c_long,
}

// SAFETY: two longs.
unsafe impl sysv::Message for Raw {}

/// The receiving end. The queue goes away when this is dropped.
pub struct Inbox {
    queue: libc::c_int,
    program: u8,
}

impl Inbox {
    pub fn open(program: u8) -> Result<Self> {
        let key = KEY + (program - RECORDER) as libc::key_t;
        let queue = sysv::open(key, 0).or_else(|_| sysv::open(key, libc::IPC_CREAT | 0o666))?;
        let inbox = Self { queue, program };
        // Drop one command left over from before. The C recorder meant to drop
        // them all but stopped after one, and a `quit` sent by a storage
        // script while the recorder starts has to get through.
        let _ = inbox.receive();
        Ok(inbox)
    }

    pub fn receive(&self) -> Option<Command> {
        let (raw, _) = sysv::receive::<Raw>(self.queue, self.program as _, 0).ok()?;
        Some(match raw.command {
            0 => return None,
            1 => Command::Quit,
            2 => Command::Start,
            3 => Command::Stop,
            4 => Command::LiveStart,
            5 => Command::LiveStop,
            6 => Command::Save,
            7 => Command::AudioStart,
            8 => Command::AudioStop,
            _ => Command::Unknown,
        })
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        let _ = sysv::remove(self.queue);
    }
}
