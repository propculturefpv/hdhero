//! What stands in for the goggles on a desktop. None of this is in the firmware.

pub mod keys;
pub mod receiver;
mod video;
pub mod window;
// Goggles 1 have no analog receiver of their own.
#[cfg_attr(feature = "goggle", allow(dead_code))]
pub mod world;
