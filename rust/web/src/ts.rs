//! Reads the recorder's `.ts` files. Browsers cannot.

use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};

use crate::codec::{is_key, Codec, Headers};

const PACKET: usize = 188;
const SYNC: u8 = 0x47;
/// Read from the card at once.
const BLOCK: usize = PACKET * 512;
/// A picture is never this large. Without the limit, a damaged file could fill the
/// memory.
const LARGEST_PICTURE: usize = 8 << 20;
/// Times are in units of 1/90000 s, and begin again after 26 hours.
pub const SECOND: u64 = 90_000;
const TIMES: u64 = 1 << 33;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Video,
    Sound,
}

/// A picture, or some sound.
#[derive(Debug)]
pub struct Part {
    pub track: Track,
    /// When to show it, and when to decode it.
    pub shown: u64,
    pub decoded: u64,
    pub data: Vec<u8>,
}

/// Which packets belong to what.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Program {
    table: Option<u16>,
    pub video: Option<(u16, Codec)>,
    pub sound: Option<u16>,
}

pub struct Parts<R> {
    input: R,
    buffer: Vec<u8>,
    at: usize,
    pub program: Program,
    /// What is not complete yet.
    open: [Option<Part>; 2],
    ready: VecDeque<Part>,
    ended: bool,
}

fn number(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}

impl<R: Read> Parts<R> {
    pub fn new(input: R, program: Program) -> Self {
        let (buffer, ready) = (Vec::new(), VecDeque::new());
        Self { input, buffer, at: 0, program, open: [None, None], ready, ended: false }
    }

    /// `None` at the end.
    pub fn next(&mut self) -> Result<Option<Part>> {
        loop {
            if let Some(part) = self.ready.pop_front() {
                return Ok(Some(part));
            }
            if self.ended {
                return Ok(None);
            }
            match self.packet()? {
                Some(packet) => self.take(&packet),
                None => {
                    self.ended = true;
                    self.ready.extend(self.open.iter_mut().filter_map(Option::take));
                }
            }
        }
    }

    fn packet(&mut self) -> Result<Option<[u8; PACKET]>> {
        loop {
            while self.buffer.len() - self.at < PACKET {
                self.buffer.drain(..std::mem::take(&mut self.at));
                let had = self.buffer.len();
                self.buffer.resize(had + BLOCK, 0);
                let count = match self.input.read(&mut self.buffer[had..]) {
                    Err(e) if e.kind() == ErrorKind::Interrupted => 0,
                    other => {
                        let count = other?;
                        if count == 0 {
                            return Ok(None); // A packet that was cut off is no use.
                        }
                        count
                    }
                };
                self.buffer.truncate(had + count);
            }
            let rest = &self.buffer[self.at..];
            if rest[0] == SYNC {
                self.at += PACKET;
                return Ok(rest.first_chunk().copied());
            }
            self.at += rest.iter().position(|&byte| byte == SYNC).unwrap_or(rest.len());
        }
    }

    fn take(&mut self, packet: &[u8; PACKET]) {
        let id = number(&packet[1..]) & 0x1fff;
        let begins = packet[1] & 0x40 != 0;
        let has_data = packet[3] & 0x10 != 0;
        let start = if packet[3] & 0x20 != 0 { 5 + usize::from(packet[4]) } else { 4 };
        let Some(data) = packet.get(start..).filter(|_| has_data) else { return };
        if id == 0 || Some(id) == self.program.table {
            if begins {
                self.read_table(id, data);
            }
            return;
        }
        let track = match self.program {
            Program { video: Some((video, _)), .. } if id == video => Track::Video,
            Program { sound: Some(sound), .. } if id == sound => Track::Sound,
            _ => return,
        };
        let open = &mut self.open[track as usize];
        if begins {
            self.ready.extend(open.take());
            *open = begin(track, data);
        } else if let Some(part) = open {
            if part.data.len() > LARGEST_PICTURE {
                *open = None;
            } else {
                part.data.extend_from_slice(data);
            }
        }
    }

    /// Both tables fit in one packet.
    fn read_table(&mut self, id: u16, data: &[u8]) {
        let Some(table) = data.first().and_then(|&skip| data.get(1 + usize::from(skip)..)) else { return };
        let Some(length) = table.get(1..3).map(|bytes| usize::from(number(bytes) & 0xfff)) else { return };
        // Its end has a checksum of 4 bytes.
        let Some(table) = table.get(..(3 + length).saturating_sub(4)) else { return };
        if id == 0 {
            let programs = table.get(8..).unwrap_or_default().chunks_exact(4);
            self.program.table = programs.filter(|p| number(p) != 0).map(|p| number(&p[2..]) & 0x1fff).next();
            return;
        }
        let Some(skip) = table.get(10..12).map(|bytes| usize::from(number(bytes) & 0xfff)) else { return };
        let mut streams = table.get(12 + skip..).unwrap_or_default();
        while let Some((stream, rest)) = streams.split_at_checked(5) {
            let id = number(&stream[1..]) & 0x1fff;
            match stream[0] {
                0x1b => self.program.video = Some((id, Codec::H264)),
                0x24 => self.program.video = Some((id, Codec::H265)),
                0x0f => self.program.sound = Some(id),
                _ => {}
            }
            streams = rest.get(usize::from(number(&stream[3..]) & 0xfff)..).unwrap_or_default();
        }
    }
}

