//! One recording file, written with FFmpeg.

use std::ffi::{c_int, CStr, CString};
use std::ptr;

use aw_sys::*;
use hdhero_common::{debug, error, time::LocalTime};

use crate::conf::{Codec, Sound, SoundCodec, Video};

/// Time stamps come in units of 10 microseconds.
const TIME_BASE: AVRational = AVRational { num: 1, den: 100_000 };

pub struct Mux {
    context: *mut AVFormatContext,
    path: String,
    bytes: u64,
    video: c_int,
    audio: c_int,
}

// SAFETY: the context has no ties to a thread, and using it takes &mut self.
unsafe impl Send for Mux {}

/// What each step of closing a file returned. Negative is an error.
#[derive(Clone, Copy, Debug)]
pub struct Closed {
    pub flush: c_int,
    pub trailer: c_int,
    pub io: c_int,
}

fn check(what: &str, code: c_int) -> Result<(), c_int> {
    if code >= 0 {
        return Ok(());
    }
    let mut text = [0; 256];
    // SAFETY: the buffer and its size belong together, and it ends in a zero.
    let text = unsafe {
        av_strerror(code, text.as_mut_ptr(), text.len() - 1);
        CStr::from_ptr(text.as_ptr()).to_string_lossy()
    };
    error!("{what}: {text} ({code})");
    Err(code)
}

impl Mux {
    /// Create the file with its header. On an error nothing stays behind.
    pub fn create(
        path: &str,
        video: &Video,
        headers: &[u8],
        sound: Option<(&Sound, &SoundCodec)>,
    ) -> Result<Self, c_int> {
        let mut mux = Self { context: ptr::null_mut(), path: path.to_owned(), bytes: 0, video: 0, audio: -1 };
        let c_path = CString::new(path).map_err(|_| -1)?;
        // SAFETY: the pointers are valid during the calls. A context that was
        // allocated is freed when `mux` is dropped.
        unsafe {
            check(
                "file type",
                avformat_alloc_output_context2(&mut mux.context, ptr::null(), ptr::null(), c_path.as_ptr()),
            )?;
            // Fails if the card is read-only, which happens after losing power
            // while recording. Taking it out and in again helps.
            check(path, avio_open(&mut (*mux.context).pb, c_path.as_ptr(), AVIO_FLAG_WRITE as c_int))?;
        }
        let result = mux.write_header(video, headers, sound);
        if result.is_err() {
            mux.release();
            let _ = std::fs::remove_file(path);
        }
        result.map(|()| mux)
    }

    fn write_header(
        &mut self,
        video: &Video,
        headers: &[u8],
        sound: Option<(&Sound, &SoundCodec)>,
    ) -> Result<(), c_int> {
        // SAFETY: the context is valid, and so are the streams it hands out.
        unsafe {
            let stream = self.new_stream()?;
            stream.avg_frame_rate = AVRational { num: video.fps, den: 1 };
            stream.time_base = AVRational { num: 1, den: video.fps };
            self.video = stream.index;
            let codec = &mut *stream.codecpar;
            codec.codec_type = AVMEDIA_TYPE_VIDEO;
            codec.width = video.width;
            codec.height = video.height;
            codec.format = 12; // AV_PIX_FMT_YUVJ420P: the pixels are full range.
            match video.codec {
                Codec::H264 => codec.codec_id = AV_CODEC_ID_H264,
                Codec::H265 => {
                    codec.codec_id = AV_CODEC_ID_HEVC;
                    codec.codec_tag = u32::from_le_bytes(*b"hvc1"); // QuickTime needs this one.
                }
            }
            if !headers.is_empty() {
                // FFmpeg frees this, and may read past its end.
                let copy: *mut u8 = av_mallocz(headers.len() + AV_INPUT_BUFFER_PADDING_SIZE as usize).cast();
                if copy.is_null() {
                    return Err(-libc::ENOMEM);
                }
                ptr::copy_nonoverlapping(headers.as_ptr(), copy, headers.len());
                codec.extradata = copy;
                codec.extradata_size = headers.len() as c_int;
            }

            if let Some((sound, kind)) = sound {
                let stream = self.new_stream()?;
                stream.time_base = AVRational { num: 1, den: sound.sample_rate };
                self.audio = stream.index;
                let codec = &mut *stream.codecpar;
                codec.codec_type = AVMEDIA_TYPE_AUDIO;
                codec.codec_id = if kind.aac { AV_CODEC_ID_AAC } else { AV_CODEC_ID_MP3 };
                codec.channels = sound.channels;
                codec.sample_rate = sound.sample_rate;
            }

            // The ts format has no date, so that shows in mp4 files only.
            let name = self.path.rsplit('/').next().unwrap_or(&self.path).to_owned();
            self.describe(c"title", &name);
            self.describe(c"date", &LocalTime::now().stamp());
            check("write header", avformat_write_header(self.context, ptr::null_mut()))?;
            av_dump_format(self.context, 0, (*self.context).url, 1);
        }
        Ok(())
    }

