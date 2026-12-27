use super::dm5680::{self, Side};
use super::i2c::FPGA;
use crate::ffi::fan_speed_t;
use crate::log::info;
use crate::shared::Shared;

/// The last speeds that were set.
#[no_mangle]
static fan_speed: Shared<fan_speed_t> = Shared::new(fan_speed_t { top: 0, left: 0, right: 0 });

pub fn speeds() -> fan_speed_t {
    fan_speed.get()
}

/// Percent for each level of the top fan.
const TOP: [u8; 6] = [0, if cfg!(feature = "boxpro") { 24 } else { 17 }, 33, 41, 62, 100];

#[no_mangle]
pub extern "C" fn fans_top_setspeed(level: u8) {
    info!("top fan: {level}");
    let level = level.min(5);
    fan_speed.update(|speed| speed.top = level);
    FPGA.write(0x83, TOP[usize::from(level)]);
}

/// The BoxPro has only the top fan.
#[no_mangle]
pub extern "C" fn fans_left_setspeed(speed: u8) {
    if cfg!(not(feature = "boxpro")) {
        fan_speed.update(|now| now.left = speed);
        dm5680::set_fan(Side::Left, speed);
        info!("left fan: {speed}");
    }
}

#[no_mangle]
pub extern "C" fn fans_right_setspeed(speed: u8) {
    if cfg!(not(feature = "boxpro")) {
        fan_speed.update(|now| now.right = speed);
        dm5680::set_fan(Side::Right, speed);
        info!("right fan: {speed}");
    }
}
