//! The frame rate of a `.ts` clip. The library knows it for `.mp4` only, and the
//! panel should run at the same rate.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};

const PACKET: usize = 188;
/// About 4 MB.
const MOST_PACKETS: usize = 44 * 512;
const MOST_FRAMES: usize = 40;

/// The time between two frames that is the most common, from when they are to be
/// shown. In whole frames per second.
pub fn find(file: &File) -> Option<u16> {
    let mut times = frame_times(file)?;
    if times.len() < 8 {
        return None;
    }
    // They are in the order of the decoder, not of the screen.
    times.sort_unstable();
    let mut steps: Vec<u64> = times.windows(2).map(|pair| pair[1] - pair[0]).filter(|&step| step > 0).collect();
    if steps.len() < 4 {
        return None;
    }
    steps.sort_unstable();
    let step = steps[steps.len() / 2];
    let rate = (90_000 + step / 2) / step;
    (20..=130).contains(&rate).then_some(rate as u16)
}

/// `None` if the file is not a transport stream.
fn frame_times(mut file: &File) -> Option<Vec<u64>> {
    let mut head = Vec::new();
    file.seek(SeekFrom::Start(0)).ok()?;
    file.take(3 * PACKET as u64).read_to_end(&mut head).ok()?;
    // It may not begin with a whole packet.
    let is_start = |&i: &usize| [0, 1, 2].iter().all(|n| head[i + n * PACKET] == 0x47);
    let start = (0..head.len().saturating_sub(2 * PACKET)).find(is_start)?;
    file.seek(SeekFrom::Start(start as u64)).ok()?;

    let mut file = BufReader::with_capacity(512 * PACKET, file);
    let mut packet = [0; PACKET];
    let mut times = Vec::new();
    for _ in 0..MOST_PACKETS {
        if times.len() == MOST_FRAMES || file.read_exact(&mut packet).is_err() || packet[0] != 0x47 {
            break;
        }
        times.extend(frame_time(&packet));
    }
    Some(times)
}

/// When to show the frame that starts in this packet, in 1/90000 s.
fn frame_time(packet: &[u8; PACKET]) -> Option<u64> {
    let starts = packet[1] & 0x40 != 0;
    let skip = if packet[3] & 0x20 != 0 { 1 + usize::from(packet[4]) } else { 0 };
    let header = packet.get(4 + skip..)?.first_chunk::<14>()?;
    let is_video = header[..3] == [0, 0, 1] && header[3] & 0xf0 == 0xe0;
    if !starts || !is_video || header[7] & 0x80 == 0 {
        return None;
    }
    let bits = |i: usize, shift: u32, mask: u8, left: u32| u64::from(header[i] >> shift & mask) << left;
    Some(
        bits(9, 1, 7, 30) | bits(10, 0, 0xff, 22) | bits(11, 1, 0x7f, 15) | bits(12, 0, 0xff, 7) | bits(13, 1, 0x7f, 0),
    )
}
