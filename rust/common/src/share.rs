//! Encoded video for the live stream server, handed over in shared memory.
//!
//! The recorder has a `Share`, the server a `Reader`. The layout is that of the C
//! programs they replaced:
//!
//!   2 bytes: does a client want video, audio
//!   2 x 56 slot headers of 16 bytes, for video and for audio
//!   56 video slots of 10 KiB, then 56 audio slots of 1 KiB
//!
//! A slot belongs to the writer while its first byte is 1 and to the reader
//! while it is 0. Sound is not streamed; its part stays empty.

use std::ptr;
use std::sync::atomic::{
    AtomicU8,
    Ordering::{Acquire, Release},
};

use crate::{error, warning};

const KEY: libc::key_t = 0x56_8066;
const SLOTS: usize = 56;
const HEADER: usize = 16;
const VIDEO: usize = 10 * 1024;
const AUDIO: usize = 1024;
const HEADERS_AT: usize = 2;
const DATA_AT: usize = HEADERS_AT + 2 * SLOTS * HEADER;
const TOTAL: usize = DATA_AT + SLOTS * (VIDEO + AUDIO);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Frame {
    Key = 1,
    Delta = 2,
    /// Stream headers, and anything that is neither of the above.
    Headers = 4,
}

pub struct Share {
    base: *mut u8,
    /// Shared memory id, or -1 in tests.
    id: libc::c_int,
    next: usize,
    /// Frames lost since the buffer was last full. Then only a key frame helps.
    dropped: u32,
}

// SAFETY: the pointer is to shared memory that stays mapped until drop, and
// methods that write take &mut self.
unsafe impl Send for Share {}

/// Whoever comes first makes the memory.
fn attach() -> std::io::Result<(libc::c_int, *mut u8)> {
    // SAFETY: plain system calls; the results are checked.
    unsafe {
        let id = libc::shmget(KEY, TOTAL, libc::IPC_CREAT | 0o644);
        if id == -1 {
            return Err(std::io::Error::last_os_error());
        }
        let base = libc::shmat(id, ptr::null(), 0);
        if base as isize == -1 {
            return Err(std::io::Error::last_os_error());
        }
        Ok((id, base.cast()))
    }
}

/// # Safety
/// `base` must point to TOTAL bytes that stay there for as long as 'a.
unsafe fn byte<'a>(base: *mut u8, at: usize) -> &'a AtomicU8 {
    assert!(at < TOTAL);
    // SAFETY: inside the memory, by the line above.
    unsafe { AtomicU8::from_ptr(base.add(at)) }
}

impl Share {
    pub fn open() -> std::io::Result<Self> {
        let (id, base) = attach()?;
        let mut share = Self { base, id, next: 0, dropped: 0 };
        share.byte(0).store(0, Release);
        share.byte(1).store(0, Release);
        share.reset();
        Ok(share)
    }

    fn byte(&self, at: usize) -> &AtomicU8 {
        // SAFETY: the mapping lives as long as self.
        unsafe { byte(self.base, at) }
    }

    fn write(&mut self, at: usize, bytes: &[u8]) {
        assert!(at + bytes.len() <= TOTAL);
        // SAFETY: inside the mapping, and only the writer touches a slot whose
        // first byte is 1.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), self.base.add(at), bytes.len()) }
    }

    /// Does a client want the picture?
    pub fn connected(&mut self) -> bool {
        let connected = self.byte(0).load(Acquire) != 0;
        if !connected {
            self.next = 0;
        }
        connected
    }

    /// Throw away what the reader has not fetched. A new encoder run starts a
    /// new stream, and the reader must not join it to the old one.
    pub fn reset(&mut self) {
        for slot in 0..2 * SLOTS {
            self.byte(HEADERS_AT + slot * HEADER).store(1, Release);
        }
        self.next = 0;
    }

