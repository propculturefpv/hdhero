//! The window of the emulator, in place of the display and the video hardware.
//!
//! With the environment variable `HDZ_VIDEO`, it plays that file behind the OSD.
//! The app fills the part where video belongs with one shade of gray, which is
//! then transparent.

use std::ffi::{c_int, c_void, CStr, CString};
use std::ptr::{null, NonNull};
use std::sync::{Mutex, OnceLock};

use super::video;
use crate::ffi::{self, lv_color_t};
use crate::log::{error, info};
use crate::start::global_sdl_mutex;

const SDL_INIT_VIDEO: u32 = 0x20;
const SDL_WINDOWPOS_UNDEFINED: c_int = 0x1fff_0000;
const SDL_RENDERER_SOFTWARE: u32 = 1;
const SDL_PIXELFORMAT_ARGB8888: u32 = 0x1636_2004;
const SDL_PIXELFORMAT_RGB24: u32 = 0x1710_1803;
const SDL_TEXTUREACCESS_STREAMING: c_int = 1;
const SDL_BLENDMODE_BLEND: c_int = 1;

/// `SDL_Rect`
#[repr(C)]
struct Rect {
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}

extern "C" {
    fn SDL_WasInit(flags: u32) -> u32;
    fn SDL_InitSubSystem(flags: u32) -> c_int;
    fn SDL_LockMutex(mutex: *mut c_void) -> c_int;
    fn SDL_UnlockMutex(mutex: *mut c_void) -> c_int;
    fn SDL_CreateWindow(
        title: *const std::ffi::c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        flags: u32,
    ) -> *mut c_void;
    fn SDL_CreateRenderer(window: *mut c_void, index: c_int, flags: u32) -> *mut c_void;
    fn SDL_CreateTexture(renderer: *mut c_void, format: u32, access: c_int, w: c_int, h: c_int) -> *mut c_void;
    fn SDL_SetTextureBlendMode(texture: *mut c_void, mode: c_int) -> c_int;
    fn SDL_UpdateTexture(texture: *mut c_void, part: *const Rect, pixels: *const c_void, pitch: c_int) -> c_int;
    fn SDL_RenderClear(renderer: *mut c_void) -> c_int;
    fn SDL_RenderCopy(renderer: *mut c_void, texture: *mut c_void, from: *const Rect, to: *const Rect) -> c_int;
    fn SDL_RenderPresent(renderer: *mut c_void);
}

struct Window {
    renderer: *mut c_void,
    menu: Texture,
    /// Only with a video.
    video: Option<Mutex<Video>>,
    size: (i32, i32),
}

/// What is behind the OSD.
struct Video {
    texture: Texture,
    /// The newest picture, and the OSD with transparent parts.
    picture: Vec<u8>,
    osd: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Texture(NonNull<c_void>);

// SAFETY: `global_sdl_mutex` protects all of it.
unsafe impl Send for Window {}
unsafe impl Sync for Window {}
// SAFETY: as above.
unsafe impl Send for Texture {}

static WINDOW: OnceLock<Window> = OnceLock::new();

/// Runs with SDL's mutex, as the keyboard uses SDL too.
fn with_sdl<T>(run: impl FnOnce() -> T) -> T {
    // SAFETY: the mutex is there before the first window.
    unsafe { SDL_LockMutex(global_sdl_mutex.get()) };
    let result = run();
    // SAFETY: as above.
    unsafe { SDL_UnlockMutex(global_sdl_mutex.get()) };
    result
}

/// For pictures of `size`, of which it shows the part `visible`.
pub fn open(size: (i32, i32), visible: (i32, i32)) {
    // SAFETY, for all of this: SDL takes null pointers from itself.
    unsafe {
        if SDL_WasInit(SDL_INIT_VIDEO) == 0 {
            SDL_InitSubSystem(SDL_INIT_VIDEO);
        } else {
            info!("SDL already initialised.");
        }
    }
    let window = with_sdl(|| unsafe {
        let anywhere = SDL_WINDOWPOS_UNDEFINED;
        let window = SDL_CreateWindow(c"HDZero".as_ptr(), anywhere, anywhere, visible.0, visible.1, 0);
        let renderer = SDL_CreateRenderer(window, -1, SDL_RENDERER_SOFTWARE);
        let menu = Texture::new(renderer, SDL_PIXELFORMAT_ARGB8888, size)?;
        let video = std::env::var_os("HDZ_VIDEO").filter(|file| !file.is_empty()).and_then(|file| {
            let file = CString::new(file.into_encoded_bytes()).ok()?;
            let video = Video::new(renderer, menu, &file, size);
            let name = file.to_string_lossy();
            if video.is_some() {
                info!("HDZ_VIDEO: fake video feed active ({name}) at {}x{}", size.0, size.1);
            } else {
                error!("HDZ_VIDEO: failed to start fake video feed ({name}); running without it");
            }
            video.map(Mutex::new)
        });
        Some(Window { renderer, menu, video, size })
    });
    match window {
        Some(window) => _ = WINDOW.set(window),
        None => error!("cannot open a window"),
    }
}

impl Texture {
    /// # Safety
    /// `renderer` must be one, or null.
    unsafe fn new(renderer: *mut c_void, format: u32, size: (i32, i32)) -> Option<Self> {
        // SAFETY: promised by the caller.
        let texture = unsafe { SDL_CreateTexture(renderer, format, SDL_TEXTUREACCESS_STREAMING, size.0, size.1) };
        NonNull::new(texture).map(Self)
    }

