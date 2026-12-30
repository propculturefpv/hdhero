//! The voltage converter in the processor. It measures the signal strength of the
//! analog receiver. The first goggles do not use it.

use std::ffi::c_int;

#[cfg(not(feature = "goggle"))]
pub use converter::{read, switch};

#[cfg(feature = "goggle")]
fn switch(_on: bool) {}
#[cfg(feature = "goggle")]
fn read() -> Option<i32> {
    None
}

#[no_mangle]
extern "C" fn gpadc_init() {
    #[cfg(not(feature = "goggle"))]
    converter::init();
}

#[no_mangle]
extern "C" fn gpadc_on(on: u8) {
    switch(on != 0);
}

#[no_mangle]
extern "C" fn gpdac0_get() -> c_int {
    read().unwrap_or(-1)
}

/// 0 if `gpdac0_get_fast` is now really fast.
#[no_mangle]
extern "C" fn gpadc_fast_init() -> c_int {
    if prepare_fast() {
        0
    } else {
        -1
    }
}

/// Like `gpdac0_get`, but after `gpadc_fast_init` only one read from memory. For
/// sweeps, which measure hundreds of times a second.
#[no_mangle]
extern "C" fn gpdac0_get_fast() -> c_int {
    read_fast().unwrap_or(-1)
}

pub fn prepare_fast() -> bool {
    #[cfg(not(any(feature = "goggle", feature = "emulator")))]
    return converter::map();
    #[cfg(any(feature = "goggle", feature = "emulator"))]
    false
}

pub fn read_fast() -> Option<i32> {
    #[cfg(not(any(feature = "goggle", feature = "emulator")))]
    if let Some(value) = converter::read_mapped() {
        return Some(value);
    }
    read()
}

#[cfg(not(feature = "goggle"))]
mod converter {
    use crate::driver::sleep_us;
    use crate::log::info;
    use crate::util::execute;

    const ANSWER: &str = "/tmp/adc0";

    pub fn init() {
        execute("aww 0x030019ec 0x00010001"); // clock
        execute("aww 0x05070008 0x00000001"); // channel 0
    }

    pub fn switch(on: bool) {
        execute(if on { "aww 0x05070004 0xffbd0000" } else { "aww 0x05070004 0xffbc0000" });
    }

    pub fn read() -> Option<i32> {
        #[cfg(feature = "emulator")]
        if let Some(value) = crate::emulator::world::converter() {
            return Some(value);
        }
        if cfg!(feature = "emulator") {
            return None;
        }
        // Not `execute`: this runs ten times a second and would fill the log.
        crate::util::shell(c"awr 0x05070080 > /tmp/adc0");
        sleep_us(10_000);
        match std::fs::read_to_string(ANSWER) {
            Ok(answer) => parse(&answer),
            Err(error) => {
                info!("{ANSWER}: {error}");
                Some(1)
            }
        }
    }

    /// `read 0x05070080:0x00000123`
    fn parse(answer: &str) -> Option<i32> {
        let (register, value) = answer.trim_ascii().strip_prefix("read")?.split_once(':')?;
        let hex = |text: &str| u32::from_str_radix(text.trim_ascii().strip_prefix("0x")?, 16).ok();
        (hex(register)? == REGISTER as u32).then_some(hex(value)? as i32)
    }

    const REGISTER: libc::off_t = 0x0507_0080;

    #[cfg(not(feature = "emulator"))]
    static MAPPED: std::sync::atomic::AtomicPtr<u32> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

    #[cfg(not(feature = "emulator"))]
    pub fn map() -> bool {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        use std::sync::atomic::Ordering::Release;

        if read_mapped().is_some() {
            return true;
        }
        let memory = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_SYNC).open("/dev/mem");
        let Ok(memory) = memory.inspect_err(|e| info!("/dev/mem: {e}, sampling with awr")) else { return false };
        // SAFETY: asks for one number.
        let page = match unsafe { libc::sysconf(libc::_SC_PAGESIZE) } {
            size @ 1.. => size as libc::off_t,
            _ => 4096,
        };
        let start = REGISTER & !(page - 1);
        // SAFETY: a new mapping of one page, only for reading.
        let mapped = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                page as usize,
                libc::PROT_READ,
                libc::MAP_SHARED,
                memory.as_raw_fd(),
                start,
            )
        };
        if mapped == libc::MAP_FAILED {
            info!("mapping the converter: {}, sampling with awr", std::io::Error::last_os_error());
            return false;
        }
        // SAFETY: the register is inside the page.
        MAPPED.store(unsafe { mapped.cast::<u8>().add((REGISTER - start) as usize).cast() }, Release);
        info!("fast sampling enabled");
        true
    }

    /// The converter has 12 bits.
    #[cfg(not(feature = "emulator"))]
    pub fn read_mapped() -> Option<i32> {
        let register = MAPPED.load(std::sync::atomic::Ordering::Acquire);
        // SAFETY: mapped once and never unmapped.
        (!register.is_null()).then(|| unsafe { register.read_volatile() } as i32 & 0xfff)
    }

    #[test]
    fn answers_of_awr() {
        assert_eq!(parse("read 0x05070080:0x00000123\n"), Some(0x123));
        assert_eq!(parse("read 0x05070084:0x123"), None);
        assert_eq!(parse("read 0x05070080"), None);
        assert_eq!(parse(""), None);
    }
}
