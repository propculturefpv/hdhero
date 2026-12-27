//! RTP packets (RFC 3550) with H.264 (RFC 6184) or H.265 (RFC 7798) in them.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::media::Codec;

/// Small enough for one Wi-Fi frame with all headers. The C++ server sent up to
/// 8 KiB, which the network cuts up, and then losing one part loses all.
const PAYLOAD: usize = 1400;
const PAYLOAD_TYPE: u8 = 96;
/// RTP counts video time at 90 kHz.
const PER_MS: u32 = 90;
const REPORT_EVERY: Duration = Duration::from_secs(5);

pub struct Packet {
    /// The last one of a picture.
    marker: bool,
    payload: Vec<u8>,
}

/// Cut the units of one picture into packets.
pub fn packets<'a>(codec: Codec, units: impl Iterator<Item = &'a [u8]>) -> Vec<Packet> {
    let mut out = Vec::new();
    for unit in units {
        if unit.len() <= PAYLOAD {
            out.push(Packet { marker: false, payload: unit.to_vec() });
            continue;
        }
        // Every part gets a header that says "part of a unit", and then the
        // unit's own type with a bit for the first and the last part.
        let (head, kind, body) = match codec {
            Codec::H264 => (vec![unit[0] & 0xE0 | 28], unit[0] & 31, &unit[1..]),
            Codec::H265 => (vec![unit[0] & 0x81 | 49 << 1, unit[1]], unit[0] >> 1 & 63, &unit[2..]),
        };
        let parts = body.chunks(PAYLOAD - head.len() - 1);
        let last = parts.len() - 1;
        for (i, part) in parts.enumerate() {
            let mut payload = head.clone();
            payload.push(kind | (i == 0) as u8 * 0x80 | (i == last) as u8 * 0x40);
            payload.extend_from_slice(part);
            out.push(Packet { marker: false, payload });
        }
    }
    if let Some(last) = out.last_mut() {
        last.marker = true;
    }
    out
}

/// Turns the recorder's milliseconds into a clock that never jumps. The
/// recorder starts again at zero when its encoder does.
pub struct Clock {
    last: Option<(u32, Instant)>,
    time: u32,
}

impl Clock {
    pub fn new() -> Self {
        Self { last: None, time: 0 }
    }

    /// Time of a picture, in RTP units.
    pub fn picture(&mut self, millis: u32, now: Instant) -> u32 {
        if let Some((last, at)) = self.last {
            let mut step = millis.wrapping_sub(last);
            if step > 1000 {
                step = (now - at).as_millis().max(1) as u32;
            }
            self.time = self.time.wrapping_add(step.wrapping_mul(PER_MS));
        }
        self.last = Some((millis, now));
        self.time
    }

    fn now(&self, now: Instant) -> u32 {
        let since = self.last.map_or(0, |(_, at)| (now - at).as_millis() as u32);
        self.time.wrapping_add(since.wrapping_mul(PER_MS))
    }
}

/// One RTP stream. Every viewer has one of its own, so that the numbers they
/// are promised at PLAY are those of the first packet they get.
pub struct Sender {
    source: u32,
    pub sequence: u16,
    /// What the first packet's time will be.
    pub first_time: u32,
    offset: Option<u32>,
    packets: u32,
    bytes: u32,
    next_report: Instant,
}

impl Sender {
    pub fn new(now: Instant) -> Self {
        let random = random();
        Self {
            source: random as u32,
            sequence: (random >> 32) as u16,
            first_time: (random >> 48) as u32 * 0xFFFF,
            offset: None,
            packets: 0,
            bytes: 0,
            next_report: now,
        }
    }

    pub fn started(&self) -> bool {
        self.offset.is_some()
    }

    /// Write one packet to `out`.
    pub fn packet(&mut self, packet: &Packet, time: u32, out: &mut Vec<u8>) {
        let offset = *self.offset.get_or_insert(self.first_time.wrapping_sub(time));
        out.extend_from_slice(&[0x80, PAYLOAD_TYPE | (packet.marker as u8) << 7]);
        out.extend_from_slice(&self.sequence.to_be_bytes());
        out.extend_from_slice(&time.wrapping_add(offset).to_be_bytes());
        out.extend_from_slice(&self.source.to_be_bytes());
        out.extend_from_slice(&packet.payload);
        self.sequence = self.sequence.wrapping_add(1);
        self.packets = self.packets.wrapping_add(1);
        self.bytes = self.bytes.wrapping_add(packet.payload.len() as u32);
    }

