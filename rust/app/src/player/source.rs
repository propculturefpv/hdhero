//! Takes picture and sound out of a file, at the speed of a clock.

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;

use aw_sys::*;

use super::frame_rate;
use super::library::{check, first_free, Code, FAILURE};
use super::output::{bind, Shared};
use crate::log::{debug, error};

pub struct Picture {
    pub codec: PAYLOAD_TYPE_E,
    pub width: u16,
    pub height: u16,
    /// In whole frames per second. 0: not known.
    pub rate: u16,
}

pub struct Sound {
    pub codec: PAYLOAD_TYPE_E,
    pub channels: u16,
    pub bits: u16,
    pub rate: u16,
}

pub struct Source {
    pub demuxer: DEMUX_CHN,
    pub clock: CLOCK_CHN,
    pub picture: Picture,
    pub sound: Option<Sound>,
    /// In ms.
    pub duration: u32,
    _file: File,
}

/// Closes the channel unless it becomes part of a source.
struct Demuxer(DEMUX_CHN);

impl Drop for Demuxer {
    fn drop(&mut self) {
        // SAFETY: it was opened by us.
        unsafe { AW_MPI_DEMUX_DestroyChn(self.0) };
    }
}

impl Source {
    /// `shared` must outlive it: the library reports the end of the file there.
    pub fn open(path: &Path, shared: &Shared) -> Option<Self> {
        let file = File::open(path).inspect_err(|e| error!("cannot open {}: {e}", path.display())).ok()?;
        let attributes = DEMUX_CHN_ATTR_S {
            mStreamType: STREAMTYPE_LOCALFILE,
            mSourceType: SOURCETYPE_FD,
            mFd: file.as_raw_fd(),
            mDemuxDisableTrack: K_DEMUX_DISABLE_SUBTITLE_TRACK as i32,
            ..Default::default()
        };
        // SAFETY: the attributes are copied.
        let open = |channel| unsafe { AW_MPI_DEMUX_CreateChn(channel, &attributes) };
        let demuxer = first_free("demuxer", K_DEMUX_MAX_CHN_NUM, |code| code == K_ERR_DEMUX_EXIST, open).ok()?;
        let demuxer = Demuxer(demuxer);
        // SAFETY: zeros are fine for plain numbers, and the library fills it in.
        let info = unsafe {
            AW_MPI_DEMUX_RegisterCallback(demuxer.0, &mut shared.callback());
            let mut info: Box<DEMUX_MEDIA_INFO_S> = Box::new(std::mem::zeroed());
            check(AW_MPI_DEMUX_GetMediaInfo(demuxer.0, &mut *info))
                .inspect_err(|code| error!("cannot read what is in the clip: {code:x}"))
                .ok()?;
            info
        };
        let is_wrong = |count: i32, index: i32| count > 0 && index >= count;
        if is_wrong(info.mVideoNum, info.mVideoIndex)
            || is_wrong(info.mAudioNum, info.mAudioIndex)
            || is_wrong(info.mSubtitleNum, info.mSubtitleIndex)
        {
            error!("the clip has a track that is not there");
            return None;
        }

        let video = info.mVideoStreamInfo.get(info.mVideoIndex as usize)?;
        let mut picture = Picture {
            codec: video.mCodecType,
            width: video.mWidth as u16,
            height: video.mHeight as u16,
            rate: (video.mFrameRate.saturating_add(500) / 1000) as u16,
        };
        if picture.rate == 0 {
            // Not with `file`: the library reads from that one.
            picture.rate = File::open(path).ok().and_then(|file| frame_rate::find(&file)).unwrap_or(0);
        }
        let sound = if info.mAudioNum > 0 {
            let audio = info.mAudioStreamInfo.get(info.mAudioIndex as usize)?;
            let codec = audio.mCodecType;
            Some(if audio.mSampleRate as u16 == 0 {
                Sound { codec, channels: 2, bits: 16, rate: 48000 }
            } else {
                Sound {
                    codec,
                    channels: audio.mChannelNum as u16,
                    bits: audio.mBitsPerSample as u16,
                    rate: audio.mSampleRate as u16,
                }
            })
        } else {
            None
        };
        debug!("clip with {}x{} at {}, sound: {}", picture.width, picture.height, picture.rate, sound.is_some());

        // The clock starts when all of these are ready.
        let mut waits_for = 0;
        if info.mVideoNum > 0 {
            waits_for |= 1 << K_CLOCK_PORT_INDEX_VIDEO;
        }
        if sound.is_some() {
            waits_for |= 1 << K_CLOCK_PORT_INDEX_AUDIO;
        }
        let open = |channel| {
            let mut attributes = CLOCK_CHN_ATTR_S { nWaitMask: waits_for };
            // SAFETY: the attributes are copied.
            unsafe { AW_MPI_CLOCK_CreateChn(channel, &mut attributes) }
        };
        let clock = first_free("clock", K_CLOCK_MAX_CHN_NUM, |code| code == K_ERR_CLOCK_EXIST, open).ok()?;
        bind((MOD_ID_CLOCK, 0, clock), (MOD_ID_DEMUX, 0, demuxer.0));
        let source = Self { demuxer: demuxer.0, clock, picture, sound, duration: info.mDuration, _file: file };
        std::mem::forget(demuxer); // `source` closes it.
        Some(source)
    }

    pub fn start(&self, shared: &Shared) {
        // SAFETY: both are open.
        unsafe {
            AW_MPI_DEMUX_Start(self.demuxer);
            AW_MPI_CLOCK_Start(self.clock);
        }
        shared.source_ended.store(false, Relaxed);
    }

    /// Only what the clock says counts.
    pub fn pause(&self, shared: &Shared) -> Result<(), Code> {
        // SAFETY: both are open.
        let code = unsafe {
            AW_MPI_DEMUX_Pause(self.demuxer);
            AW_MPI_CLOCK_Pause(self.clock)
        };
        // At the end it stands still already.
        if code == K_ERR_CLOCK_INCORRECT_STATE_TRANSITION && shared.source_ended.load(Relaxed) {
            return Ok(());
        }
        check(code)
    }

    pub fn stop(&self) -> Result<(), Code> {
        // SAFETY: both are open.
        unsafe {
            AW_MPI_DEMUX_Stop(self.demuxer);
            check(AW_MPI_CLOCK_Stop(self.clock))
        }
    }

    pub fn seek(&self, ms: i32) -> Result<(), Code> {
        // SAFETY: both are open.
        unsafe {
            let result = check(AW_MPI_DEMUX_Seek(self.demuxer, ms));
            AW_MPI_CLOCK_Seek(self.clock);
            result
        }
    }

    /// Where the clip is, in ms.
    pub fn time(&self) -> Result<i32, Code> {
        let mut ms = FAILURE;
        // SAFETY: it is open, and the library writes the time.
        check(unsafe { AW_MPI_CLOCK_GetCurrentMediaTime(self.clock, &mut ms) })?;
        Ok(ms)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: both were opened by us. The file is closed after this.
        unsafe {
            AW_MPI_DEMUX_DestroyChn(self.demuxer);
            AW_MPI_CLOCK_DestroyChn(self.clock);
        }
    }
}
