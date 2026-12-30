//! The logo while it moves: the goggles come in from the left with the ribbon
//! behind them, the name appears, a line is drawn under it, and a light goes over
//! the glass.
//!
//! LVGL draws the whole display each time, and would read a PNG file again for each
//! of these. So the parts are read once, and stay in memory until the end.

use std::ffi::{CStr, CString};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::ffi;
use crate::lvgl::{rgb, Object};

/// All of it, if there is time.
pub const LENGTH: Duration = Duration::from_millis(1250);
/// All of it, if a source is opened next: reading the fonts takes 650 ms.
pub const QUICK: Duration = Duration::from_millis(600);

/// Those of the goggles, in 720 lines two thirds of that. They are multiples of 3.
/// `render-parts.sh` in `utilities/splash` cuts the parts out of the logo.
const LOGO: (i32, i32) = (1100, 550);
const RIBBON: (i32, i32) = (99, 66);
const GOGGLES: (i32, i32) = (297, 33);
const NAME: (i32, i32) = (33, 330);
const LINE: (i32, i32) = (39, 519);
const LINE_SIZE: (i32, i32) = (954, 9);
/// From the middle of the display to that of the logo.
const UP: i32 = 70;

/// Where everything is. `x` is from its place, and the others are parts of a whole.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scene {
    goggles: f32,
    ribbon: f32,
    name: f32,
    line: f32,
    /// The light on the glass, from left to right. `None`: there is none.
    light: Option<f32>,
}

impl Scene {
    const START: Self = Self::at(0.0);

    /// `ms`: of `LENGTH`.
    const fn at(ms: f32) -> Self {
        const fn part(ms: f32, from: f32, to: f32) -> f32 {
            ((ms - from) / (to - from)).clamp(0.0, 1.0)
        }
        /// Fast at first, and then slower.
        const fn slow_down(part: f32) -> f32 {
            let left = 1.0 - part;
            1.0 - left * left * left
        }
        const AWAY: f32 = -1500.0;
        let goggles = AWAY * (1.0 - slow_down(part(ms, 0.0, 550.0)));
        // Its end is a little behind, but never so far that it comes off.
        let late = AWAY * (1.0 - slow_down(part(ms, 60.0, 650.0)));
        let ribbon = if late < goggles - 12.0 { goggles - 12.0 } else { late };
        let light = part(ms, 850.0, 1250.0);
        Self {
            goggles,
            ribbon,
            name: slow_down(part(ms, 400.0, 800.0)),
            line: slow_down(part(ms, 600.0, 950.0)),
            light: if light > 0.0 && light < 1.0 { Some(light) } else { None },
        }
    }
}

/// In memory, as LVGL draws it: blue, green, red and how much it covers.
struct Picture {
    pixels: Vec<u8>,
    size: (usize, usize),
    description: Box<ffi::lv_img_dsc_t>,
}

// SAFETY: the pointer in it is to its own pixels.
unsafe impl Send for Picture {}

impl Picture {
    fn read(file: &CStr) -> Option<Self> {
        const FORMAT: u32 = ffi::LV_IMG_CF_TRUE_COLOR_ALPHA;
        // SAFETY: LVGL is ready, and the caller has it to itself. It fills in the
        // description, whose pixels are there until it is closed.
        let (pixels, header) = unsafe {
            let mut open = ffi::lv_img_decoder_dsc_t::default();
            if ffi::lv_img_decoder_open(&mut open, file.as_ptr().cast(), rgb(0, 0, 0), 0) != ffi::LV_RES_OK as _ {
                return None;
            }
            let (header, data) = (open.header, open.img_data);
            let length = header.w() as usize * header.h() as usize * 4;
            let is_known = !data.is_null() && matches!(header.cf(), FORMAT | ffi::LV_IMG_CF_RAW_ALPHA);
            let pixels = is_known.then(|| std::slice::from_raw_parts(data, length).to_vec());
            ffi::lv_img_decoder_close(&mut open);
            (pixels?, header)
        };
        let mut description = Box::<ffi::lv_img_dsc_t>::default();
        description.header.set_w(header.w());
        description.header.set_h(header.h());
        description.header.set_cf(FORMAT);
        description.data_size = pixels.len() as _;
        description.data = pixels.as_ptr();
        Some(Self { pixels, size: (header.w() as _, header.h() as _), description })
    }