    /// Pass on a frame. When the reader is too slow, drop frames up to the next
    /// key frame, since those in between cannot be shown.
    pub fn add_video(&mut self, data: &[u8], frame: Frame, millis: u32) {
        if self.dropped > 0 {
            if frame != Frame::Key {
                self.dropped += 1;
                return;
            }
            warning!("live stream: reader too slow, {} frames dropped", self.dropped);
            self.dropped = 0;
        }
        let pieces = data.len().div_ceil(VIDEO);
        for (i, piece) in data.chunks(VIDEO).enumerate() {
            if !self.connected() {
                return;
            }
            let header = HEADERS_AT + self.next * HEADER;
            if self.byte(header).load(Acquire) != 1 {
                self.dropped += 1;
                return;
            }
            let position = match (i == 0, i + 1 == pieces) {
                (true, false) => 0,
                (false, false) => 1,
                (false, true) => 2,
                (true, true) => 3,
            };
            self.write(DATA_AT + self.next * VIDEO, piece);
            self.write(header + 1, &[frame as u8, 1, position]);
            self.write(header + 4, &(millis as u64).to_le_bytes());
            self.write(header + 12, &(piece.len() as u32).to_le_bytes());
            self.byte(header).store(0, Release);
            self.next = (self.next + 1) % SLOTS;
        }
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        if self.id == -1 {
            return;
        }
        // SAFETY: mapped by open(), and not used after this.
        let result = unsafe { (libc::shmdt(self.base.cast()), libc::shmctl(self.id, libc::IPC_RMID, ptr::null_mut())) };
        if result != (0, 0) {
            error!("live stream: could not remove the shared memory");
        }
    }
}

/// The live stream server's end.
pub struct Reader {
    base: *mut u8,
    id: libc::c_int,
    next: usize,
    picture: Vec<u8>,
    /// `picture` has the beginning of a frame and waits for the rest.
    begun: bool,
}

/// A whole frame, or stream headers.
pub struct Picture<'a> {
    pub data: &'a [u8],
    /// `None`: not a kind we know.
    pub frame: Option<Frame>,
    pub millis: u32,
}

impl Reader {
    /// Open the memory and tell the recorder that we want the picture.
    pub fn connect() -> std::io::Result<Self> {
        let (id, base) = attach()?;
        let mut reader = Self { base, id, next: 0, picture: Vec::new(), begun: false };
        reader.byte(0).store(0, Release);
        reader.release_all();
        reader.ask();
        Ok(reader)
    }

    /// Say again that we want the picture. A recorder that starts clears that.
    pub fn ask(&self) {
        self.byte(0).store(1, Release);
    }

    /// The recorder removes the memory when it ends, and a new recorder makes
    /// its own. Then nothing will ever come through this one.
    pub fn is_stale(&self) -> bool {
        // SAFETY: no pointers.
        unsafe { libc::shmget(KEY, 0, 0) != self.id }
    }

    fn byte(&self, at: usize) -> &AtomicU8 {
        // SAFETY: the mapping lives as long as self.
        unsafe { byte(self.base, at) }
    }

    fn release_all(&mut self) {
        for slot in 0..SLOTS {
            self.byte(HEADERS_AT + slot * HEADER).store(1, Release);
        }
    }

    fn filled(&self, slot: usize) -> bool {
        self.byte(HEADERS_AT + slot * HEADER).load(Acquire) == 0
    }

    fn header<const N: usize>(&self, slot: usize, at: usize) -> [u8; N] {
        std::array::from_fn(|i| self.byte(HEADERS_AT + slot * HEADER + at + i).load(Acquire))
    }

