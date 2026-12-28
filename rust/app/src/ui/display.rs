//! Shows what LVGL draws: in the framebuffer of the goggles, or in the window of
//! the emulator.
//!
//! It draws a little more than there is room for. Which part of that is visible
//! moves around by a few pixels, if the pilot wants that, so that nothing stays
//! at the same place of an OLED for long.

use std::ffi::c_int;
use std::sync::OnceLock;

use super::app::setting;
use super::look;
use crate::ffi::{self, lv_area_t, lv_color_t, lv_disp_draw_buf_t, lv_disp_drv_t, lv_disp_t};
use crate::shared::Shared;

/// How much more, in each direction.
const MORE: i32 = 8;
const LARGE: (i32, i32) = look::SCREEN;
const SMALL: (i32, i32) = (1280 + MORE, 720 + MORE);
const _: () = assert!(LARGE.0 >= SMALL.0 && LARGE.1 >= SMALL.1);

struct Display {
    /// LVGL draws here.
    pixels: *mut lv_color_t,
    buffer: *mut lv_disp_draw_buf_t,
    driver: *mut lv_disp_drv_t,
    display: *mut lv_disp_t,
    #[cfg(not(feature = "emulator"))]
    screen: *mut ffi::FBDEV,
}

// SAFETY: LVGL's mutex protects all of it.
unsafe impl Send for Display {}
unsafe impl Sync for Display {}

static DISPLAY: OnceLock<Display> = OnceLock::new();

#[derive(Clone, Copy, PartialEq, Debug)]
enum Direction {
    Down,
    Right,
    Up,
    Left,
}

/// Which part is visible.
#[derive(Clone, Copy)]
struct Orbit {
    x: i32,
    y: i32,
    /// None if it stays.
    direction: Option<Direction>,
    pictures: u32,
}
static ORBIT: Shared<Orbit> = Shared::new(Orbit { x: 0, y: 0, direction: None, pictures: 0 });
const PICTURES_PER_STEP: u32 = 500;

impl Orbit {
    /// Along a square of this size.
    fn step(&mut self, size: i32) {
        use Direction::*;
        let (position, step, end, next) = match self.direction {
            Some(Down) => (&mut self.y, 1, size, Right),
            Some(Right) => (&mut self.x, 1, size, Up),
            Some(Up) => (&mut self.y, -1, 0, Left),
            Some(Left) => (&mut self.x, -1, 0, Down),
            None => return,
        };
        if (end - *position) * step > 0 {
            *position += step;
            if *position == end {
                self.direction = Some(next);
            }
        }
    }
}

#[test]
fn orbit_is_a_square() {
    let mut orbit = Orbit { x: 0, y: 0, direction: Some(Direction::Down), pictures: 0 };
    let mut places = Vec::new();
    for _ in 0..9 {
        orbit.step(2);
        places.push((orbit.x, orbit.y));
    }
    assert_eq!(places, [(0, 1), (0, 2), (1, 2), (2, 2), (2, 1), (2, 0), (1, 0), (0, 0), (0, 1)]);
}

/// Copy the visible part of a picture, whose rows are `stride` long, to where
/// the video hardware wants its rows without any gaps.
#[cfg(any(test, not(feature = "emulator")))]
fn copy_visible(
    picture: &[lv_color_t],
    stride: usize,
    (x, y): (usize, usize),
    width: usize,
    screen: &mut [lv_color_t],
) {
    for (to, from) in screen.chunks_exact_mut(width).zip(picture.chunks_exact(stride).skip(y)) {
        to.copy_from_slice(&from[x..x + width]);
    }
}

#[test]
fn every_visible_pixel_is_replaced() {
    const AROUND: usize = 16;
    let color = |full| lv_color_t { full };
    // SAFETY: any number is a color.
    let number = |color: lv_color_t| unsafe { color.full };
    for (width, height) in [(1280, 720), (1920, 1080)] {
        let (stride, rows) = (width + MORE as usize, height + MORE as usize);
        for level in 0..=2 {
            let most = if level == 0 { 0 } else { 1 << level };
            for (x, y) in (0..=most).flat_map(|y| (0..=most).map(move |x| (x, y))) {
                let first = (1 + (x + y) * stride * rows) as u32;
                let picture: Vec<_> = (0..(stride * rows) as u32).map(|i| color(first + i)).collect();
                let mut memory = vec![color(0xa5a5_a5a5); AROUND + width * height + AROUND];
                copy_visible(&picture, stride, (x, y), width, &mut memory[AROUND..AROUND + width * height]);
                for (i, &pixel) in memory.iter().enumerate() {
                    let expected = match i.checked_sub(AROUND) {
                        Some(i) if i < width * height => number(picture[(i / width + y) * stride + i % width + x]),
                        _ => 0xa5a5_a5a5,
                    };
                    assert_eq!(number(pixel), expected, "{width}x{height} from {x},{y}: {i}");
                }
            }
        }
    }
}

