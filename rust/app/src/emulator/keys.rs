//! The keyboard in place of the dial and the buttons.

use std::ffi::{c_int, c_void};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;

use crate::ffi;
use crate::start::global_sdl_mutex;
use crate::state::g_key;

/// In ms, as on the goggles.
const LONG_PRESS: u32 = 500;
const DOUBLE_CLICK: u32 = 250;

const SDL_INIT_VIDEO: u32 = 0x20;
const SDL_QUIT: u32 = 0x100;
const SDL_KEYDOWN: u32 = 0x300;
const SDL_KEYUP: u32 = 0x301;

/// `SDL_KeyboardEvent`, with the size of the union `SDL_Event`.
#[repr(C, align(8))]
struct Event {
    kind: u32,
    /// In ms.
    time: u32,
    window: u32,
    state: [u8; 4],
    scan_code: i32,
    /// A character, for the keys used here.
    key: i32,
    rest: [u8; 40],
}
const _: () = assert!(size_of::<Event>() == 64);

extern "C" {
    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_PollEvent(event: *mut Event) -> c_int;
    fn SDL_LockMutex(mutex: *mut c_void) -> c_int;
    fn SDL_UnlockMutex(mutex: *mut c_void) -> c_int;
    fn SDL_GetTicks() -> u32;
}

/// When something was pressed, and when a single click of the right button was
/// that may still become a double one.
struct Pressed {
    dial: Option<u32>,
    right: Option<u32>,
    click: Option<u32>,
}

static PRESSED: Mutex<Pressed> = Mutex::new(Pressed { dial: None, right: None, click: None });

fn next_event() -> Option<Event> {
    let mut event = Event { kind: 0, time: 0, window: 0, state: [0; 4], scan_code: 0, key: 0, rest: [0; 40] };
    // SAFETY: the event has room for all kinds. The mutex is there before this
    // runs, and the picture uses SDL under it too.
    let got = unsafe {
        let mutex = global_sdl_mutex.get();
        SDL_LockMutex(mutex);
        let got = SDL_PollEvent(&mut event);
        SDL_UnlockMutex(mutex);
        got
    };
    (got != 0).then_some(event)
}

fn right_click(click: ffi::right_button_t, key: u32) {
    // SAFETY: may be called from any thread.
    unsafe { ffi::rbtn_click(click) };
    g_key.store(key as i32, Relaxed);
}

/// Do what the keys say that were pressed since the last time. macOS and Windows
/// want this on the main thread.
pub fn pump() {
    let mut pressed = PRESSED.lock().unwrap();
    while let Some(event) = next_event() {
        let key = u8::try_from(event.key).unwrap_or(0);
        match (event.kind, key) {
            (SDL_QUIT, _) => std::process::exit(0),
            // They repeat while they are held.
            (SDL_KEYDOWN, b'd') => _ = pressed.dial.get_or_insert(event.time),
            (SDL_KEYDOWN, b'l') => _ = pressed.right.get_or_insert(event.time),
            (SDL_KEYUP, b's' | b'w' | b'd') => {
                let (act, key): (unsafe extern "C" fn(), _) = match key {
                    b's' => (ffi::roller_up, ffi::DIAL_KEY_UP),
                    b'w' => (ffi::roller_down, ffi::DIAL_KEY_DOWN),
                    _ => {
                        let start = pressed.dial.take().unwrap_or(0);
                        if event.time.wrapping_sub(start) > LONG_PRESS {
                            (ffi::btn_press, ffi::DIAL_KEY_PRESS)
                        } else {
                            (ffi::btn_click, ffi::DIAL_KEY_CLICK)
                        }
                    }
                };
                // SAFETY: may be called from any thread.
                unsafe { act() };
                g_key.store(key as i32, Relaxed);
            }
            (SDL_KEYUP, b'l') => {
                let start = pressed.right.take().unwrap_or(0);
                let first = pressed.click.take();
                if event.time.wrapping_sub(start) > LONG_PRESS {
                    right_click(ffi::RIGHT_LONG_PRESS, ffi::RIGHT_KEY_PRESS);
                } else if first.is_some_and(|first| event.time.wrapping_sub(first) <= DOUBLE_CLICK) {
                    right_click(ffi::RIGHT_DOUBLE_CLICK, ffi::RIGHT_KEY_CLICK);
                } else {
                    pressed.click = Some(event.time);
                }
            }
            _ => {}
        }
    }
    // SAFETY: sound at any time.
    let now = unsafe { SDL_GetTicks() };
    if pressed.click.is_some_and(|first| now.wrapping_sub(first) > DOUBLE_CLICK) {
        pressed.click = None;
        right_click(ffi::RIGHT_CLICK, ffi::RIGHT_KEY_CLICK);
    }
}

pub fn print_help() {
    println!(
        "
======================== HDZero Goggle emulator ========================
  keyboard  ->  goggle control
  ----------------------------------------------------------------------
  W ................. jog wheel up        move highlight up
  S ................. jog wheel down      move highlight down
  D ................. wheel press         tap = select / confirm
                      (centre button)     hold >= 0.5s = long press
  L ................. function button     tap = click,  hold >= 0.5s = long press
                      (right of goggle)   double-tap = recentre head tracker (video)
  close window ...... quit
  ----------------------------------------------------------------------
  in a menu:  wheel navigates, tap selects, long-press wheel = back/exit
  in video :  tap = OSD on/off, long-press = open menu, Fn = DVR toggle
========================================================================
"
    );
}

#[no_mangle]
extern "C" fn input_backend_init() {
    // SAFETY: called once, at the start.
    if unsafe { SDL_Init(SDL_INIT_VIDEO) } != 0 {
        crate::log::error!("cannot start SDL");
    }
}

#[no_mangle]
extern "C" fn input_backend_thread(_: *mut c_void) -> *mut c_void {
    if cfg!(any(target_os = "macos", windows)) {
        return std::ptr::null_mut(); // The main loop does it.
    }
    loop {
        pump();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