    /// The next whole frame, if there is one.
    pub fn read(&mut self) -> Option<Picture<'_>> {
        loop {
            if !self.filled(self.next) {
                // The writer starts again at the first slot when it saw nobody
                // connected for a moment. Look for where it is now.
                let found = (1..SLOTS).map(|i| (self.next + i) % SLOTS).find(|slot| self.filled(*slot))?;
                self.next = found;
            }
            let slot = self.next;
            let [kind, _, position] = self.header(slot, 1);
            let millis = u32::from_le_bytes(self.header(slot, 4));
            let length = (u32::from_le_bytes(self.header(slot, 12)) as usize).min(VIDEO);
            // 0: first part, 1: middle, 2: last, 3: all of it.
            let (first, last) = (position == 0 || position == 3, position == 2 || position == 3);
            if first {
                self.picture.clear();
                self.begun = true;
            }
            if self.begun {
                // SAFETY: inside the mapping, and a filled slot is ours.
                let part = unsafe { std::slice::from_raw_parts(self.base.add(DATA_AT + slot * VIDEO), length) };
                self.picture.extend_from_slice(part);
            }
            self.byte(HEADERS_AT + slot * HEADER).store(1, Release);
            self.next = (slot + 1) % SLOTS;
            if last && std::mem::take(&mut self.begun) {
                let frame = match kind {
                    1 => Some(Frame::Key),
                    2 => Some(Frame::Delta),
                    4 => Some(Frame::Headers),
                    _ => None,
                };
                return Some(Picture { data: &self.picture, frame, millis });
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.byte(0).store(0, Release);
        if self.id != -1 {
            // SAFETY: mapped by connect(), and not used after this.
            unsafe { libc::shmdt(self.base.cast()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::Relaxed;

    fn share(memory: &mut [u8]) -> Share {
        let mut share = Share { base: memory.as_mut_ptr(), id: -1, next: 17, dropped: 0 };
        share.byte(0).store(1, Relaxed);
        share.reset();
        share
    }

    fn header(share: &Share, slot: usize) -> Vec<u8> {
        (0..HEADER).map(|i| share.byte(HEADERS_AT + slot * HEADER + i).load(Relaxed)).collect()
    }

    #[test]
    fn a_frame_is_cut_into_slots() {
        let mut memory = vec![0; TOTAL];
        let mut share = share(&mut memory);
        let frame: Vec<u8> = (0..2 * VIDEO + 5).map(|i| i as u8).collect();
        share.add_video(&frame, Frame::Key, 0x01020304);
        share.add_video(&[9], Frame::Delta, 5);
        assert_eq!(header(&share, 0), [0, 1, 1, 0, 4, 3, 2, 1, 0, 0, 0, 0, 0, 0x28, 0, 0]);
        assert_eq!(header(&share, 1)[..4], [0, 1, 1, 1]);
        assert_eq!(header(&share, 2), [0, 1, 1, 2, 4, 3, 2, 1, 0, 0, 0, 0, 5, 0, 0, 0]);
        assert_eq!(header(&share, 3)[..5], [0, 2, 1, 3, 5]);
        assert_eq!(memory[DATA_AT..DATA_AT + frame.len()], frame);
    }

    #[test]
    fn a_slow_reader_gets_the_next_key_frame() {
        let mut memory = vec![0; TOTAL];
        let mut share = share(&mut memory);
        for _ in 0..SLOTS + 3 {
            share.add_video(&[1], Frame::Delta, 0);
        }
        assert_eq!((share.dropped, share.next), (3, 0));
        share.byte(HEADERS_AT).store(1, Relaxed); // The reader took one.
        share.add_video(&[2], Frame::Delta, 0);
        assert_eq!((share.dropped, share.next), (4, 0));
        share.add_video(&[3], Frame::Key, 0);
        assert_eq!((share.dropped, share.next), (0, 1));
    }

    #[test]
    fn a_reset_empties_the_ring_and_keeps_the_client() {
        let mut memory = vec![0; TOTAL];
        let mut share = share(&mut memory);
        share.add_video(&[1], Frame::Key, 0);
        share.reset();
        assert!(share.connected() && share.next == 0);
        assert!((0..2 * SLOTS).all(|slot| header(&share, slot)[0] == 1));
        share.byte(0).store(0, Relaxed);
        share.add_video(&[1], Frame::Key, 0);
        assert_eq!(header(&share, 0)[0], 1); // Nobody is watching.
    }

    fn reader(memory: &mut [u8]) -> Reader {
        Reader { base: memory.as_mut_ptr(), id: -1, next: 0, picture: Vec::new(), begun: false }
    }

    #[test]
    fn the_reader_gets_whole_frames() {
        let mut memory = vec![0; TOTAL];
        let mut share = share(&mut memory);
        let mut reader = reader(&mut memory);
        assert!(reader.read().is_none());
        for round in 0..100u32 {
            let size = [1, VIDEO, VIDEO + 1, 5 * VIDEO - 3][round as usize % 4];
            let frame: Vec<u8> = (0..size).map(|i| (i as u32 * 7 + round) as u8).collect();
            share.add_video(&[5], Frame::Headers, round);
            share.add_video(&frame, Frame::Key, round * 1000);
            let headers = reader.read().unwrap();
            assert_eq!((headers.data, headers.frame, headers.millis), (&[5u8][..], Some(Frame::Headers), round));
            let picture = reader.read().unwrap();
            assert!(picture.data == frame && picture.frame == Some(Frame::Key) && picture.millis == round * 1000);
            assert!(reader.read().is_none());
        }
        assert_eq!(share.dropped, 0);
    }

    #[test]
    fn the_reader_skips_what_is_cut_off_and_follows_a_restart() {
        let mut memory = vec![0; TOTAL];
        let mut share = share(&mut memory);
        let mut reader = reader(&mut memory);
        share.add_video(&vec![1; 30 * VIDEO], Frame::Key, 1);
        share.add_video(&vec![2; 30 * VIDEO], Frame::Delta, 2); // Does not fit.
        assert_eq!(reader.read().unwrap().data.len(), 30 * VIDEO);
        assert!(reader.read().is_none());
        share.add_video(&[3], Frame::Key, 3);
        assert_eq!(reader.read().unwrap().data, [3]);
        share.reset();
        share.add_video(&[4], Frame::Key, 4);
        assert_eq!(reader.read().unwrap().data, [4]);
    }
}