    /// # Safety
    /// The context has to be valid. The stream lives as long as it does.
    unsafe fn new_stream<'a>(&mut self) -> Result<&'a mut AVStream, c_int> {
        // SAFETY: promised by the caller.
        unsafe { avformat_new_stream(self.context, ptr::null()).as_mut() }.ok_or_else(|| {
            error!("no memory for a stream");
            -libc::ENOMEM
        })
    }

    /// # Safety
    /// The context has to be valid.
    unsafe fn describe(&mut self, key: &CStr, value: &str) {
        let Ok(value) = CString::new(value) else { return };
        // SAFETY: promised by the caller; FFmpeg copies both strings.
        unsafe { av_dict_set(&mut (*self.context).metadata, key.as_ptr(), value.as_ptr(), 0) };
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn write_video(&mut self, data: &[u8], key: bool, time: u64) -> bool {
        self.write(self.video, data, key, time)
    }

    pub fn write_audio(&mut self, data: &[u8], time: u64) -> bool {
        self.audio >= 0 && self.write(self.audio, data, true, time)
    }

    fn write(&mut self, stream: c_int, data: &[u8], key: bool, time: u64) -> bool {
        // SAFETY: the packet does not own the data, so FFmpeg copies it if it
        // keeps it. The stream index came from this context.
        let code = unsafe {
            let mut packet = AVPacket::default();
            av_init_packet(&mut packet);
            packet.stream_index = stream;
            packet.data = data.as_ptr().cast_mut();
            packet.size = data.len() as c_int;
            packet.pts = time as i64;
            packet.dts = time as i64;
            if key {
                packet.flags |= AV_PKT_FLAG_KEY as c_int;
            }
            let base = (**(*self.context).streams.add(stream as usize)).time_base;
            av_packet_rescale_ts(&mut packet, TIME_BASE, base);
            let code = av_interleaved_write_frame(self.context, &mut packet);
            // A packet that only joined the queue is "ok" too. But after one
            // failed write FFmpeg writes nothing more, so the file is lost.
            if code < 0 {
                code
            } else {
                (*(*self.context).pb).error
            }
        };
        self.bytes += data.len() as u64;
        check("write frame", code).is_ok()
    }

    /// Write out everything and finish the file.
    pub fn close(mut self) -> Closed {
        // SAFETY: the header was written, or there would be no Mux.
        let (flush, trailer) =
            unsafe { (av_write_frame(self.context, ptr::null_mut()), av_write_trailer(self.context)) };
        let closed = Closed { flush, trailer, io: self.release() };
        debug!("closed {}: {closed:?}", self.path);
        closed
    }

    fn release(&mut self) -> c_int {
        if self.context.is_null() {
            return 0;
        }
        // SAFETY: the context is valid and not used after this.
        let code = unsafe {
            let code = avio_closep(&mut (*self.context).pb);
            avformat_free_context(self.context);
            code
        };
        self.context = ptr::null_mut();
        code
    }
}

impl Drop for Mux {
    fn drop(&mut self) {
        self.release();
    }
}
