//! What a browser has to know about the video before it can show any of it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    H265,
}

/// What a unit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Vps,
    Sps,
    Pps,
    /// The pictures after it can be shown without those before it.
    Key,
    /// Says only that a picture begins.
    Delimiter,
    Other,
}
use Kind::*;

fn kind(codec: Codec, unit: &[u8]) -> Kind {
    let first = unit.first().copied().unwrap_or_default();
    match codec {
        Codec::H264 => match first & 0x1f {
            5 => Key,
            7 => Sps,
            8 => Pps,
            9 => Delimiter,
            _ => Other,
        },
        Codec::H265 => match first >> 1 & 0x3f {
            16..=21 => Key,
            32 => Vps,
            33 => Sps,
            34 => Pps,
            35 => Delimiter,
            _ => Other,
        },
    }
}

/// The units between start codes: 00 00 01, or with more zeros.
pub fn units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    /// Behind the next start code, and where that begins.
    fn next(data: &[u8], mut at: usize) -> Option<(usize, usize)> {
        // Most bytes are larger than 1, so this looks at every third one.
        while at + 2 < data.len() {
            match data[at + 2] {
                1 if data[at] == 0 && data[at + 1] == 0 => return Some((at, at + 3)),
                0 => at += 1,
                _ => at += 3,
            }
        }
        None
    }
    let mut from = next(data, 0).map(|(_, behind)| behind);
    std::iter::from_fn(move || {
        let start = from?;
        let end = match next(data, start) {
            Some((end, behind)) => {
                from = Some(behind);
                end
            }
            None => {
                from = None;
                data.len()
            }
        };
        let unit = &data[start..end];
        let length = unit.iter().rposition(|&byte| byte != 0).map_or(0, |last| last + 1);
        Some(&unit[..length])
    })
    .filter(|unit| !unit.is_empty())
}

pub fn is_key(codec: Codec, picture: &[u8]) -> bool {
    units(picture).any(|unit| kind(codec, unit) == Key)
}

