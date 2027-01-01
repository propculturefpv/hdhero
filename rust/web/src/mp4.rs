//! Writes MP4 in pieces, the form in which a browser takes video from a script.

use crate::codec::Headers;
use crate::ts::SECOND;

const VIDEO: u32 = 1;
const SOUND: u32 = 2;
/// Of the sound in one AAC frame.
pub const FRAME: u32 = 1024;

fn put(out: &mut Vec<u8>, name: &[u8; 4], write: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend([0; 4]);
    out.extend(name);
    write(out);
    let size = (out.len() - start) as u32;
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
}

fn numbers(out: &mut Vec<u8>, numbers: &[u32]) {
    numbers.iter().for_each(|number| out.extend(number.to_be_bytes()));
}

/// What the header of an AAC frame says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    kind: u8,
    rate: u8,
    channels: u8,
}

const RATES: [u32; 13] =
    [96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000, 7_350];

impl Sound {
    pub fn new(head: [u8; 7]) -> Option<Self> {
        let (kind, rate) = ((head[2] >> 6) + 1, head[2] >> 2 & 15);
        let channels = (head[2] & 1) << 2 | head[3] >> 6;
        (usize::from(rate) < RATES.len() && channels > 0).then_some(Self { kind, rate, channels })
    }

    pub fn rate(self) -> u32 {
        RATES[usize::from(self.rate)]
    }

    pub fn name(self) -> String {
        format!("mp4a.40.{}", self.kind)
    }
}

/// The frames in a piece of sound, without their headers.
pub fn frames(mut data: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        let head: &[u8; 7] = data.first_chunk().filter(|head| head[0] == 0xff && head[1] & 0xf6 == 0xf0)?;
        let size = usize::from(head[3] & 3) << 11 | usize::from(head[4]) << 3 | usize::from(head[5] >> 5);
        let skip = if head[1] & 1 == 0 { 9 } else { 7 };
        let frame = data.get(skip..size)?;
        data = &data[size..];
        Some(frame)
    })
}

/// What comes before the first piece.
pub fn start(headers: &Headers, sound: Option<Sound>) -> Vec<u8> {
    let mut out = Vec::new();
    put(&mut out, b"ftyp", |out| out.extend(b"iso5\0\0\x02\0iso5iso6mp41"));
    put(&mut out, b"moov", |out| {
        put(out, b"mvhd", |out| {
            numbers(out, &[0, 0, 0, 1000, 0, 0x1_0000, 0x0100_0000, 0, 0]);
            matrix(out);
            numbers(out, &[0, 0, 0, 0, 0, 0, SOUND + 1]);
        });
        let size = (headers.width, headers.height);
        track(out, VIDEO, SECOND as u32, size, |out| {
            let (name, entry) = match headers.configuration() {
                (b"avcC", data) => (b"avc1", (b"avcC", data)),
                (name, data) => (b"hvc1", (name, data)),
            };
            put(out, name, |out| {
                numbers(out, &[0, 1, 0, 0, 0, 0]);
                out.extend(size.0.to_be_bytes());
                out.extend(size.1.to_be_bytes());
                numbers(out, &[0x48_0000, 0x48_0000, 0]);
                out.extend([0, 1]);
                out.extend([0; 32]);
                out.extend([0, 24, 0xff, 0xff]);
                put(out, entry.0, |out| out.extend(&entry.1));
            });
        });
        if let Some(sound) = sound {
            track(out, SOUND, sound.rate(), (0, 0), |out| {
                put(out, b"mp4a", |out| {
                    numbers(out, &[0, 1, 0, 0, u32::from(sound.channels) << 16 | 16, 0, sound.rate() << 16]);
                    put(out, b"esds", |out| {
                        let about = [sound.kind << 3 | sound.rate >> 1, sound.rate << 7 | sound.channels << 3];
                        numbers(out, &[0]);
                        out.extend([3, 25, 0, 0, 0]);
                        out.extend([4, 17, 0x40, 0x15, 0, 0, 0]);
                        numbers(out, &[0, 0]);
                        out.extend([5, 2]);
                        out.extend(about);
                        out.extend([6, 1, 2]);
                    });
                });
            });
        }
        put(out, b"mvex", |out| {
            for id in [Some(VIDEO), sound.map(|_| SOUND)].into_iter().flatten() {
                put(out, b"trex", |out| numbers(out, &[0, id, 1, 0, 0, 0]));
            }
        });
    });
    out
}

fn matrix(out: &mut Vec<u8>) {
    numbers(out, &[0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000]);
}