fn begin(track: Track, data: &[u8]) -> Option<Part> {
    let head = data.get(..9).filter(|head| head[..3] == [0, 0, 1])?;
    let time = |at: usize| {
        let b: &[u8; 5] = data.get(at..)?.first_chunk()?;
        let [a, b, c, d, e] = b.map(u64::from);
        Some((a >> 1 & 7) << 30 | b << 22 | (c >> 1) << 15 | d << 7 | e >> 1)
    };
    let shown = if head[7] & 0x80 != 0 { time(9)? } else { return None };
    let decoded = if head[7] & 0x40 != 0 { time(14)? } else { shown };
    let data = data.get(9 + usize::from(head[8])..)?.to_vec();
    Some(Part { track, shown, decoded, data })
}

/// What has to be known to play a file from any place.
pub struct Index {
    pub program: Program,
    pub headers: Headers,
    /// The header of the first piece of sound.
    pub sound: Option<[u8; 7]>,
    size: u64,
    first: u64,
    last: u64,
}

fn nothing(what: &str) -> Error {
    Error::new(ErrorKind::InvalidData, what)
}

fn go(file: &mut (impl Read + Seek), at: u64) -> Result<()> {
    file.seek(SeekFrom::Start(at / PACKET as u64 * PACKET as u64)).map(drop)
}

impl Index {
    pub fn new(file: &mut (impl Read + Seek)) -> Result<Self> {
        const NEAR: u64 = 16 << 20;
        let size = file.seek(SeekFrom::End(0))?;
        go(file, 0)?;
        let mut parts = Parts::new(file.by_ref().take(NEAR), Program::default());
        let (mut start, mut sound) = (None, None);
        while start.is_none() || (sound.is_none() && parts.program.sound.is_some()) {
            let Some(part) = parts.next()? else { break };
            match (part.track, parts.program.video) {
                (Track::Video, Some((_, codec))) if start.is_none() && is_key(codec, &part.data) => {
                    start = Headers::find(codec, &part.data).map(|headers| (headers, part.decoded));
                }
                (Track::Sound, _) if sound.is_none() => {
                    sound = part.data.first_chunk().copied().filter(|head| head[0] == 0xff && head[1] & 0xf6 == 0xf0);
                    if sound.is_none() {
                        parts.program.sound = None; // Not AAC.
                    }
                }
                _ => {}
            }
        }
        let mut program = parts.program;
        if sound.is_none() {
            program.sound = None;
        }
        let (headers, first) = start.ok_or_else(|| nothing("no video"))?;
        let mut index = Self { program, headers, sound, size, first, last: 0 };
        for back in [1 << 20, 8 << 20, 64 << 20] {
            go(file, size.saturating_sub(back))?;
            let mut parts = Parts::new(file.by_ref(), program);
            let mut previous = None;
            while let Some(part) = parts.next()? {
                let Some(time) = index.time(part.decoded).filter(|_| part.track == Track::Video) else { continue };
                // The last picture is shown for as long as the one before it.
                index.last = time + previous.map_or(0, |previous| time.saturating_sub(previous)).min(SECOND);
                previous = Some(time);
            }
            if previous.is_some() {
                break;
            }
        }
        Ok(index)
    }

    /// Since the first picture. Sound can begin a little before it.
    pub fn since_start(&self, time: u64) -> i64 {
        let since = time.wrapping_sub(self.first) % TIMES;
        since as i64 - if since < TIMES / 2 { 0 } else { TIMES as i64 }
    }

    /// `None` if it is before the first picture.
    pub fn time(&self, time: u64) -> Option<u64> {
        self.since_start(time).try_into().ok()
    }

    pub fn seconds(&self) -> f64 {
        self.last as f64 / SECOND as f64
    }

    /// Everything from a little before this time.
    pub fn from<'a, R: Read + Seek>(&self, file: &'a mut R, time: u64) -> Result<Parts<&'a mut R>> {
        /// Close enough to read what is between.
        const CLOSE: u64 = 1 << 20;
        let (mut low, mut high) = (0, self.size);
        while time > 0 && high - low > CLOSE {
            let middle = low + (high - low) / 2;
            go(file, middle)?;
            let mut parts = Parts::new(file.by_ref().take(high - middle), self.program);
            let found = loop {
                match parts.next()? {
                    Some(part) if part.track == Track::Video => break self.time(part.decoded),
                    Some(_) => {}
                    None => break None,
                }
            };
            if found.is_some_and(|found| found <= time) {
                low = middle;
            } else {
                high = middle;
            }
        }
        go(file, low)?;
        Ok(Parts::new(file, self.program))
    }
}
