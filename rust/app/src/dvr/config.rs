//! What to record, and the file that tells the recorder.
//!
//! The recorder reads a private copy in memory. It may still use the last one for
//! the live stream, so every change goes into a new file.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use hdhero_common::ini::Ini;
use hdhero_common::trace;

use super::audio;
use crate::ffi::{self, g_hw_stat, g_setting, g_source_info, setting_record_t, video_resolution_t};

/// The pilot's settings, and what the video looked like, when recording was
/// asked for.
#[derive(Clone)]
pub struct Snapshot {
    pub record: setting_record_t,
    pub camera: video_resolution_t,
    pub source: ffi::source_t,
    pub pal: i32,
    pub hdmi: ffi::hdmiin_vtmg_t,
    pub label: String,
}

impl Snapshot {
    /// All but the label.
    pub fn take() -> Self {
        // SAFETY: plain numbers.
        let mut snapshot = unsafe {
            Self {
                record: g_setting.record,
                camera: ffi::camera_video_snapshot().mode,
                source: g_source_info.source,
                pal: g_hw_stat.av_pal[(g_hw_stat.is_av_in != 0) as usize],
                hdmi: g_hw_stat.hdmiin_vtmg,
                label: String::new(),
            }
        };
        // A clock that was never set changes only this recording, not the setting.
        if snapshot.record.naming == ffi::SETTING_NAMING_DATE {
            let mut date = ffi::rtc_date::default();
            // SAFETY: both only use `date`.
            if unsafe {
                ffi::rtc_get_clock(&mut date);
                date.year <= 1970 || ffi::rtc_has_valid_date(&mut date) != 0
            } {
                snapshot.record.naming = ffi::SETTING_NAMING_CONTIGUOUS;
            }
        }
        snapshot
    }

    /// Width, height, frames per second, and kbit/s with their codec.
    fn video(&self) -> (i32, i32, i32, i32, bool) {
        const HD: (i32, i32) = (1280, 720);
        const FULL: (i32, i32) = (1920, 1080);
        let ((width, height), fps, h265) = match self.source {
            ffi::SOURCE_HDZERO => match self.camera {
                ffi::VR_1080P30 => (FULL, 60, false),
                ffi::VR_1080P24 => (FULL, 50, false),
                ffi::VR_540P90 | ffi::VR_540P90_CROP => (HD, 90, false),
                _ => (HD, 60, true),
            },
            ffi::SOURCE_AV_IN | ffi::SOURCE_AV_MODULE => (HD, if self.pal != 0 { 50 } else { 60 }, true),
            _ => match self.hdmi {
                ffi::HDMIIN_VTMG_1080P60 => (FULL, 60, false),
                ffi::HDMIIN_VTMG_1080P50 | ffi::HDMIIN_VTMG_1080Pother => (FULL, 50, false),
                ffi::HDMIIN_VTMG_720P50 => (HD, 50, false),
                ffi::HDMIIN_VTMG_720P100 => (HD, 90, false),
                _ => (HD, 60, false),
            },
        };
        let kbps = if h265 { 24000 } else { 34000 };
        let kbps = match self.record.bitrate_scale {
            ffi::SETTING_RECORD_BITRATE_SCALE_HALF => kbps / 2,
            ffi::SETTING_RECORD_BITRATE_SCALE_QUARTER => kbps / 4,
            ffi::SETTING_RECORD_BITRATE_SCALE_HIGH => kbps * 3 / 2,
            ffi::SETTING_RECORD_BITRATE_SCALE_MAX => kbps * 2,
            _ => kbps,
        };
        (width, height, fps, kbps, h265)
    }

    fn write(&self, ini: &mut Ini) {
        let record = &self.record;
        ini.set("record", "type", self.file_type());
        let (width, height, fps, kbps, h265) = self.video();
        ini.set("venc", "width", width);
        ini.set("venc", "height", height);
        ini.set("venc", "fps", fps);
        ini.set("venc", "kbps", kbps);
        ini.set("venc", "h265", h265 as i32);
        // The bit rate is a target with a constant rate, and a limit with a
        // variable one. Set both codecs, so that a change of source does not
        // bring old values back.
        let variable = record.rc_mode == ffi::SETTING_RECORD_RC_VBR;
        ini.set("venc", "rc", variable as i32);
        for codec in ["h264", "h265"] {
            if variable {
                ini.set(codec, "quality", record.vbr_quality);
                ini.set(codec, "maxQP", record.vbr_max_qp);
            } else {
                ini.set(codec, "maxQP", 52);
            }
        }
        ini.set("record", "audio", record.audio as i32);
        ini.set("record", "naming", record.naming);
        ini.set("record", "rolling", record.rolling as i32);
        ini.set("record", "label", &self.label);
    }

    pub fn file_type(&self) -> &'static str {
        if self.record.format_ts {
            "ts"
        } else {
            "mp4"
        }
    }
}