/// A picture as an MP4 file has it: each unit with its length in front, and without
/// those that the file has at its start.
pub fn pack(codec: Codec, picture: &[u8], out: &mut Vec<u8>) {
    for unit in units(picture).filter(|unit| matches!(kind(codec, unit), Key | Other)) {
        out.extend((unit.len() as u32).to_be_bytes());
        out.extend(unit);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Headers {
    pub codec: Codec,
    vps: Vec<u8>,
    sps: Vec<u8>,
    pps: Vec<u8>,
    pub width: u16,
    pub height: u16,
}

impl Headers {
    /// From a picture that has them all, as each key picture in a clip does.
    pub fn find(codec: Codec, picture: &[u8]) -> Option<Self> {
        let get = |wanted| units(picture).find(|unit| kind(codec, unit) == wanted).map(<[u8]>::to_vec);
        let (sps, pps) = (get(Sps)?, get(Pps)?);
        let vps = if codec == Codec::H265 { get(Vps)? } else { Vec::new() };
        if sps.len() < if codec == Codec::H265 { 16 } else { 4 } {
            return None;
        }
        let (width, height) = match codec {
            Codec::H264 => size_h264(&sps),
            Codec::H265 => size_h265(&sps),
        };
        let size = |size: u32| u16::try_from(size).ok().filter(|size| *size > 0);
        Some(Self { codec, vps, sps, pps, width: size(width)?, height: size(height)? })
    }

    /// As in `video/mp4; codecs="..."`.
    pub fn name(&self) -> String {
        match self.codec {
            Codec::H264 => format!("avc1.{:02x}{:02x}{:02x}", self.sps[1], self.sps[2], self.sps[3]),
            Codec::H265 => {
                let level = self.level_h265();
                let space = ["", "A", "B", "C"][usize::from(level[0] >> 6)];
                let tier = if level[0] & 0x20 == 0 { 'L' } else { 'H' };
                let fits = u32::from_be_bytes([level[1], level[2], level[3], level[4]]).reverse_bits();
                let mut name = format!("hvc1.{space}{}.{fits:X}.{tier}{}", level[0] & 0x1f, level[11]);
                let limits = &level[5..11];
                let used = limits.iter().rposition(|&byte| byte != 0).map_or(0, |last| last + 1);
                for limit in &limits[..used] {
                    name += &format!(".{limit:X}");
                }
                name
            }
        }
    }

    /// Profile (1 byte), what it is compatible with (4), limits (6), and level (1).
    fn level_h265(&self) -> [u8; 12] {
        *plain(&self.sps).get(3..).and_then(|sps| sps.first_chunk()).unwrap_or(&[0; 12])
    }

    /// The name and the contents of the box with the headers.
    pub fn configuration(&self) -> (&'static [u8; 4], Vec<u8>) {
        let with_length = |out: &mut Vec<u8>, unit: &[u8]| {
            out.extend((unit.len() as u16).to_be_bytes());
            out.extend(unit);
        };
        match self.codec {
            Codec::H264 => {
                // Lengths of 4 bytes, and one SPS.
                let mut out = vec![1, self.sps[1], self.sps[2], self.sps[3], 0xff, 0xe1];
                with_length(&mut out, &self.sps);
                out.push(1);
                with_length(&mut out, &self.pps);
                if matches!(self.sps[1], 100 | 110 | 122 | 144) {
                    out.extend([0xfd, 0xf8, 0xf8, 0]); // 4:2:0, 8 bits, nothing more
                }
                (b"avcC", out)
            }
            Codec::H265 => {
                let mut out = vec![1];
                out.extend(self.level_h265());
                // 4:2:0, 8 bits, no frame rate, and lengths of 4 bytes.
                out.extend([0xf0, 0, 0xfc, 0xfd, 0xf8, 0xf8, 0, 0, 0x0f, 3]);
                for (kind, unit) in [(32, &self.vps), (33, &self.sps), (34, &self.pps)] {
                    out.extend([0x80 | kind, 0, 1]);
                    with_length(&mut out, unit);
                }
                (b"hvcC", out)
            }
        }
    }
}

/// 00 00 03 stands for 00 00 in a unit.
fn plain(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(unit.len());
    let mut zeros = 0;
    for &byte in unit {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

/// Past the end everything is 1, so that a number ends at once.
struct Bits {
    data: Vec<u8>,
    at: usize,
}

impl Bits {
    fn bit(&mut self) -> u32 {
        let bit = self.data.get(self.at / 8).map_or(1, |byte| byte >> (7 - self.at % 8) & 1);
        self.at += 1;
        bit.into()
    }

    fn flag(&mut self) -> bool {
        self.bit() == 1
    }

    fn number(&mut self) -> u32 {
        let mut zeros = 0;
        while zeros < 31 && !self.flag() {
            zeros += 1;
        }
        (0..zeros).fold(1, |number, _| number << 1 | self.bit()) - 1
    }

    fn numbers(&mut self, count: u32) {
        for _ in 0..count {
            self.number();
        }
    }

    /// What is cut off on both sides together, in units of two pixels.
    fn window(&mut self) -> (u32, u32) {
        if !self.flag() {
            return (0, 0);
        }
        let [left, right, top, bottom] = [(); 4].map(|()| self.number());
        (left.saturating_add(right), top.saturating_add(bottom))
    }
}

fn size_h265(sps: &[u8]) -> (u32, u32) {
    let mut bits = Bits { data: plain(sps), at: 16 + 4 };
    let layers = (0..3).fold(0, |number, _| number << 1 | bits.bit());
    bits.at += 1 + 96;
    if layers > 0 {
        let has: Vec<_> = (0..layers).map(|_| (bits.flag(), bits.flag())).collect();
        bits.at += 2 * (8 - layers as usize);
        for (profile, level) in has {
            bits.at += if profile { 88 } else { 0 } + if level { 8 } else { 0 };
        }
    }
    bits.number();
    if bits.number() == 3 {
        bits.at += 1;
    }
    let (width, height) = (bits.number(), bits.number());
    let (x, y) = bits.window();
    (width.saturating_sub(x.saturating_mul(2)), height.saturating_sub(y.saturating_mul(2)))
}

fn size_h264(sps: &[u8]) -> (u32, u32) {
    let mut bits = Bits { data: plain(sps), at: 32 };
    bits.number();
    if matches!(sps[1], 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128) {
        if bits.number() == 3 {
            bits.at += 1;
        }
        bits.numbers(2);
        bits.at += 1;
        if bits.flag() {
            return (0, 0); // Scaling lists. The recorder's encoder makes none.
        }
    }
    bits.number();
    match bits.number() {
        0 => bits.numbers(1),
        1 => {
            bits.at += 1;
            bits.numbers(2);
            let count = bits.number().min(255);
            bits.numbers(count);
        }
        _ => {}
    }
    bits.number();
    bits.at += 1;
    let width = bits.number().saturating_add(1).saturating_mul(16);
    let height = bits.number().saturating_add(1);
    let fields = if bits.flag() { 1 } else { 2 };
    if fields == 2 {
        bits.at += 1;
    }
    bits.at += 1;
    let (x, y) = bits.window();
    (
        width.saturating_sub(x.saturating_mul(2)),
        height.saturating_mul(16 * fields).saturating_sub(y.saturating_mul(2 * fields)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_taken_apart() {
        let data = [9, 0, 0, 0, 1, 0x67, 5, 0, 0, 0, 1, 0x65, 0, 2, 0, 0, 1, 0x41];
        let found: Vec<_> = units(&data).collect();
        assert_eq!(found, [&[0x67, 5][..], &[0x65, 0, 2], &[0x41]]);
        assert!(is_key(Codec::H264, &data) && !is_key(Codec::H265, &data));
        let mut out = Vec::new();
        pack(Codec::H264, &data, &mut out);
        assert_eq!(out, [0, 0, 0, 3, 0x65, 0, 2, 0, 0, 0, 1, 0x41]);
        for data in [&[][..], &[0, 0], &[0, 0, 1], &[1, 2, 3, 4]] {
            assert_eq!(units(data).count(), 0);
        }
    }

    #[test]
    fn damaged_headers_end() {
        // Anything may be on a card. It must neither hang nor crash.
        for seed in 0..2000u32 {
            let mut state = seed.wrapping_mul(2_654_435_761) | 1;
            let sps: Vec<u8> = (0..24)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    state as u8 & if seed % 2 == 0 { 0xff } else { 0x11 }
                })
                .collect();
            size_h264(&sps);
            size_h265(&sps);
            for codec in [Codec::H264, Codec::H265] {
                let picture = [&[0, 0, 1, 0x40, 1, 0, 0, 1, 0x42, 1][..], &sps, &[0, 0, 1, 0x44, 1]].concat();
                if let Some(headers) = Headers::find(codec, &picture) {
                    headers.name();
                    headers.configuration();
                }
            }
        }
    }
}
