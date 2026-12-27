//! Clips from the card, and the sounds of the audio test. The closed media
//! libraries do the work, and those only exist on the goggles: the emulator has a
//! player that never plays.

#[cfg(target_arch = "arm")]
mod clip;
#[cfg(target_arch = "arm")]
mod frame_rate;
#[cfg(target_arch = "arm")]
mod output;
#[cfg(target_arch = "arm")]
mod source;
#[cfg(target_arch = "arm")]
mod wav;

#[cfg(target_arch = "arm")]
mod library {
    use aw_sys::{AW_MPI_SYS_Exit, AW_MPI_SYS_Init, AW_MPI_SYS_SetConf, ERRORTYPE, K_FAILURE, MPP_SYS_CONF_S};

    use crate::log::error;

    /// What a call returned when it did not return 0.
    pub type Code = ERRORTYPE;
    pub const FAILURE: Code = K_FAILURE;

    pub fn check(code: Code) -> Result<(), Code> {
        if code == 0 {
            Ok(())
        } else {
            Err(code)
        }
    }

    /// Channels have fixed numbers. Try them in order while they are in use.
    pub fn first_free(
        what: &str,
        count: i32,
        in_use: impl Fn(Code) -> bool,
        open: impl Fn(i32) -> Code,
    ) -> Result<i32, Code> {
        for channel in 0..count {
            match open(channel) {
                0 => return Ok(channel),
                code if in_use(code) => {}
                code => {
                    error!("cannot open {what} {channel}: {code:x}");
                    return Err(code);
                }
            }
        }
        error!("no free {what}");
        Err(FAILURE)
    }

    /// Everything else needs this. Without it, the first call can hang the goggles.
    pub struct System(());

    impl System {
        pub fn new() -> Self {
            // SAFETY: the settings are copied.
            unsafe {
                AW_MPI_SYS_SetConf(&MPP_SYS_CONF_S { nAlignWidth: 32, ..std::mem::zeroed() });
                AW_MPI_SYS_Init();
            }
            Self(())
        }
    }

    impl Drop for System {
        fn drop(&mut self) {
            // SAFETY: what was opened is closed.
            unsafe { AW_MPI_SYS_Exit() };
        }
    }
}

#[cfg(not(target_arch = "arm"))]
mod none {
    use std::ffi::{c_char, c_int, c_void};

    use crate::ffi::{notify_cb_t, player_cmd_t};

    #[no_mangle]
    extern "C" fn media_instantiate(_: *mut c_char, _: notify_cb_t) -> *mut c_void {
        std::ptr::null_mut()
    }

    #[no_mangle]
    extern "C" fn media_control(_: *mut c_void, _: *const player_cmd_t) {}

    #[no_mangle]
    extern "C" fn media_exit(_: *mut c_void) {}

    #[no_mangle]
    extern "C" fn wav_test_play(_: *const c_char) -> c_int {
        -1
    }

    #[no_mangle]
    extern "C" fn wav_test_record(_: *const c_char, _: c_int) -> c_int {
        -1
    }
}
