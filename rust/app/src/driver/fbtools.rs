//! The framebuffer. The menu is copied into it. The emulator has a window
//! instead.

use std::ffi::{c_int, c_void};
use std::io;

use crate::ffi::FBDEV;
use crate::log::error;

const FBIOGET_VSCREENINFO: u32 = 0x4600;
const FBIOGET_FSCREENINFO: u32 = 0x4602;
const FBIOPAN_DISPLAY: u32 = 0x4606;
/// Allwinner's own: write what is still in the processor's cache to memory.
const FBIO_CACHE_SYNC: u32 = 0x4630;

/// # Safety
/// `dev` must hold a C string.
unsafe fn open(screen: &mut FBDEV) -> io::Result<()> {
    let ok = |result: c_int| if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) };
    // SAFETY: the structs are the kernel's, and the pointers are valid.
    unsafe {
        screen.fb = ok(libc::open(screen.dev.as_ptr(), libc::O_RDWR))?;
        ok(libc::ioctl(screen.fb, FBIOGET_VSCREENINFO as _, &raw mut screen.fb_var))?;
        ok(libc::ioctl(screen.fb, FBIOGET_FSCREENINFO as _, &raw mut screen.fb_fix))?;
        // Memory is mapped in whole pages, the picture may start inside one.
        screen.fb_mem_offset = screen.fb_fix.smem_start % libc::sysconf(libc::_SC_PAGESIZE) as std::ffi::c_ulong;
        let memory = libc::mmap(
            std::ptr::null_mut(),
            screen.fb_fix.smem_len as usize + screen.fb_mem_offset as usize,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            screen.fb,
            0,
        );
        if memory == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        screen.fb_mem = memory;
    }
    Ok(())
}

/// Opens the device in `dev`. -1 if that fails.
#[no_mangle]
unsafe extern "C" fn fb_open(screen: *mut FBDEV) -> c_int {
    // SAFETY: the caller passes a valid one, with a name in it.
    match unsafe { open(&mut *screen) } {
        Ok(()) => 0,
        Err(e) => {
            error!("cannot open the framebuffer: {e}");
            -1
        }
    }
}

/// Show what was drawn.
#[no_mangle]
unsafe extern "C" fn fb_sync(screen: *mut FBDEV) {
    // SAFETY: the caller passes one that `fb_open` has filled.
    unsafe {
        let screen = &mut *screen;
        let (width, height) = (screen.fb_var.xres, screen.fb_var.yres);
        let size = screen.fb_var.bits_per_pixel / 8 * width * height;
        let start = screen.fb_mem.cast::<u8>().add(screen.fb_mem_offset as usize);
        let mut range: [*mut c_void; 2] = [start.cast(), start.add(size as usize).cast()];
        libc::ioctl(screen.fb, FBIO_CACHE_SYNC as _, &raw mut range);
        screen.fb_var.yoffset = 0;
        // Allwinner's driver takes the part that has changed from here.
        screen.fb_var.reserved = [0, 0, width, height];
        libc::ioctl(screen.fb, FBIOPAN_DISPLAY as _, &raw mut screen.fb_var);
    }
}