    fn show(&self, parent: Object) -> Object {
        let image = parent.image();
        // SAFETY: the description stays where it is, and `Moving` stays until its
        // objects are gone.
        image.set_image(unsafe { &*(&raw const *self.description) });
        image
    }
}

/// The light on the glass of the goggles.
struct Glass {
    /// Without light.
    clean: Vec<u8>,
    is_lit: bool,
}

impl Glass {
    fn put(&mut self, picture: &mut Picture, light: Option<f32>) {
        let (width, height) = picture.size;
        let half = width as f32 / 12.0;
        if self.is_lit {
            picture.pixels.copy_from_slice(&self.clean);
        }
        self.is_lit = light.is_some();
        let Some(light) = light else { return };
        for y in 0..height {
            // It leans, and comes from outside of the picture.
            let lean = (height as f32 / 2.0 - y as f32) * 0.5;
            let middle = light * (width as f32 + 4.0 * half) - 2.0 * half + lean;
            let from = (middle - half).max(0.0) as usize;
            let to = ((middle + half).max(0.0) as usize).min(width);
            for x in from..to {
                let pixel = &mut picture.pixels[(y * width + x) * 4..][..4];
                // The glass is dark, and all around it is amber.
                let glass = (0x70 - i32::from(pixel[2])).clamp(0, 0x40) as f32 / 64.0;
                let strength = 1.0 - (x as f32 - middle).abs() / half;
                let more = glass * strength.max(0.0) * 0.75;
                for color in &mut pixel[..3] {
                    *color += (f32::from(255 - *color) * more) as u8;
                }
            }
        }
    }
}

pub struct Moving {
    ribbon: (Picture, Object),
    goggles: (Picture, Object),
    glass: Glass,
    /// They cut off what is not there yet.
    name: (Picture, Object),
    line: Object,
    /// Of the logo.
    corner: (i32, i32),
    is_large: bool,
    /// With how long it may take.
    began: Option<(Instant, Duration)>,
    is_done: bool,
    pictures: u32,
}

impl Moving {
    /// `None` if the parts are not in the same folder as the logo: that is then
    /// another one, or the firmware has no parts.
    pub fn create(cover: Object, logo: &CStr, is_large: bool) -> Option<Self> {
        let read = |part: &str| {
            let file = logo.to_str().ok()?.replace("startup.png", part);
            Path::new(file.get(2..)?).exists().then_some(())?;
            Picture::read(&CString::new(file).ok()?)
        };
        let ribbon = read("startup-ribbon.png")?;
        let goggles = read("startup-goggles.png")?;
        let name = read("startup-name.png")?;
        let window = || {
            let window = cover.panel();
            window.never_scroll();
            window.set_border(0, rgb(0, 0, 0));
            window.set_corner_radius(0);
            window.set_padding(0);
            window
        };
        let (name_window, line) = (window(), window());
        name_window.set_background_opacity(0);
        name.show(name_window).set_position(0, 0);
        line.set_background(rgb(0xff, 0xb0, 0));
        line.set_background_opacity(255);
        let scale = |length: i32| if is_large { length } else { length * 2 / 3 };
        // SAFETY: LVGL has its display, and a null pointer means that one.
        let display = unsafe {
            let display = std::ptr::null_mut();
            (i32::from(ffi::lv_disp_get_hor_res(display)), i32::from(ffi::lv_disp_get_ver_res(display)))
        };
        let corner = ((display.0 - scale(LOGO.0)) / 2, (display.1 - scale(LOGO.1)) / 2 - scale(UP));
        let moving = Self {
            ribbon: {
                let object = ribbon.show(cover);
                (ribbon, object)
            },
            glass: Glass { clean: goggles.pixels.clone(), is_lit: false },
            goggles: {
                let object = goggles.show(cover);
                (goggles, object)
            },
            name: (name, name_window),
            line,
            corner,
            is_large,
            began: None,
            is_done: false,
            pictures: 0,
        };
        moving.place(&Scene::START);
        Some(moving)
    }

    pub fn is_moving(&self) -> bool {
        self.began.is_some() && !self.is_done
    }