    /// Now and then a report that ties stream time to the time of day.
    pub fn report(&mut self, clock: &Clock, now: Instant, name: &str) -> Option<Vec<u8>> {
        let offset = self.offset?;
        if now < self.next_report {
            return None;
        }
        self.next_report = now + REPORT_EVERY;
        let day = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let mut out = vec![0x80, 200, 0, 6];
        for word in [
            self.source,
            (day.as_secs() as u32).wrapping_add(2_208_988_800), // From 1900.
            (((day.subsec_nanos() as u64) << 32) / 1_000_000_000) as u32,
            clock.now(now).wrapping_add(offset),
            self.packets,
            self.bytes,
        ] {
            out.extend_from_slice(&word.to_be_bytes());
        }
        // Who we are: item 1, the length and the name, then zeros up to a
        // multiple of four, at least one.
        let name = &name.as_bytes()[..name.len().min(200)];
        let words = 1 + (2 + name.len()) / 4 + 1;
        out.extend_from_slice(&[0x81, 202, 0, words as u8]);
        out.extend_from_slice(&self.source.to_be_bytes());
        out.extend_from_slice(&[1, name.len() as u8]);
        out.extend_from_slice(name);
        out.resize(28 + 4 + 4 * words, 0);
        Some(out)
    }
}

pub fn random() -> u64 {
    let mut bytes = [0; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes)).is_err() {
        return SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
    }
    u64::from_ne_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_units_are_cut() {
        let small = [0x67, 1, 2];
        let large: Vec<u8> = (0..3000).map(|i| if i == 0 { 0x65 } else { i as u8 }).collect();
        let out = packets(Codec::H264, [&small[..], &large].into_iter());
        assert_eq!(out.iter().map(|p| p.marker).collect::<Vec<_>>(), [false, false, false, true]);
        assert_eq!(out[0].payload, small);
        assert_eq!(out[1].payload[..3], [0x7C, 0x85, 1]);
        assert_eq!(out[2].payload[..2], [0x7C, 0x05]);
        assert_eq!(out[3].payload[..2], [0x7C, 0x45]);
        assert!(out.iter().all(|p| p.payload.len() <= PAYLOAD));
        let body: Vec<u8> = out[1..].iter().flat_map(|p| p.payload[2..].to_vec()).collect();
        assert_eq!(body, large[1..]);

        let mut large = large;
        large[..2].copy_from_slice(&[19 << 1, 1]);
        let out = packets(Codec::H265, std::iter::once(&large[..]));
        assert_eq!(out[0].payload[..3], [49 << 1, 1, 0x80 | 19]);
        assert_eq!(out[2].payload[..3], [49 << 1, 1, 0x40 | 19]);
        let body: Vec<u8> = out.iter().flat_map(|p| p.payload[3..].to_vec()).collect();
        assert_eq!(body, large[2..]);
    }

    #[test]
    fn the_clock_does_not_jump_when_the_encoder_starts_again() {
        let mut clock = Clock::new();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(clock.picture(5000, at(0)), 0);
        assert_eq!(clock.picture(5033, at(40)), 33 * 90);
        assert_eq!(clock.picture(0, at(540)), 533 * 90);
        assert_eq!(clock.picture(33, at(570)), 566 * 90);
        assert_eq!(clock.now(at(580)), 576 * 90);
        assert_eq!(clock.picture(u32::MAX, at(600)), 596 * 90);
        assert_eq!(clock.picture(9, at(610)), 606 * 90);
    }

    #[test]
    fn packets_and_reports_have_the_promised_numbers() {
        let now = Instant::now();
        let mut clock = Clock::new();
        let mut sender = Sender::new(now);
        assert!(sender.report(&clock, now, "x").is_none());
        let (sequence, first) = (sender.sequence, sender.first_time);
        clock.picture(77, now);
        let time = clock.picture(177, now);
        let mut out = Vec::new();
        sender.packet(&Packet { marker: true, payload: vec![9; 5] }, time, &mut out);
        assert_eq!(out[..4], [0x80, 0xE0, (sequence >> 8) as u8, sequence as u8]);
        assert_eq!(out[4..8], first.to_be_bytes());
        assert_eq!(out[12..], [9; 5]);
        for name in ["", "a", "ab", "abc", "abcd"] {
            sender.next_report = now;
            let report = sender.report(&clock, now, name).unwrap();
            assert_eq!(report.len() % 4, 0);
            assert_eq!(report[16..20], first.to_be_bytes());
            assert_eq!(report[20..28], [0, 0, 0, 1, 0, 0, 0, 5]);
            assert_eq!(report.len(), 28 + 4 + 4 * report[31] as usize);
            assert_eq!(report.last(), Some(&0));
        }
        assert!(sender.report(&clock, now, "x").is_none());
    }
}
