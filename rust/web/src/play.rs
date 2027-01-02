//! Turns a `.ts` clip into something that a browser can play, while it plays. The
//! pictures and the sound stay as they are; only what is around them changes.

use std::io::{Read, Result, Seek};

use crate::codec::{is_key, pack};
use crate::mp4::{self, Piece, Sound, FRAME};
use crate::ts::{Index, Part, Track, SECOND};

/// How much is sent at once. Small, as the goggles have little memory.
const PIECE: u64 = SECOND / 2;
const PIECE_SIZE: usize = 2 << 20;
/// The recorder makes a key picture each second. Start at one before the wanted time.
const BEFORE: u64 = SECOND * 3 / 2;

/// As in `video/mp4; codecs="..."`.
pub fn codecs(index: &Index) -> String {
    let sound = index.sound.and_then(Sound::new).map(|sound| format!(",{}", sound.name()));
    index.headers.name() + &sound.unwrap_or_default()
}

/// Everything from about this time on, in pieces.
pub fn play(
    file: &mut (impl Read + Seek),
    index: &Index,
    seconds: f64,
    mut send: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let sound = index.sound.and_then(Sound::new);
    let codec = index.headers.codec;
    send(&mp4::start(&index.headers, sound))?;

    let wanted = ((seconds.max(0.0) * SECOND as f64) as u64).saturating_sub(BEFORE);
    let mut parts = index.from(file, wanted)?;
    let mut number = 0;
    let mut piece = Piece::default();
    let mut piece_start = 0;
    let mut start = None;
    // How long a picture is shown is known once the next one is there.
    let mut held: Option<(Part, u64)> = None;
    let mut length = SECOND / 60;
    loop {
        let part = parts.next()?;
        let time = part.as_ref().and_then(|part| index.time(part.decoded));
        match (&part, time) {
            (Some(part), _) if part.track == Track::Sound => {
                let (Some(sound), Some(start)) = (sound, start) else { continue };
                let to_sound = |time: i64| time * i64::from(sound.rate()) / SECOND as i64;
                let mut at = to_sound(index.since_start(part.decoded));
                for frame in mp4::frames(&part.data) {
                    if at >= to_sound(start as i64) {
                        piece.add_sound(frame, at as u64);
                    }
                    at += i64::from(FRAME);
                }
                continue;
            }
            (Some(part), Some(time)) if start.is_none() => {
                if time < wanted || !is_key(codec, &part.data) {
                    continue;
                }
                (start, piece_start) = (Some(time), time);
            }
            (Some(_), None) => continue, // Before the start of the clip.
            _ => {}
        }
        if let Some((picture, began)) = held.take() {
            if let Some(time) = time {
                // Times only go up. More than a second is a gap in the recording.
                length = time.saturating_sub(began).clamp(1, SECOND);
            }
            let had = piece.video_data.len();
            pack(codec, &picture.data, &mut piece.video_data);
            let wait = picture.shown.saturating_sub(picture.decoded).min(SECOND);
            let size = piece.video_data.len() - had;
            piece.add_picture(size, began, length, is_key(codec, &picture.data), wait);
        }
        let is_full = time.is_none_or(|time| time.saturating_sub(piece_start) >= PIECE);
        if (is_full || piece.video_data.len() >= PIECE_SIZE) && !piece.is_empty() {
            number += 1;
            send(&std::mem::take(&mut piece).finish(number))?;
            piece_start = time.unwrap_or_default();
        }
        match (part, time) {
            (Some(part), Some(time)) => held = Some((part, time)),
            _ => return Ok(()),
        }
    }
}
