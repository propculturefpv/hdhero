//! Asks each chip for its name and writes the answers to the log.

use crate::driver::{dm5680, dm6302, hardware, i2c, sleep_us, tp2825};
use crate::ffi::g_setting;
use crate::log::info;

const WAIT_US: u64 = 100_000;

fn report(good: bool, what: &str) {
    info!("{}{what}", if good { "[Pass] " } else { "[Error]" });
}

#[no_mangle]
extern "C" fn self_test() {
    if cfg!(feature = "goggle2") {
        crate::util::execute("dispw -s vdpo 1080p50");
        crate::util::execute("aww 0x0300b340 0x00000008");
    }
    // SAFETY: a plain flag.
    if !unsafe { g_setting.storage.selftest } {
        return;
    }
    info!("==== Self Test ======================");
    let version = i2c::FPGA.read(0xff);
    report(version != 0, &format!("FPGA ver = {version}"));

    let versions = dm5680::ask_versions(WAIT_US);
    for (side, version) in ["left ", "right"].iter().zip(versions) {
        report(version != 0, &format!("UART communicate {side} DM5680 ver={version:x}"));
    }

    dm5680::reset_hdmi_out(0);
    dm5680::reset_hdmi_out(1);
    sleep_us(WAIT_US);
    let vendor = i2c::IT66121.read(0x00);
    report(vendor == 0x54, &format!("IT66121(R, HDMI_TX) Vender ID = 0x{vendor:x}"));
    dm5680::reset_hdmi_out(0);

    dm5680::reset_hdmi_in(0);
    dm5680::reset_hdmi_in(1);
    sleep_us(WAIT_US);
    let vendor = i2c::IT66021.read(0x00);
    report(vendor == 0x54, &format!("IT66021(L, HDMI_RX) Vender ID = 0x{vendor:x}"));
    dm5680::reset_hdmi_in(0);

    #[cfg(feature = "goggle")]
    report(true, &format!("AL ver = 0x{:x}", i2c::AL_FPGA.read(0xff)));

    tp2825::TP2825_open();
    let (register, expected) = if cfg!(feature = "goggle") { (0x00, 0x11) } else { (0x0b, 0xd0) };
    let version = i2c::TP2825.read(register);
    report(version == expected, &format!("TP2825 ver = 0x{version:x}"));
    tp2825::TP2825_close();

    dm5680::reset_radio(0);
    sleep_us(1000);
    dm5680::reset_radio(1);
    sleep_us(WAIT_US);
    for (side, answer) in ["(Left)  =", "(Right) ="].iter().zip(dm6302::ask()) {
        report(answer == 0x18, &format!("DM6302 {side} 0x{answer:x}"));
    }
    dm5680::reset_radio(0);

    report(hardware::Get_HAN_status() != 0, "HAN Status.");
    if cfg!(not(feature = "goggle")) {
        let done = i2c::FPGA.read(0x1b);
        report(done == 1, &format!("DDR calib_done = {done}"));
    }
    info!("==== Log  ======================");
}