fn write_camera(ini: &mut Ini, video: video_resolution_t) {
    let fps = match video {
        ffi::VR_720P50 | ffi::VR_1080P24 | ffi::VR_1080P50 => 50,
        ffi::VR_720P30 => 30,
        ffi::VR_540P90 | ffi::VR_540P90_CROP => 90,
        ffi::VR_1080P30 if !cfg!(feature = "boxpro") => 30,
        ffi::VR_1080P60 => 59, // The hardware needs this for 1080p60.
        _ => 60,
    };
    let full = matches!(video, ffi::VR_1080P30 | ffi::VR_1080P24 | ffi::VR_1080P50 | ffi::VR_1080P60);
    let (width, height) = if full && !cfg!(feature = "boxpro") { (1920, 1080) } else { (1280, 720) };
    ini.set("vi", "width", width);
    ini.set("vi", "height", height);
    ini.set("vi", "fps", fps);
}

/// In memory, so it is gone when the goggles are switched off.
const PARENT: &str = "/tmp/hdz-dvr-control";

/// Whether no app has run since the goggles were switched on. Ask before `prepare`.
pub fn is_first() -> bool {
    // SAFETY: a C string.
    let missing = unsafe { libc::access(c"/tmp/hdz-dvr-control".as_ptr(), libc::F_OK) } != 0;
    missing && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT)
}

/// The files in memory that this process made for the recorder.
pub struct Config {
    folder: PathBuf,
    ini: Ini,
    /// The newest one.
    pub path: PathBuf,
    /// The one that the recorder accepted last. It stays on that one if it
    /// refuses a newer one.
    accepted: Option<PathBuf>,
    count: u32,
}

impl Config {
    pub fn prepare() -> Option<Self> {
        if !in_memory() {
            return None;
        }
        let parent = Path::new(PARENT);
        let private = |path: &Path| DirBuilder::new().mode(0o700).create(path);
        let _ = private(parent);
        let found = fs::symlink_metadata(parent).ok()?;
        // SAFETY: no arguments.
        if !found.is_dir() || found.uid() != unsafe { libc::geteuid() } || found.mode() & 0o77 != 0 {
            return None;
        }
        let folder = parent.join(std::process::id().to_string());
        private(&folder).ok()?;

        const LIMIT: u64 = 65536;
        let stock = crate::c::os(std::ffi::CStr::from_bytes_with_nul(ffi::REC_CONF).ok()?);
        let mut text = Vec::new();
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(stock).ok()?;
        file.take(LIMIT + 1).read_to_end(&mut text).ok()?;
        if text.len() as u64 > LIMIT {
            return None;
        }
        let path = folder.join("record.conf");
        let mut copy = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).ok()?;
        copy.write_all(&text).ok()?;
        let ini = Ini::parse(&String::from_utf8_lossy(&text));
        Some(Self { folder, ini, path, accepted: None, count: 0 })
    }

    /// Write a new file. The one before is given back, for `answered`.
    pub fn change(&mut self, video: video_resolution_t, start: Option<&Snapshot>) -> Option<PathBuf> {
        self.count += 1;
        let mut ini = self.ini.clone();
        write_camera(&mut ini, video);
        if let Some(snapshot) = start {
            snapshot.write(&mut ini);
        }
        let pending = self.folder.join("pending.conf");
        let next = self.folder.join(format!("record-{}.conf", self.count));
        if fs::write(&pending, ini.text()).and_then(|()| fs::rename(&pending, &next)).is_err() {
            let _ = fs::remove_file(&pending);
            return None;
        }
        self.ini = ini;
        if let Some(snapshot) = start {
            let record = &snapshot.record;
            audio::select(record.audio_source, record.mic_gain, record.linein_gain);
            // The recorder makes a .ts file of anything it does not know.
            let written = Ini::load(&next).get("record", "type").unwrap_or_default();
            let wanted = snapshot.file_type();
            trace::write(
                "app",
                format_args!("update_conf format_ts={} want={wanted} got={written}", record.format_ts as i32),
            );
        }
        Some(std::mem::replace(&mut self.path, next))
    }

    /// Remove the files that the recorder no longer uses. `Err`: it is gone.
    pub fn answered(&mut self, before: PathBuf, error: Result<i32, i32>) {
        if !matches!(error, Ok(1..)) {
            if let Some(old) = self.accepted.take().filter(|old| *old != self.path) {
                let _ = fs::remove_file(old);
            }
            self.accepted = error.is_ok().then(|| self.path.clone());
        }
        if self.accepted.as_ref() != Some(&before) {
            let _ = fs::remove_file(before);
        }
    }
}

/// These files must not wear out the flash.
#[cfg(target_os = "linux")]
fn in_memory() -> bool {
    let mut info = std::mem::MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: a C string, and the kernel fills in the rest.
    unsafe { libc::statfs(c"/tmp".as_ptr(), info.as_mut_ptr()) == 0 && info.assume_init().f_type as i64 == 0x0102_1994 }
}

#[cfg(not(target_os = "linux"))]
fn in_memory() -> bool {
    true
}
