//! Link the goggles' closed media libraries and FFmpeg.
//!
//! The closed libraries use each other without saying so, and count on the
//! program to load them all. So name every one, in the order the C recorder
//! had, and stop the linker from leaving out those it thinks are unused.

const MEDIA: &str = "_ise_mo adecoder awmjpegplus cdc_base cdx_base cdx_common cdx_parser cdx_stream \
    cedarx_aencoder cedarx_tencoder cedarxrender cedarxstream cutils hwdisplay ion isp_ini ISP media_mpp \
    media_utils MemAdapter mpp_component mpp_ise mpp_isp mpp_vi mpp_vo sample_confparser vdecoder VE \
    venc_base venc_codec vencoder videoengine asound glog aw_aacdec awh264 awh265 awmd aw_mp3dec aw_wavdec";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("arm") {
        return;
    }
    let root = format!("{}/../../lib", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let arg = |text: &str| println!("cargo::rustc-link-arg-bins={text}");
    arg("-Wl,--no-as-needed");
    for folder in ["ffmpeg/lib", "softwinner/lib"] {
        println!("cargo::rerun-if-changed={root}/{folder}");
        arg(&format!("-L{root}/{folder}"));
        arg(&format!("-Wl,-rpath-link,{root}/{folder}"));
    }
    for library in ["stdc++", "avcodec", "z", "avformat", "avutil"] {
        arg(&format!("-l{library}"));
    }
    for library in MEDIA.split_whitespace() {
        arg(&format!("-l{library}"));
    }
}