fn track(out: &mut Vec<u8>, id: u32, scale: u32, (width, height): (u16, u16), entry: impl FnOnce(&mut Vec<u8>)) {
    let is_video = id == VIDEO;
    put(out, b"trak", |out| {
        put(out, b"tkhd", |out| {
            numbers(out, &[3, 0, 0, id, 0, 0, 0, 0, 0, if is_video { 0 } else { 0x0100_0000 }]);
            matrix(out);
            numbers(out, &[u32::from(width) << 16, u32::from(height) << 16]);
        });
        put(out, b"mdia", |out| {
            put(out, b"mdhd", |out| numbers(out, &[0, 0, 0, scale, 0, 0x55c4_0000]));
            put(out, b"hdlr", |out| {
                numbers(out, &[0, 0]);
                out.extend(if is_video { b"vide" } else { b"soun" });
                numbers(out, &[0, 0, 0]);
                out.push(0);
            });
            put(out, b"minf", |out| {
                if is_video {
                    put(out, b"vmhd", |out| numbers(out, &[1, 0, 0]));
                } else {
                    put(out, b"smhd", |out| numbers(out, &[0, 0]));
                }
                put(out, b"dinf", |out| {
                    put(out, b"dref", |out| {
                        numbers(out, &[0, 1]);
                        put(out, b"url ", |out| numbers(out, &[1]));
                    });
                });
                put(out, b"stbl", |out| {
                    put(out, b"stsd", |out| {
                        numbers(out, &[0, 1]);
                        entry(out);
                    });
                    put(out, b"stts", |out| numbers(out, &[0, 0]));
                    put(out, b"stsc", |out| numbers(out, &[0, 0]));
                    put(out, b"stsz", |out| numbers(out, &[0, 0, 0]));
                    put(out, b"stco", |out| numbers(out, &[0, 0]));
                });
            });
        });
    });
}

struct Sample {
    size: u32,
    length: u32,
    is_key: bool,
    /// From decoding it until it is shown.
    wait: u32,
}

/// Some pictures and the sound that came with them.
#[derive(Default)]
pub struct Piece {
    video: Vec<Sample>,
    sound: Vec<Sample>,
    /// When each begins, in units of its track.
    video_start: u64,
    sound_start: u64,
    pub video_data: Vec<u8>,
    sound_data: Vec<u8>,
}

impl Piece {
    pub fn is_empty(&self) -> bool {
        self.video.is_empty() && self.sound.is_empty()
    }

    /// For the `size` bytes that were just added to `video_data`.
    pub fn add_picture(&mut self, size: usize, start: u64, length: u64, is_key: bool, wait: u64) {
        if self.video.is_empty() {
            self.video_start = start;
        }
        self.video.push(Sample { size: size as u32, length: length as u32, is_key, wait: wait as u32 });
    }

    pub fn add_sound(&mut self, frame: &[u8], start: u64) {
        if self.sound.is_empty() {
            self.sound_start = start;
        }
        self.sound.push(Sample { size: frame.len() as u32, length: FRAME, is_key: true, wait: 0 });
        self.sound_data.extend(frame);
    }

    pub fn finish(self, number: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.video_data.len() + self.sound_data.len() + 4096);
        let mut places = Vec::new();
        put(&mut out, b"moof", |out| {
            put(out, b"mfhd", |out| numbers(out, &[0, number]));
            let tracks = [(VIDEO, &self.video, self.video_start), (SOUND, &self.sound, self.sound_start)];
            for (id, samples, start) in tracks.into_iter().filter(|(_, samples, _)| !samples.is_empty()) {
                put(out, b"traf", |out| {
                    put(out, b"tfhd", |out| numbers(out, &[0x02_0000, id]));
                    put(out, b"tfdt", |out| numbers(out, &[0x0100_0000, (start >> 32) as u32, start as u32]));
                    put(out, b"trun", |out| {
                        numbers(out, &[0xf01, samples.len() as u32]);
                        places.push((out.len(), id));
                        numbers(out, &[0]);
                        for sample in samples {
                            let flags = if sample.is_key { 0x0200_0000 } else { 0x0101_0000 };
                            numbers(out, &[sample.length, sample.size, flags, sample.wait]);
                        }
                    });
                });
            }
        });
        let data = out.len() + 8;
        for (at, id) in places {
            let offset = data + if id == SOUND { self.video_data.len() } else { 0 };
            out[at..at + 4].copy_from_slice(&(offset as u32).to_be_bytes());
        }
        put(&mut out, b"mdat", |out| {
            out.extend(&self.video_data);
            out.extend(&self.sound_data);
        });
        out
    }
}
