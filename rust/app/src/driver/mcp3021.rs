//! The battery voltage. The first revision of the goggles has an MCP3021 for it,
//! later ones ask the FPGA.

use std::ffi::c_int;
use std::sync::Once;

use super::i2c::FPGA;
use super::number_in;
use crate::log::{error, info};
use crate::state::{revision, set_revision, Revision};

fn from_mcp3021() -> i32 {
    static ONCE: Once = Once::new();
    number_in("/sys/bus/iio/devices/iio:device0/in_voltage0_raw").unwrap_or_else(|| {
        ONCE.call_once(|| error!("cannot read the MCP3021"));
        -1
    })
}

fn from_fpga() -> i32 {
    let raw = u16::from_le_bytes([FPGA.read(0x12), FPGA.read(0x13)]);
    if revision() == Revision::Unknown {
        // Only the first revision has nothing connected here.
        let found = if raw == 0 { Revision::First } else { Revision::Second };
        set_revision(found);
        info!("The voltage comes from the {}", if found == Revision::First { "MCP3021" } else { "FPGA" });
        if found == Revision::First {
            return from_mcp3021();
        }
    }
    (f64::from(raw) * 6.5 + 270.0) as i32
}

/// In mV, -1 if it cannot be read.
#[no_mangle]
pub extern "C" fn read_voltage() -> c_int {
    #[cfg(feature = "emulator")]
    if let Some(mv) = crate::emulator::world::battery_mv() {
        return mv;
    }
    if revision() == Revision::First {
        from_mcp3021()
    } else {
        from_fpga()
    }
}

/// The first reading finds out the revision.
#[no_mangle]
extern "C" fn mcp3021_init() {
    read_voltage();
}
