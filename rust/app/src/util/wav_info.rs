use std::ffi::c_char;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::c;

fn read<const N: usize>(file: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Playing time of a PCM WAV file, from its header. The length is capped at what
/// the file really holds. `None` if it is no such file.
fn duration_ms(path: &Path) -> io::Result<Option<u32>> {
    let mut file = BufReader::new(File::open(path)?);
    let head: [u8; 12] = read(&mut file)?;
    if !head.starts_with(b"RIFF") || !head.ends_with(b"WAVE") {
        return Ok(None);
    }
    let mut bytes_per_second = 0;
    loop {
        let [a, b, c, d, size @ ..]: [u8; 8] = read(&mut file)?;
        let size = u32::from_le_bytes(size);
        let mut skip = i64::from(size) + i64::from(size & 1); // Chunks have an even size.
        match &[a, b, c, d] {
            b"data" if bytes_per_second == 0 => return Ok(None),
            b"data" => {
                let start = file.stream_position()?;
                let held = file.seek(SeekFrom::End(0))?.saturating_sub(start);
                return Ok(Some((held.min(size.into()) * 1000 / bytes_per_second) as u32));
            }
            b"fmt " if size >= 16 => {
                let format: [u8; 16] = read(&mut file)?;
                let word = |at: usize| u64::from(u16::from_le_bytes([format[at], format[at + 1]]));
                if word(0) != 1 {
                    return Ok(None); // Not plain samples.
                }
                let rate = word(4) | word(6) << 16;
                bytes_per_second = rate * word(2) * (word(14) / 8);
                skip -= 16;
            }
            _ => {}
        }
        file.seek_relative(skip)?;
    }
}

/// 0 if the file is missing or is no PCM WAV.
pub fn wav_duration_ms(path: &Path) -> u32 {
    duration_ms(path).ok().flatten().unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn wav_info_duration_ms(path: *const c_char) -> u32 {
    // SAFETY: the caller passes a C string.
    wav_duration_ms(&unsafe { c::path(path) })
}
