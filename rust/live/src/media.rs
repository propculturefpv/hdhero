//! What is inside the H.264 and H.265 streams, as far as viewers have to know.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    H265,
}

/// Cut a stream with start codes into its units.
pub fn units(stream: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = after_start_code(stream);
    std::iter::from_fn(move || {
        let unit = rest?;
        let end = unit.windows(3).position(|w| w == [0, 0, 1]);
        rest = end.map(|end| &unit[end + 3..]);
        let unit = &unit[..end.unwrap_or(unit.len())];
        // The next start code may have a zero more in front. A unit never ends in one.
        let length = unit.iter().rposition(|b| *b != 0).map_or(0, |last| last + 1);
        Some(&unit[..length])
    })
    .filter(|unit| unit.len() > 2)
}

fn after_start_code(stream: &[u8]) -> Option<&[u8]> {
    stream.windows(3).position(|w| w == [0, 0, 1]).map(|at| &stream[at + 3..])
}

/// The units a decoder needs before the first picture: VPS, SPS and PPS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Headers {
    vps: Vec<u8>,
    sps: Vec<u8>,
    pps: Vec<u8>,
}

impl Headers {
    pub fn learn(&mut self, codec: Codec, unit: &[u8]) {
        let place = match (codec, unit[0] & 31, unit[0] >> 1 & 63) {
            (Codec::H264, 7, _) | (Codec::H265, _, 33) => &mut self.sps,
            (Codec::H264, 8, _) | (Codec::H265, _, 34) => &mut self.pps,
            (Codec::H265, _, 32) => &mut self.vps,
            _ => return,
        };
        if place != unit {
            *place = unit.to_vec();
        }
    }

    pub fn complete(&self, codec: Codec) -> bool {
        !self.sps.is_empty() && !self.pps.is_empty() && (codec == Codec::H264 || !self.vps.is_empty())
    }

    /// The value of the SDP line `a=fmtp:96`. Without headers yet, viewers have
    /// to find them in the stream, where they come before every key frame.
    pub fn format(&self, codec: Codec) -> String {
        let raw = unescape(&self.sps);
        match codec {
            Codec::H264 if self.complete(codec) && raw.len() >= 4 => format!(
                "packetization-mode=1;profile-level-id={};sprop-parameter-sets={},{}",
                hex(&raw[1..4]),
                base64(&self.sps),
                base64(&self.pps)
            ),
            Codec::H264 => "packetization-mode=1".into(),
            // Two bytes of unit header and one of ids, then twelve about the profile.
            Codec::H265 if self.complete(codec) && raw.len() >= 15 => format!(
                "profile-space={};profile-id={};tier-flag={};level-id={};interop-constraints={};\
                 sprop-vps={};sprop-sps={};sprop-pps={}",
                raw[3] >> 6,
                raw[3] & 31,
                raw[3] >> 5 & 1,
                raw[14],
                hex(&raw[8..14]),
                base64(&self.vps),
                base64(&self.sps),
                base64(&self.pps)
            ),
            Codec::H265 => String::new(),
        }
    }
}

/// Take out the 3 that the encoder puts after two zeros.
fn unescape(unit: &[u8]) -> Vec<u8> {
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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let bits = three.iter().fold(0u32, |bits, b| bits << 8 | *b as u32) << (8 * (3 - three.len()));
        for i in 0..4 {
            out.push(if i <= three.len() { DIGITS[(bits >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Decodes text that comes in pieces, and that may be several texts in a row,
/// each with its own padding.
#[derive(Default)]
pub struct Unbase64 {
    bits: u32,
    count: u32,
    padding: u32,
}

impl Unbase64 {
    pub fn feed(&mut self, text: &[u8], out: &mut Vec<u8>) {
        for &c in text {
            let value = match DIGITS.iter().position(|d| *d == c) {
                Some(value) => value as u32,
                None if c == b'=' => {
                    self.padding += 1;
                    0
                }
                None => continue, // Line ends.
            };
            self.bits = self.bits << 6 | value;
            self.count += 1;
            if self.count == 4 {
                let keep = 3 - self.padding.min(2) as usize;
                out.extend_from_slice(&self.bits.to_be_bytes()[1..][..keep]);
                *self = Self::default();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_is_cut_at_start_codes() {
        let stream = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 4, 0, 0, 0, 1, 0x65, 0, 0, 3, 1];
        let found: Vec<_> = units(&stream).collect();
        assert_eq!(found, [&[0x67, 1, 2][..], &[0x68, 3, 4], &[0x65, 0, 0, 3, 1]]);
        assert_eq!(units(&[]).count() + units(&[1, 2, 3]).count() + units(&[0, 0, 1]).count(), 0);
    }

    /// Text and headers as LIVE555 gave them for the clips in `test/live`.
    #[test]
    fn headers_are_described_as_before() {
        let decode = |text: &str| {
            let mut out = Vec::new();
            Unbase64::default().feed(text.as_bytes(), &mut out);
            out
        };
        for (codec, text) in [
            (
                Codec::H264,
                "packetization-mode=1;profile-level-id=64001F;\
                 sprop-parameter-sets=Z2QAH6yyAKALdgIgAAADACAAAAeB4wZJ,aOvMsiw=",
            ),
            (
                Codec::H265,
                "profile-space=0;profile-id=1;tier-flag=0;level-id=93;interop-constraints=900000000000;\
                 sprop-vps=QAEMAf//AWAAAAMAkAAAAwAAAwBdkoCQ;\
                 sprop-sps=QgEBAWAAAAMAkAAAAwAAAwBdoAKAgC0WWSpJMrwFoCAAAAMAIAAAAwPB;sprop-pps=RAHBcrRiQA==",
            ),
        ] {
            let mut headers = Headers::default();
            assert!(!headers.format(codec).contains("sprop"));
            for set in text.split([';', ',']).filter_map(|part| match part.split_once('=') {
                Some((name, value)) if !value.is_empty() => name.starts_with("sprop").then_some(value),
                _ => Some(part), // The second of a pair. It may end in padding.
            }) {
                headers.learn(codec, &decode(set));
            }
            assert!(headers.complete(codec));
            assert_eq!(headers.format(codec), text);
        }
    }

    #[test]
    fn base64_in_pieces() {
        let (mut decoder, mut out) = (Unbase64::default(), Vec::new());
        for piece in ["YW", "J\r\njZA=", "=ZWY", "=Z2hp"] {
            decoder.feed(piece.as_bytes(), &mut out);
        }
        assert_eq!(out, b"abcdefghi");
        assert_eq!(base64(b"abcd") + &base64(b"ef") + &base64(b"ghi"), "YWJjZA==ZWY=Z2hp");
    }
}
