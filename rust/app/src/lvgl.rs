//! The mutex that everyone holds who calls LVGL or switches the video source.

use std::ffi::{c_char, c_void, CStr, CString};

#[allow(dead_code)] // Until the last page is Rust.
mod more;

use crate::ffi;
use crate::ui::style::Style;

pub use more::*;

pub struct Lock(());

impl Lock {
    pub fn new() -> Self {
        // SAFETY: it lives as long as the app.
        unsafe { libc::pthread_mutex_lock(&raw mut ffi::lvgl_mutex) };
        Self(())
    }

    /// None once `give_up` says so, for a thread that the holder may wait for.
    pub fn unless(give_up: impl Fn() -> bool) -> Option<Self> {
        while !give_up() {
            if lock_for_a_while() {
                return Some(Self(()));
            }
        }
        None
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: this thread has locked it.
        unsafe { libc::pthread_mutex_unlock(&raw mut ffi::lvgl_mutex) };
    }
}

pub const fn rgb(red: u8, green: u8, blue: u8) -> ffi::lv_color_t {
    ffi::lv_color_t { full: u32::from_be_bytes([0xff, red, green, blue]) }
}

/// A part of the size of the parent, as LVGL writes it.
pub const fn percent(part: i32) -> i32 {
    part | 1 << 13
}

/// Something on a screen. LVGL owns it, and it is there for as long as the app,
/// or until `delete`.
/// Only use it while holding LVGL's mutex.
///
/// `NONE` stands for something that this product or this setting does not have.
/// It can be used like any other, and nothing happens.
#[derive(Clone, Copy, PartialEq)]
#[repr(transparent)]
pub struct Object(*mut ffi::lv_obj_t);

// SAFETY: LVGL does not care which thread it is, only that there is one at a time.
unsafe impl Send for Object {}
unsafe impl Sync for Object {}

/// The size that the content needs.
pub const FIT: i32 = percent(2001);

/// Something that LVGL does again and again, with its mutex held.
#[derive(Clone, Copy)]
pub struct Timer(*mut ffi::lv_timer_t);

impl Timer {
    pub fn new(milliseconds: u32, run: fn()) -> Self {
        unsafe extern "C" fn call(timer: *mut ffi::lv_timer_t) {
            // SAFETY: the function that `new` has put there.
            unsafe { std::mem::transmute::<*mut c_void, fn()>((*timer).user_data)() }
        }
        // SAFETY: the caller has LVGL's mutex.
        Self(unsafe { ffi::lv_timer_create(Some(call), milliseconds, run as *mut c_void) })
    }

    /// Only once. LVGL deletes it afterwards.
    pub fn once(milliseconds: u32, run: fn()) -> Self {
        let timer = Self::new(milliseconds, run);
        // SAFETY: as above.
        unsafe { ffi::lv_timer_set_repeat_count(timer.0, 1) };
        timer
    }

    /// So many times, unless `run` deletes it before.
    pub fn repeat(milliseconds: u32, times: i32, run: fn(Self)) {
        unsafe extern "C" fn call(timer: *mut ffi::lv_timer_t) {
            // SAFETY: the function that `repeat` has put there.
            unsafe { std::mem::transmute::<*mut c_void, fn(Timer)>((*timer).user_data)(Timer(timer)) }
        }
        // SAFETY: the caller has LVGL's mutex.
        unsafe {
            let timer = ffi::lv_timer_create(Some(call), milliseconds, run as *mut c_void);
            ffi::lv_timer_set_repeat_count(timer, times);
        }
    }

    /// Nobody may use it any more.
    pub fn delete(self) {
        // SAFETY: as above, and the timer exists.
        unsafe { ffi::lv_timer_del(self.0) };
    }
}

/// What LVGL takes as a text. It makes a copy.
pub trait Text {
    fn with<R>(&self, use_it: impl FnOnce(*const c_char) -> R) -> R;
}

impl Text for &CStr {
    fn with<R>(&self, use_it: impl FnOnce(*const c_char) -> R) -> R {
        use_it(self.as_ptr())
    }
}

impl Text for &CString {
    fn with<R>(&self, use_it: impl FnOnce(*const c_char) -> R) -> R {
        use_it(self.as_ptr())
    }
}