/// LVGL has drawn a whole picture.
unsafe extern "C" fn show(driver: *mut lv_disp_drv_t, _: *const lv_area_t, pixels: *mut lv_color_t) {
    let mut orbit = ORBIT.get();
    // SAFETY: LVGL passes the driver, and a picture of its size.
    let (stride, rows, picture) = unsafe {
        let (stride, rows) = ((*driver).hor_res as usize, (*driver).ver_res as usize);
        (stride, rows, std::slice::from_raw_parts(pixels, stride * rows))
    };
    let (width, height) = (stride - MORE as usize, rows - MORE as usize);
    #[cfg(feature = "emulator")]
    crate::emulator::window::show(picture, (stride, rows), (orbit.x, orbit.y), (width, height));
    #[cfg(not(feature = "emulator"))]
    if let Some(&Display { screen, .. }) = DISPLAY.get() {
        // SAFETY: `fb_open` has mapped memory for the largest picture.
        unsafe {
            let memory = (*screen).fb_mem.cast::<u8>().add((*screen).fb_mem_offset as usize).cast();
            let memory = std::slice::from_raw_parts_mut(memory, width * height);
            copy_visible(picture, stride, (orbit.x as _, orbit.y as _), width, memory);
            ffi::fb_sync(screen);
        }
    }

    orbit.pictures = orbit.pictures.wrapping_add(1);
    if orbit.pictures.is_multiple_of(PICTURES_PER_STEP) {
        orbit.step(1 << setting!(osd.orbit));
    }
    ORBIT.set(orbit);
    // SAFETY: as above.
    unsafe { ffi::lv_disp_flush_ready(driver) };
}

/// -1 if there is no display. Once.
#[no_mangle]
extern "C" fn lvgl_init_porting() -> c_int {
    #[cfg(not(feature = "emulator"))]
    let screen = {
        let mut screen = Box::<ffi::FBDEV>::default();
        for (to, from) in screen.dev.iter_mut().zip(c"/dev/fb0".to_bytes()) {
            *to = *from as _;
        }
        let screen = Box::leak(screen);
        // SAFETY: the name is in it.
        if unsafe { ffi::fb_open(screen) } == -1 {
            crate::log::error!("open frame buffer error");
            return -1;
        }
        crate::log::info!("register disp drv");
        screen
    };
    #[cfg(feature = "emulator")]
    crate::emulator::window::open(LARGE, (LARGE.0 - MORE, LARGE.1 - MORE));

    // They all stay until the end.
    let pixels = vec![lv_color_t { full: 0 }; buffer_size(LARGE)].leak().as_mut_ptr();
    let buffer = Box::leak(Box::<lv_disp_draw_buf_t>::default());
    let driver = Box::leak(Box::<lv_disp_drv_t>::default());
    // SAFETY: LVGL is ready, and all of this exists.
    let display = unsafe {
        ffi::lv_disp_draw_buf_init(buffer, pixels.cast(), std::ptr::null_mut(), buffer_size(LARGE) as _);
        ffi::lv_disp_drv_init(driver);
        driver.set_full_refresh(1);
        driver.flush_cb = Some(show);
        driver.draw_buf = buffer;
        driver.hor_res = LARGE.0 as _;
        driver.ver_res = LARGE.1 as _;
        ffi::lv_disp_drv_register(driver)
    };
    let display = Display {
        pixels,
        buffer,
        driver,
        display,
        #[cfg(not(feature = "emulator"))]
        screen,
    };
    let _ = DISPLAY.set(display);
    0
}

/// In pixels.
const fn buffer_size(size: (i32, i32)) -> usize {
    size.0 as usize * size.1 as usize * 4
}

fn set_size(size: (i32, i32)) -> c_int {
    lvgl_screen_orbit(false);
    if let Some(&Display { pixels, buffer, driver, display, .. }) = DISPLAY.get() {
        // SAFETY: as above. The memory has room for the largest one.
        unsafe {
            ffi::lv_disp_draw_buf_init(buffer, pixels.cast(), std::ptr::null_mut(), buffer_size(size) as _);
            (*driver).draw_buf = buffer;
            (*driver).hor_res = size.0 as _;
            (*driver).ver_res = size.1 as _;
            ffi::lv_disp_drv_update(display, driver);
        }
    }
    lvgl_screen_orbit(setting!(osd.orbit) > 0);
    0
}

#[no_mangle]
extern "C" fn lvgl_switch_to_720p() -> c_int {
    set_size(SMALL)
}

/// On the BoxPro, whose display is smaller, this is the same.
#[no_mangle]
extern "C" fn lvgl_switch_to_1080p() -> c_int {
    set_size(LARGE)
}

#[no_mangle]
extern "C" fn lvgl_screen_orbit(on: bool) {
    ORBIT.update(|orbit| {
        if on {
            orbit.direction = Some(Direction::Down);
        } else {
            *orbit = Orbit { x: 0, y: 0, direction: None, ..*orbit };
        }
    });
}