    /// Replaces the top left part with a picture of this width.
    fn set<T>(self, picture: &[T], width: usize) {
        let pitch = width * if size_of::<T>() == 1 { 3 } else { size_of::<T>() };
        let height = size_of_val(picture) / pitch;
        let part = Rect { x: 0, y: 0, width: width as _, height: height as _ };
        // SAFETY: SDL reads this many rows. It cuts off what does not fit.
        unsafe { SDL_UpdateTexture(self.0.as_ptr(), &part, picture.as_ptr().cast(), pitch as _) };
    }
}

impl Video {
    /// # Safety
    /// `renderer` must be one, or null.
    unsafe fn new(renderer: *mut c_void, menu: Texture, file: &CStr, size: (i32, i32)) -> Option<Self> {
        // SAFETY: promised by the caller.
        let texture = unsafe { Texture::new(renderer, SDL_PIXELFORMAT_RGB24, size)? };
        if !video::start(file, size) {
            return None;
        }
        // SAFETY: the texture exists.
        unsafe { SDL_SetTextureBlendMode(menu.0.as_ptr(), SDL_BLENDMODE_BLEND) };
        Some(Self { texture, picture: Vec::new(), osd: Vec::new() })
    }
}

const OPAQUE: u32 = 0xff00_0000;

/// Transparent if it is the gray of the video, or very close to it.
fn cut_out_video(color: u32) -> u32 {
    let [blue, green, red, _] = color.to_le_bytes();
    let is_video = [red, green, blue].iter().all(|part| part.abs_diff(127) <= 4);
    color & !OPAQUE | if is_video { 0 } else { OPAQUE }
}

#[test]
fn only_the_gray_is_transparent() {
    let colors = [0xff7f_7f7f, 0xff7b_837f, 0xff7a_7f7f, 0xff7f_7f84, 0x0000_0000, 0xffff_ffff];
    let expected = [0x007f_7f7f, 0x007b_837f, 0xff7a_7f7f, 0xff7f_7f84, 0xff00_0000, 0xffff_ffff];
    assert_eq!(colors.map(cut_out_video), expected);
}

/// Show the `visible` part, which starts at `x` and `y`.
pub fn show(picture: &[lv_color_t], size: (usize, usize), (x, y): (i32, i32), visible: (usize, usize)) {
    let Some(window) = WINDOW.get() else { return };
    // The menu has no video. There, a gray like this is just a gray.
    // SAFETY: a plain number.
    let has_video = unsafe { (&raw const ffi::g_app_state).read_volatile() } == ffi::APP_STATE_VIDEO;
    if window.video.is_some() {
        video::pause(!has_video);
    }
    let from = Rect { x, y, width: visible.0 as _, height: visible.1 as _ };
    let to = Rect { x: 0, y: 0, ..from };
    with_sdl(|| {
        // SAFETY: any number is a color.
        let colors = picture.iter().map(|color| unsafe { color.full });
        // SAFETY: the renderer and the textures exist until the end.
        unsafe {
            match &window.video {
                Some(video) => {
                    let mut video = video.lock().unwrap();
                    let Video { texture, picture, osd } = &mut *video;
                    osd.clear();
                    if has_video {
                        if video::copy_picture(picture, window.size) {
                            texture.set(picture, window.size.0 as _);
                        }
                        osd.extend(colors.map(cut_out_video));
                        SDL_RenderClear(window.renderer);
                        SDL_RenderCopy(window.renderer, texture.0.as_ptr(), null(), null());
                    } else {
                        osd.extend(colors.map(|color| color | OPAQUE));
                    }
                    window.menu.set(osd, size.0);
                }
                None => window.menu.set(picture, size.0),
            }
            SDL_RenderCopy(window.renderer, window.menu.0.as_ptr(), &from, &to);
            SDL_RenderPresent(window.renderer);
        }
    });
}