    /// The next picture. The first call starts it, with the time that there is. The
    /// last one tells how many there were, and in what time.
    pub fn go_on(&mut self, time: impl FnOnce() -> Option<Duration>) -> Option<(u32, Duration)> {
        if self.is_done {
            return None;
        }
        let (began, length) = *self.began.get_or_insert_with(|| (Instant::now(), time().unwrap_or_default()));
        let elapsed = began.elapsed();
        self.show_at(elapsed, length)
    }

    /// The whole logo at once. `None`: it is there already.
    pub fn finish(&mut self) -> Option<(u32, Duration)> {
        if self.is_done {
            return None;
        }
        let elapsed = self.began.map_or(Duration::ZERO, |(began, _)| began.elapsed());
        self.show_at(elapsed, Duration::ZERO)
    }

    fn show_at(&mut self, elapsed: Duration, length: Duration) -> Option<(u32, Duration)> {
        self.is_done = elapsed >= length;
        let part = if self.is_done { 1.0 } else { elapsed.as_secs_f32() / length.as_secs_f32() };
        let scene = Scene::at(part * LENGTH.as_millis() as f32);
        self.pictures += 1;
        self.place(&scene);
        let was_lit = self.glass.is_lit;
        self.glass.put(&mut self.goggles.0, scene.light);
        if was_lit || self.glass.is_lit {
            self.goggles.1.repaint();
        }
        self.is_done.then_some((self.pictures, elapsed))
    }

    fn place(&self, scene: &Scene) {
        let scale = |length: i32| if self.is_large { length } else { length * 2 / 3 };
        let at = |object: Object, (x, y): (i32, i32), moved: f32| {
            object.set_position(self.corner.0 + scale(x) + scale(moved as i32), self.corner.1 + scale(y));
        };
        at(self.ribbon.1, RIBBON, scene.ribbon);
        at(self.goggles.1, GOGGLES, scene.goggles);
        at(self.name.1, NAME, 0.0);
        at(self.line, LINE, 0.0);
        let (width, height) = self.name.0.size;
        let visible = |object: Object, width: i32, height: i32| {
            object.show(width > 0);
            object.set_size(width.max(1), height);
        };
        visible(self.name.1, (width as f32 * scene.name) as i32, height as i32);
        visible(self.line, (scale(LINE_SIZE.0) as f32 * scene.line) as i32, scale(LINE_SIZE.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begins_with_nothing_and_ends_with_the_logo() {
        let start = Scene::at(0.0);
        assert!(start.goggles < -1300.0 && start.ribbon < -1300.0, "out of the display");
        assert_eq!((start.name, start.line, start.light), (0.0, 0.0, None));
        let end = Scene { goggles: 0.0, ribbon: 0.0, name: 1.0, line: 1.0, light: None };
        assert_eq!(Scene::at(LENGTH.as_millis() as f32), end);
    }

    #[test]
    fn only_goes_forward_and_the_ribbon_stays_on() {
        let mut before = Scene::START;
        for ms in 1..=1250 {
            let now = Scene::at(ms as f32);
            assert!(now.goggles >= before.goggles && now.ribbon >= before.ribbon, "at {ms}");
            assert!(now.name >= before.name && now.line >= before.line, "at {ms}");
            assert!((-12.01..=0.0).contains(&(now.ribbon - now.goggles)), "at {ms}: {now:?}");
            before = now;
        }
    }

    #[test]
    fn the_light_is_only_on_the_glass_and_goes_away() {
        // Glass, amber and what is outside, in turns.
        let clean: Vec<u8> =
            (0..60 * 10).flat_map(|i| [[20, 10, 10, 255], [0, 0xb0, 0xff, 255], [0; 4]][i % 3]).collect();
        let mut picture = Picture { pixels: clean.clone(), size: (60, 10), description: Box::default() };
        let mut glass = Glass { clean: clean.clone(), is_lit: false };
        glass.put(&mut picture, Some(0.5));
        let lit = |kind: usize| {
            (0..600).filter(|i| i % 3 == kind && picture.pixels[i * 4..][..4] != clean[i * 4..][..4]).count()
        };
        assert!(lit(0) > 10);
        assert_eq!(lit(1), 0);
        // Nothing covers the video there, whatever its color.
        assert!((0..600).filter(|i| i % 3 == 2).all(|i| picture.pixels[i * 4 + 3] == 0));
        glass.put(&mut picture, None);
        assert_eq!(picture.pixels, clean);
    }
}