/// Without what follows a zero byte.
impl Text for &str {
    fn with<R>(&self, use_it: impl FnOnce(*const c_char) -> R) -> R {
        let text = self.split('\0').next().unwrap_or_default();
        use_it(CString::new(text).unwrap_or_default().as_ptr())
    }
}

impl Text for &String {
    fn with<R>(&self, use_it: impl FnOnce(*const c_char) -> R) -> R {
        self.as_str().with(use_it)
    }
}

/// The part and the state of an object that a style is for.
pub const MAIN: u32 = ffi::LV_PART_MAIN | ffi::LV_STATE_DEFAULT as u32;
pub const INDICATOR: u32 = ffi::LV_PART_INDICATOR | ffi::LV_STATE_DEFAULT as u32;

// SAFETY, for all of these: not null, so it was created by LVGL and still exists.
// Whoever has an `Object` holds the mutex. LVGL copies the texts.
#[allow(clippy::undocumented_unsafe_blocks)]
impl Object {
    pub const NONE: Self = Self(std::ptr::null_mut());

    /// The screen that is shown.
    pub fn screen() -> Self {
        unsafe { Self(ffi::lv_disp_get_scr_act(ffi::lv_disp_get_default())) }
    }

    /// Above all screens.
    pub fn top_layer() -> Self {
        unsafe { Self(ffi::lv_disp_get_layer_top(ffi::lv_disp_get_default())) }
    }

    pub fn panel(self) -> Self {
        unsafe { Self(ffi::lv_obj_create(self.0)) }
    }

    pub fn image(self) -> Self {
        unsafe { Self(ffi::lv_img_create(self.0)) }
    }

    pub fn animation(self) -> Self {
        unsafe { Self(ffi::lv_gif_create(self.0)) }
    }

    pub fn label(self) -> Self {
        unsafe { Self(ffi::lv_label_create(self.0)) }
    }

    pub fn bar(self) -> Self {
        unsafe { Self(ffi::lv_bar_create(self.0)) }
    }

    pub fn exists(self) -> bool {
        !self.0.is_null()
    }

    pub fn show(self, visible: bool) {
        if !self.exists() {
        } else if visible {
            unsafe { ffi::lv_obj_clear_flag(self.0, ffi::LV_OBJ_FLAG_HIDDEN) };
        } else {
            unsafe { ffi::lv_obj_add_flag(self.0, ffi::LV_OBJ_FLAG_HIDDEN) };
        }
    }

    pub fn never_scroll(self) {
        if self.exists() {
            unsafe { ffi::lv_obj_clear_flag(self.0, ffi::LV_OBJ_FLAG_SCROLLABLE) };
        }
    }

    pub fn set_position(self, x: i32, y: i32) {
        if self.exists() {
            unsafe { ffi::lv_obj_set_pos(self.0, x as _, y as _) };
        }
    }

    pub fn set_size(self, width: i32, height: i32) {
        if self.exists() {
            unsafe { ffi::lv_obj_set_size(self.0, width as _, height as _) };
        }
    }

    /// In the middle of its parent, this far below the top.
    pub fn center_top(self, y: i32) {
        if self.exists() {
            unsafe { ffi::lv_obj_align(self.0, ffi::LV_ALIGN_TOP_MID as _, 0, y as _) };
        }
    }

    /// This far from the middle of its parent.
    pub fn center(self, x: i32, y: i32) {
        if self.exists() {
            unsafe { ffi::lv_obj_align(self.0, ffi::LV_ALIGN_CENTER as _, x as _, y as _) };
        }
    }

    /// With everything in it. Nobody may use it any more.
    pub fn delete(self) {
        if self.exists() {
            unsafe { ffi::lv_obj_del(self.0) };
        }
    }

    pub fn set_text(self, text: impl Text) {
        if self.exists() {
            text.with(|text| unsafe { ffi::lv_label_set_text(self.0, text) });
        }
    }

    /// A picture in a file, with LVGL's letter for the drive.
    pub fn set_image_file(self, file: &CStr) {
        if self.exists() {
            unsafe { ffi::lv_img_set_src(self.0, file.as_ptr().cast()) };
        }
    }

    /// LVGL keeps the reference.
    pub fn set_image(self, image: &'static ffi::lv_img_dsc_t) {
        if self.exists() {
            unsafe { ffi::lv_img_set_src(self.0, (&raw const *image).cast()) };
        }
    }

