//! Plays and records the sounds of the audio test. With the same libraries as
//! recordings: what the kernel offers is full of noise on the first goggles.

use std::ffi::{c_char, c_int, CStr, OsStr};
use std::io::Error;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};

use aw_sys::*;

use super::library::{first_free, System};
use super::output::{close_speaker, open_speaker, SPEAKER};
use crate::log::{debug, error};

/// What is recorded: 16 bit stereo.
const RATE: u32 = 48000;
const CHANNELS: u16 = 2;
/// The input. There is one.
const MICROPHONE: AUDIO_DEV = 0;
/// How many samples to give to the output at a time, about 21 ms.
const PIECE: usize = 1024;

struct Wav<'a> {
    channels: u16,
    rate: u32,
    samples: &'a [u8],
}

/// Only 16 bit PCM. Samples that are missing at the end are fine.
fn parse(file: &[u8]) -> Option<Wav<'_>> {
    let u16_at = |data: &[u8], i: usize| u16::from_le_bytes([data[i], data[i + 1]]);
    let u32_at = |data: &[u8], i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    if file.get(..4)? != b"RIFF" || file.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut rest = &file[12..];
    let mut format = None;
    loop {
        let (head, body) = rest.split_at_checked(8)?;
        let size = u32_at(head, 4) as usize;
        match &head[..4] {
            b"fmt " => {
                let data = body.get(..16).filter(|_| size >= 16)?;
                let (channels, rate) = (u16_at(data, 2), u32_at(data, 4));
                if u16_at(data, 0) != 1 || u16_at(data, 14) != 16 || !(1..=2).contains(&channels) || rate == 0 {
                    return None;
                }
                format = Some((channels, rate));
                rest = body.get(size..)?;
            }
            b"data" => {
                let (channels, rate) = format?;
                return Some(Wav { channels, rate, samples: &body[..size.min(body.len())] });
            }
            // Others have an even length.
            _ => rest = body.get(size.checked_next_multiple_of(2)?..)?,
        }
    }
}

fn header(size: u32) -> Vec<u8> {
    let frame = CHANNELS * 2;
    [
        &b"RIFF"[..],
        &(36 + size).to_le_bytes(),
        b"WAVEfmt ",
        &16u32.to_le_bytes(),
        &1u16.to_le_bytes(), // PCM
        &CHANNELS.to_le_bytes(),
        &RATE.to_le_bytes(),
        &(RATE * u32::from(frame)).to_le_bytes(),
        &frame.to_le_bytes(),
        &16u16.to_le_bytes(),
        b"data",
        &size.to_le_bytes(),
    ]
    .concat()
}

/// Returns when it has been heard. Whether there was anything to hear.
fn play(wav: &Wav) -> bool {
    let _system = System::new();
    let Ok(speaker) = open_speaker(wav.channels.into(), 16, wav.rate) else {
        close_speaker(None);
        return false;
    };
    // SAFETY: it is open.
    unsafe { AW_MPI_AO_StartChn(SPEAKER, speaker) };

    let frame = usize::from(wav.channels) * 2;
    let started = Instant::now();
    let mut length = 0; // In us.
    for (number, piece) in (0..).zip(wav.samples.chunks(PIECE * frame)) {
        let mut sound = AUDIO_FRAME_S {
            mSamplerate: wav.rate,
            mBitwidth: AUDIO_BIT_WIDTH_16,
            mSoundmode: if wav.channels == 2 { AUDIO_SOUND_MODE_STEREO } else { AUDIO_SOUND_MODE_MONO },
            mpAddr: piece.as_ptr().cast_mut().cast(),
            mLen: piece.len() as u32,
            mSeq: number,
            mTimeStamp: length,
            ..Default::default()
        };
        length += (piece.len() / frame) as u64 * 1_000_000 / u64::from(wav.rate);
        // SAFETY: it is open. The library reads the samples while they are played,
        // and `wav` is there until the channel is closed.
        unsafe { AW_MPI_AO_SendFrame(SPEAKER, speaker, &mut sound, -1) };
    }

    // Almost all of it is still waiting to be played. The library should say when
    // that is done, but better also wait for as long as it takes.
    // SAFETY: it is open.
    unsafe { AW_MPI_AO_SetStreamEof(SPEAKER, speaker, 1, 1) };
    let left = Duration::from_micros(length + 200_000).saturating_sub(started.elapsed());
    if !left.is_zero() {
        std::thread::sleep(left);
    }
    // SAFETY: it is open.
    unsafe { AW_MPI_AO_StopChn(SPEAKER, speaker) };
    close_speaker(Some(speaker));
    !wav.samples.is_empty()
}

