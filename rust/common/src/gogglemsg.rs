//! The old one-word commands, still sent by `gogglecmd` and the scripts.

use std::io::Result;

use crate::sysv;

const KEY: libc::key_t = 0x5680;
const RECORD: libc::c_long = 1;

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

/// The recorder's end. The queue goes away when this is dropped.
pub struct Inbox(libc::c_int);

impl Inbox {
    pub fn open() -> Result<Self> {
        let inbox = Self(sysv::open(KEY, 0).or_else(|_| sysv::open(KEY, libc::IPC_CREAT | 0o666))?);
        // Drop one command left over from before. The C recorder meant to drop
        // them all but stopped after one, and a `quit` sent by a storage
        // script while the recorder starts has to get through.
        let _ = inbox.receive();
        Ok(inbox)
    }

    pub fn receive(&self) -> Option<Command> {
        let (raw, _) = sysv::receive::<Raw>(self.0, RECORD, 0).ok()?;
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
        let _ = sysv::remove(self.0);
    }
}