    /// Starts from the beginning.
    pub fn set_animation(self, file: &CStr) {
        if self.exists() {
            unsafe { ffi::lv_gif_set_src(self.0, file.as_ptr().cast()) };
        }
    }

    pub fn set_value(self, value: i32) {
        if self.exists() {
            unsafe { ffi::lv_bar_set_value(self.0, value, ffi::LV_ANIM_OFF) };
        }
    }

    pub fn set_text_color(self, color: ffi::lv_color_t) {
        if self.exists() {
            unsafe { ffi::lv_obj_set_style_text_color(self.0, color, MAIN) };
        }
    }

    pub fn set_font(self, font: &'static ffi::lv_font_t) {
        if self.exists() {
            unsafe { ffi::lv_obj_set_style_text_font(self.0, font, MAIN) };
        }
    }

    pub fn set_background(self, color: ffi::lv_color_t) {
        if self.exists() {
            unsafe { ffi::lv_obj_set_style_bg_color(self.0, color, MAIN) };
        }
    }

    /// 0: the background is not there. 255: nothing can be seen through it.
    pub fn set_background_opacity(self, opacity: u8) {
        if self.exists() {
            unsafe { ffi::lv_obj_set_style_bg_opa(self.0, opacity, MAIN) };
        }
    }

    pub fn set_corner_radius(self, radius: i32) {
        if self.exists() {
            unsafe { ffi::lv_obj_set_style_radius(self.0, radius as _, MAIN) };
        }
    }

    pub fn set_padding(self, padding: i32) {
        if self.exists() {
            unsafe {
                ffi::lv_obj_set_style_pad_left(self.0, padding as _, MAIN);
                ffi::lv_obj_set_style_pad_right(self.0, padding as _, MAIN);
                ffi::lv_obj_set_style_pad_top(self.0, padding as _, MAIN);
                ffi::lv_obj_set_style_pad_bottom(self.0, padding as _, MAIN);
            }
        }
    }

    pub fn set_border(self, width: i32, color: ffi::lv_color_t) {
        if self.exists() {
            unsafe {
                ffi::lv_obj_set_style_border_width(self.0, width as _, MAIN);
                ffi::lv_obj_set_style_border_color(self.0, color, MAIN);
            }
        }
    }

    /// The part of a bar that is filled. Its corners are square.
    pub fn set_filling(self, color: ffi::lv_color_t) {
        if self.exists() {
            unsafe {
                ffi::lv_obj_set_style_radius(self.0, 0, INDICATOR);
                ffi::lv_obj_set_style_bg_color(self.0, color, INDICATOR);
            }
        }
    }

    /// For a part or a state of it, or 0.
    pub fn add_style(self, style: &'static Style, part: Part) {
        if self.exists() {
            unsafe { ffi::lv_obj_add_style(self.0, style.as_ptr(), part) };
        }
    }

    #[allow(dead_code)] // Until the last page is Rust.
    pub fn remove_style(self, style: &'static Style, part: Part) {
        if self.exists() {
            unsafe { ffi::lv_obj_remove_style(self.0, style.as_ptr(), part) };
        }
    }
}

/// Wait for LVGL's mutex, but at most 100 ms. Returns whether this thread has it.
#[cfg(not(target_os = "macos"))]
fn lock_for_a_while() -> bool {
    // SAFETY: plain numbers, and the mutex lives as long as the app.
    unsafe {
        let mut until = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_REALTIME, &mut until);
        until.tv_nsec += 100_000_000;
        if until.tv_nsec >= 1_000_000_000 {
            until.tv_nsec -= 1_000_000_000;
            until.tv_sec += 1;
        }
        libc::pthread_mutex_timedlock(&raw mut ffi::lvgl_mutex, &until) == 0
    }
}

/// macOS cannot wait for a mutex for a limited time.
#[cfg(target_os = "macos")]
fn lock_for_a_while() -> bool {
    (0..100).any(|_| {
        // SAFETY: the mutex lives as long as the app.
        let locked = unsafe { libc::pthread_mutex_trylock(&raw mut ffi::lvgl_mutex) } == 0;
        if !locked {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        locked
    })
}
