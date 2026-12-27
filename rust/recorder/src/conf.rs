//! `record.conf`. The app writes it before each recording. Every number is
//! moved into its valid range, and anything missing gets a default.

use hdhero_common::ini::Ini;

use crate::clips::Naming;

const FOLDER: &str = "/DCIM/100HDZRO/";

#[derive(Clone, Debug, Default)]
pub struct Record {
    pub disk: String,
    /// With a slash at the end.
    pub folder: String,
    pub kind: &'static str,
    pub duration_ms: u32,
    /// Below this many megabytes the card counts as full.
    pub full_mb: u32,
    pub size: u64,
    pub audio: bool,
    pub rolling: bool,
    pub naming: Naming,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub width: i32,
    pub height: i32,
    pub fps: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Codec {
    H264,
    #[default]
    H265,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rate {
    /// Constant bit rate.
    #[default]
    Constant,
    /// Variable, with quality limits.
    Variable { min_qp: u32, max_qp: u32 },
    /// Fixed quality for full and for difference pictures.
    Fixed { i_qp: u32, p_qp: u32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Video {
    pub codec: Codec,
    pub width: i32,
    pub height: i32,
    pub fps: i32,
    pub bits_per_second: i32,
    pub rate: Rate,
    /// Pictures from one full picture to the next.
    pub key_interval: i32,
    pub profile: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sound {
    pub device: i32,
    pub sample_rate: i32,
    pub channels: i32,
    pub bits: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundCodec {
    pub aac: bool,
    pub bits_per_second: i32,
}

/// A copy of the text, as long as the C recorder's buffers allowed. The paths
/// built from it end up in fixed buffers in the app.
fn text(ini: &Ini, key: &str) -> Option<String> {
    ini.get("record", key).map(|value| value.chars().take(63).collect())
}

pub fn record(ini: &Ini) -> Record {
    let disk = text(ini, "disk").unwrap_or_else(|| "/mnt/extsd".into());
    let kind = text(ini, "type");
    let known = match kind.as_deref() {
        Some("mp4") => Some("mp4"),
        Some("ts") => Some("ts"),
        _ => None,
    };
    if known.is_none() {
        // Said aloud: a pilot who asked for MP4 and got TS must be able to find out why.
        hdhero_common::warning!("record type {kind:?} is not known, using ts");
        hdhero_common::trace::write("rec", format_args!("loadConf FALLBACK rawType={kind:?} -> packType='ts'"));
    }
    Record {
        folder: format!("{disk}{FOLDER}"),
        disk,
        kind: known.unwrap_or("ts"),
        duration_ms: ini.clamped("record", "duration", 10, 1, 60) as u32 * 60_000,
        full_mb: ini.clamped("record", "full", 50, 50, 2048) as u32,
        size: ini.clamped("record", "size", 1024, 50, 2048) as u64 * 1024 * 1024,
        audio: ini.bool("record", "audio", true),
        // Off unless asked for: an update must never start to remove clips.
        rolling: ini.bool("record", "rolling", false),
        naming: match ini.int("record", "naming", 0) {
            ..=0 => Naming::Contiguous,
            1 => Naming::Date,
            _ => Naming::Elrs,
        },
        label: ini
            .get("record", "label")
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .take(43)
            .collect(),
    }
}

pub fn input(ini: &Ini) -> Input {
    Input {
        width: ini.clamped("vi", "width", 1280, 640, 3840),
        height: ini.clamped("vi", "height", 720, 480, 2160),
        fps: ini.clamped("vi", "fps", 60, 24, 90),
    }
}

/// Settings of the recording, or of the live stream.
pub fn video(ini: &Ini, live: bool) -> Video {
    let (section, kbps, kbps_max) = if live { ("venc_live", 4096, 102_400) } else { ("venc", 16_384, 1_024_000) };
    let h265 = ini.bool(section, "h265", true);
    let quality = match (h265, live) {
        (true, false) => "h265",
        (true, true) => "h265_live",
        (false, false) => "h264",
        (false, true) => "h264_live",
    };
    let qp = |key, default| ini.clamped(quality, key, default, 0, 100) as u32;
    let fps = ini.clamped(section, "fps", 60, 24, 90);
    let gop = ini.clamped(section, "gop", 0, 0, 300);
    Video {
        codec: if h265 { Codec::H265 } else { Codec::H264 },
        width: ini.clamped(section, "width", 1280, 640, 3840),
        height: ini.clamped(section, "height", 720, 480, 2160),
        fps,
        bits_per_second: ini.clamped(section, "kbps", kbps, 32, kbps_max) * 1024,
        rate: match ini.int(section, "rc", 0) {
            1 => Rate::Variable { min_qp: qp("minQP", 10), max_qp: qp("maxQP", 52) },
            2 => Rate::Fixed { i_qp: qp("iQP", 28), p_qp: qp("pQP", 28) },
            _ => Rate::Constant,
        },
        key_interval: if gop == 0 { fps } else { gop },
        profile: ini.clamped(quality, "profile", 0, 0, if h265 { 1 } else { 3 }) as u32,
    }
}

pub fn sound(ini: &Ini) -> Sound {
    Sound {
        device: ini.clamped("ai", "device", 0, 0, 3),
        sample_rate: ini.clamped("ai", "sample_rate", 48_000, 8000, 48_000),
        channels: ini.clamped("ai", "channels", 2, 1, 2),
        bits: ini.clamped("ai", "sample_bits", 16, 8, 32),
    }
}

pub fn sound_codec(ini: &Ini) -> SoundCodec {
    SoundCodec {
        aac: ini.bool("aenc", "aac", true),
        bits_per_second: ini.clamped("aenc", "bps", 64_000, 8000, 128_000),
    }
}

/// `gogglecmd -rec save`: write back what is in use.
pub fn store(ini: &mut Ini, record: &Record, input: Option<Input>, video: Option<Video>) {
    ini.set("record", "disk", &record.disk);
    ini.set("record", "type", record.kind);
    ini.set("record", "duration", record.duration_ms / 60_000);
    ini.set("record", "size", record.size / (1024 * 1024));
    ini.set("record", "full", record.full_mb);
    ini.set("record", "audio", record.audio as i32);
    if let Some(video) = video {
        let h265 = video.codec == Codec::H265;
        let quality = if h265 { "h265" } else { "h264" };
        ini.set("venc", "width", video.width);
        ini.set("venc", "height", video.height);
        ini.set("venc", "fps", video.fps);
        ini.set("venc", "kbps", video.bits_per_second / 1024);
        ini.set("venc", "h265", h265 as i32);
        ini.set("venc", "gop", video.key_interval);
        ini.set(quality, "profile", video.profile);
        match video.rate {
            Rate::Constant => ini.set("venc", "rc", 0),
            Rate::Variable { min_qp, max_qp } => {
                ini.set("venc", "rc", 1);
                ini.set(quality, "minQP", min_qp);
                ini.set(quality, "maxQP", max_qp);
            }
            Rate::Fixed { i_qp, p_qp } => {
                ini.set("venc", "rc", 2);
                ini.set(quality, "iQP", i_qp);
                ini.set(quality, "pQP", p_qp);
            }
        }
    }
    if let Some(input) = input {
        ini.set("vi", "width", input.width);
        ini.set("vi", "height", input.height);
        ini.set("vi", "fps", input.fps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIPPED: &str = include_str!("../../../mkapp/app/app/record/confs/record.conf");

    #[test]
    fn the_shipped_file() {
        let ini = Ini::parse(SHIPPED);
        let r = record(&ini);
        assert_eq!((r.disk.as_str(), r.folder.as_str(), r.kind), ("/mnt/extsd", "/mnt/extsd/DCIM/100HDZRO/", "ts"));
        assert_eq!((r.duration_ms, r.full_mb, r.size, r.audio, r.rolling), (600_000, 50, 1800 << 20, true, false));
        assert_eq!(input(&ini), Input { width: 1280, height: 720, fps: 60 });
        let v = video(&ini, false);
        assert_eq!(
            (v.codec, v.bits_per_second, v.rate, v.key_interval, v.profile),
            (Codec::H265, 24_000 * 1024, Rate::Constant, 60, 0)
        );
        let live = video(&ini, true);
        assert_eq!((live.codec, live.fps, live.bits_per_second, live.profile), (Codec::H264, 30, 2048 * 1024, 1));
        assert_eq!(sound(&ini), Sound { device: 0, sample_rate: 48_000, channels: 2, bits: 16 });
        assert_eq!(sound_codec(&ini), SoundCodec { aac: true, bits_per_second: 64_000 });
    }

    #[test]
    fn bad_values_are_replaced() {
        let r =
            record(&Ini::parse("[record]\ntype=avi\nduration=999\nsize=9999\nfull=1\nnaming=9\nlabel=a b/../c-1_é\n"));
        assert_eq!((r.kind, r.duration_ms, r.size, r.full_mb), ("ts", 3_600_000, 2 << 30, 50));
        assert_eq!((r.naming, r.label.as_str()), (Naming::Elrs, "abc-1_"));
        assert_eq!(video(&Ini::parse("[venc]\nfps=500\nkbps=1\n"), false).fps, 90);
    }

    /// The C recorder mixed up two layouts here and encoded with quality 0.
    #[test]
    fn fixed_quality_reaches_the_encoder() {
        let ini = Ini::parse("[venc]\nrc=2\nh265=0\n[h264]\niQP=20\npQP=22\n");
        assert_eq!(video(&ini, false).rate, Rate::Fixed { i_qp: 20, p_qp: 22 });
    }

    #[test]
    fn save_and_load_agree() {
        for text in [SHIPPED, "[venc]\nrc=1\nh265=0\n[h264]\nmaxQP=40\n", "[venc]\nrc=2\n"] {
            let mut ini = Ini::parse(text);
            let (r, i, v) = (record(&ini), input(&ini), video(&ini, false));
            store(&mut ini, &r, Some(i), Some(v));
            assert_eq!((input(&ini), video(&ini, false)), (i, v));
            assert_eq!(record(&ini).size, r.size);
        }
    }
}
