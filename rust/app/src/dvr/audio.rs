//! The microphones, the line in and out, and how loud they are.

use std::ffi::c_int;

use crate::ffi::{self, g_setting};
use crate::shared::Shared;
use crate::util::execute;

static LINE_OUT: Shared<bool> = Shared::new(false);
static MUTED: Shared<bool> = Shared::new(false);

/// Connect or disconnect something, see `mkapp/app/script/audio_sel.sh`.
fn connect(what: &str) {
    execute(&format!("/mnt/app/script/audio_sel.sh {what}"));
}

fn set(control: &str, value: c_int) {
    execute(&format!("amixer cset name='{control}' {value}"));
}

fn live_volume() -> c_int {
    // SAFETY: a plain number.
    unsafe { g_setting.record.live_audio_volume }
}

#[no_mangle]
extern "C" fn dvr_enable_line_out(enable: bool) {
    LINE_OUT.set(enable);
    MUTED.set(false);
    if enable {
        connect("out_on");
        dvr_set_live_audio_volume(live_volume());
        connect("out_linein_on");
        connect("out_dac_off");
    } else {
        connect("out_off");
    }
}

#[no_mangle]
extern "C" fn dvr_live_audio_is_enabled() -> bool {
    LINE_OUT.get()
}

#[no_mangle]
extern "C" fn dvr_set_dvr_audio_volume(volume: c_int) {
    /// Line out, and what goes into it.
    const STEPS: [(c_int, c_int); 9] =
        [(0, 0), (26, 134), (28, 145), (29, 150), (29, 153), (30, 155), (30, 157), (31, 158), (31, 160)];
    let (line_out, dac) = STEPS[volume.clamp(0, 8) as usize];
    set("lineout volume", line_out);
    for control in ["DAC volume", "AIF1 DAC timeslot 0 volume", "AIF1 DAC timeslot 1 volume"] {
        execute(&format!("amixer cset name='{control}' {dac},{dac}"));
    }
}

#[no_mangle]
extern "C" fn dvr_set_live_audio_volume(volume: c_int) {
    let volume = volume.clamp(0, 10);
    let gain = (volume.pow(3) * 7 + 500) / 1000;
    set("lineout volume", (volume * 31 + 5) / 10);
    set("LINEINL/R to L_R output mixer gain", if volume > 0 { gain.max(1) } else { gain });
}

#[no_mangle]
extern "C" fn dvr_set_mic_gain(gain: c_int) {
    set("MIC1 boost AMP gain control", gain.clamp(0, 7));
}

#[no_mangle]
extern "C" fn dvr_set_linein_gain(gain: c_int) {
    let gain = gain.clamp(0, 7);
    set("ADC input gain control", gain);
    set("MIC2 boost AMP gain control", gain);
}

/// Whether or not the line out is on: that is not known after a start, and can
/// be wrong after a change of source during an audio test. Not muting would mix
/// live sound into the playback, and muting too often does no harm.
#[no_mangle]
extern "C" fn dvr_mute_live_audio() {
    connect("out_linein_off");
    set("LINEINL/R to L_R output mixer gain", 0);
    MUTED.set(true);
}

#[no_mangle]
extern "C" fn dvr_restore_live_audio() {
    if MUTED.get() && LINE_OUT.get() {
        dvr_set_live_audio_volume(live_volume());
        connect("out_linein_on");
        MUTED.set(false);
    }
}

pub fn select(source: ffi::setting_record_audio_source_t, mic_gain: c_int, line_in_gain: c_int) {
    connect(match source {
        ffi::SETTING_RECORD_AUDIO_SOURCE_MIC => "in_mic1",
        ffi::SETTING_RECORD_AUDIO_SOURCE_LINE_IN => "in_mic2",
        _ => "in_linein",
    });
    if source == ffi::SETTING_RECORD_AUDIO_SOURCE_MIC {
        dvr_set_mic_gain(mic_gain);
    } else {
        dvr_set_linein_gain(line_in_gain);
    }
}

#[no_mangle]
extern "C" fn dvr_select_audio_source(source: u8) {
    // SAFETY: plain numbers.
    let (mic_gain, line_in_gain) = unsafe { (g_setting.record.mic_gain, g_setting.record.linein_gain) };
    select(source.into(), mic_gain, line_in_gain);
}