/// All in memory: writing to the card can take so long that sound gets lost.
fn record(seconds: u32) -> Option<Vec<u8>> {
    let size = (RATE * seconds * u32::from(CHANNELS) * 2) as usize;
    let mut samples = Vec::new();
    samples.try_reserve_exact(size).inspect_err(|e| error!("no memory for the sound: {e}")).ok()?;
    let _system = System::new();
    let attributes = AIO_ATTR_S {
        u32ChnCnt: CHANNELS.into(),
        enBitwidth: AUDIO_BIT_WIDTH_16,
        enSamplerate: RATE,
        ..Default::default()
    };
    // SAFETY: the attributes are copied.
    unsafe {
        AW_MPI_AI_SetPubAttr(MICROPHONE, &attributes);
        AW_MPI_AI_Enable(MICROPHONE);
    }
    // SAFETY: plain numbers.
    let open = |channel| unsafe { AW_MPI_AI_CreateChn(MICROPHONE, channel) };
    let channel = first_free("sound input", K_AIO_MAX_CHN_NUM, |code| code == K_ERR_AI_EXIST, open);
    if let Ok(channel) = channel {
        // SAFETY: it is open.
        unsafe { AW_MPI_AI_EnableChn(MICROPHONE, channel) };
        while samples.len() < size {
            let mut sound = AUDIO_FRAME_S::default();
            // SAFETY: it is open, and the library fills in `sound`.
            let code = unsafe { AW_MPI_AI_GetFrame(MICROPHONE, channel, &mut sound, std::ptr::null_mut(), -1) };
            if code != 0 {
                error!("no sound: {code:x}");
                break;
            }
            if !sound.mpAddr.is_null() {
                let length = (sound.mLen as usize).min(size - samples.len());
                // SAFETY: as many bytes as the library says, until they are given back.
                samples.extend_from_slice(unsafe { std::slice::from_raw_parts(sound.mpAddr.cast(), length) });
            }
            // SAFETY: from `AW_MPI_AI_GetFrame`, once.
            unsafe { AW_MPI_AI_ReleaseFrame(MICROPHONE, channel, &mut sound, std::ptr::null_mut()) };
        }
        // SAFETY: it was opened by us.
        unsafe {
            AW_MPI_AI_DisableChn(MICROPHONE, channel);
            AW_MPI_AI_ResetChn(MICROPHONE, channel);
            AW_MPI_AI_DestroyChn(MICROPHONE, channel);
        }
    }
    // SAFETY: it was turned on above.
    unsafe { AW_MPI_AI_Disable(MICROPHONE) };
    channel.is_ok().then_some(samples)
}

/// # Safety
/// `path` must be a C string.
unsafe fn path<'a>(path: *const c_char) -> &'a Path {
    // SAFETY: promised by the caller.
    Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(path) }.to_bytes()))
}

/// # Safety
/// `file` must be a C string.
#[no_mangle]
unsafe extern "C" fn wav_test_play(file: *const c_char) -> c_int {
    // SAFETY: promised by the caller.
    let file = unsafe { path(file) };
    let data = match std::fs::read(file) {
        Ok(data) => data,
        Err(e) => {
            error!("cannot read {}: {e}", file.display());
            return -1;
        }
    };
    let Some(wav) = parse(&data) else {
        error!("{} is not a 16 bit PCM file", file.display());
        return -1;
    };
    if play(&wav) {
        0
    } else {
        -1
    }
}

/// # Safety
/// `file` must be a C string.
#[no_mangle]
unsafe extern "C" fn wav_test_record(file: *const c_char, seconds: c_int) -> c_int {
    // SAFETY: promised by the caller.
    let file = unsafe { path(file) };
    let Some(samples) = record(seconds.clamp(0, 60) as u32) else { return -1 };
    let write = || -> Result<(), Error> {
        let mut data = header(samples.len() as u32);
        data.extend_from_slice(&samples);
        std::fs::write(file, data)
    };
    if let Err(e) = write() {
        error!("cannot write {}: {e}", file.display());
        return -1;
    }
    debug!("recorded {} bytes to {}", samples.len(), file.display());
    if samples.is_empty() {
        -1
    } else {
        0
    }
}
