//! The speed of the fans, set by the pilot or by the temperatures.

use std::sync::Mutex;

use super::app::{self, save_setting, setting};
use super::look;
use super::menu::Page;
use super::widgets::{self, Choice, Rows, Slider};
use crate::ffi::{self, fan_speed, g_temperature};
use crate::language::tr;
use crate::log::info;
use crate::lvgl::{Grid, Object, LAST};
use crate::shared::Shared;

/// The menu of the BoxPro has no side fans, and the automatic control has the
/// top fan too. On the others that fan is always the pilot's.
const IS_BOXPRO: bool = cfg!(feature = "boxpro");

const AUTO_ROW: usize = 0;
const TOP_ROW: usize = 1;
const SIDE_ROW: usize = 2;
const BACK_ROW: usize = if IS_BOXPRO { 2 } else { 3 };

pub static PAGE: Page = Page { leave, turn, click, ..Page::new("Fans", &ROWS, create) };
static ROWS: Rows = Rows::new(BACK_ROW as i32 + 1);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 106, 92, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 40, 40, 40, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 160, 140, 160, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 60, 60, LAST] }
};

const TOP_RANGE: (i32, i32) = (ffi::MIN_FAN_TOP as i32, ffi::MAX_FAN_TOP as i32);
const SIDE_RANGE: (i32, i32) = (ffi::MIN_FAN_SIDE as i32, ffi::MAX_FAN_SIDE as i32);

static AUTO: Choice = Choice::new();
static TOP: Slider = Slider::new();
static SIDE: Slider = Slider::new();
/// What the dial changes.
static ACTIVE: Shared<Option<Fans>> = Shared::new(None);

#[derive(Clone, Copy, PartialEq)]
enum Fans {
    Top,
    Side,
}

impl Fans {
    fn slider(self) -> &'static Slider {
        match self {
            Self::Top => &TOP,
            Self::Side => &SIDE,
        }
    }

    fn change(self, step: i32) {
        // Otherwise the automatic control would change it back.
        if (IS_BOXPRO || self == Self::Side) && setting!(fans.auto_mode) {
            save_setting!(fans.auto_mode as c"auto" = false);
            AUTO.select(1);
            update_rows();
        }
        let (least, most) = if self == Self::Top { TOP_RANGE } else { SIDE_RANGE };
        let speed = (self.slider().value() + step).clamp(least, most);
        self.slider().set(speed);
        if self == Self::Top {
            set_speed(Fan::Top, speed as u8);
            save_setting!(fans.top_speed = speed as _);
        } else {
            save_setting!(fans.left_speed = speed as _);
            save_setting!(fans.right_speed = speed as _);
        }
    }
}

/// Only what the automatic control leaves to the pilot can be selected.
fn update_rows() {
    let (last, row) = if IS_BOXPRO { (&TOP, TOP_ROW) } else { (&SIDE, SIDE_ROW) };
    let is_manual = AUTO.selected() != 0;
    last.enable(is_manual);
    ROWS.allow(row, is_manual);
}

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("Fans"));
    let content = widgets::content(section, &GRID, &ROWS);

    AUTO.create(content, tr("Auto Control"), &[tr("On"), tr("Off")], AUTO_ROW as _);
    // Above the sliders.
    AUTO.move_to_column(3, AUTO_ROW as _);
    AUTO.select(i32::from(!setting!(fans.auto_mode)));

    TOP.create(content, tr("Top Fan"), TOP_RANGE.1, 0, TOP_ROW as _);
    TOP.set_range(TOP_RANGE.0, TOP_RANGE.1);
    TOP.set(setting!(fans.top_speed).into());
    if !IS_BOXPRO {
        SIDE.create(content, tr("Side Fans"), SIDE_RANGE.1, 0, SIDE_ROW as _);
        SIDE.set_range(SIDE_RANGE.0, SIDE_RANGE.1);
        SIDE.set(setting!(fans.left_speed).into());
    }
    widgets::back(content, BACK_ROW);
    update_rows();
    page
}

fn leave() {
    if let Some(fans) = ACTIVE.get() {
        app::select_row();
        fans.slider().set_active(false);
        ACTIVE.set(None);
    }
}

fn turn(key: u8) {
    if let Some(fans) = ACTIVE.get().filter(|_| app::is_changing_value() && app::step(key) != 0) {
        fans.change(app::step(key));
    }
}

fn click(row: usize) {
    let fans = match row {
        AUTO_ROW => {
            save_setting!(fans.auto_mode as c"auto" = AUTO.select_next() == 0);
            update_rows();
            return;
        }
        BACK_ROW => return,
        TOP_ROW => Fans::Top,
        _ => Fans::Side,
    };
    if app::is_changing_value() {
        leave();
    } else {
        ACTIVE.set(Some(fans));
        app::change_value();
        fans.slider().set_active(true);
    }
}

/// For a button: one step faster, and after the fastest the slowest.
#[no_mangle]
extern "C" fn step_topfan() {
    if IS_BOXPRO && setting!(fans.auto_mode) {
        save_setting!(fans.auto_mode as c"auto" = false);
        AUTO.select(1);
        update_rows();
    }
    // SAFETY: a plain number.
    let speed = i32::from(unsafe { fan_speed.top });
    let speed = if speed == TOP_RANGE.1 { TOP_RANGE.0 } else { speed + 1 };
    set_speed(Fan::Top, speed as u8);
    save_setting!(fans.top_speed = speed as _);
    TOP.set(speed);
}

/// For the dial during video.
#[no_mangle]
extern "C" fn change_topfan(key: u8) {
    if app::step(key) != 0 {
        // Here, up is faster.
        Fans::Top.change(-app::step(key));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fan {
    Top,
    Left,
    Right,
}

const ALL: [Fan; 3] = [Fan::Top, Fan::Left, Fan::Right];

impl Fan {
    fn name(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    /// The slowest and the fastest speed.
    fn range(self) -> (u8, u8) {
        let (least, most) = if self == Self::Top { TOP_RANGE } else { SIDE_RANGE };
        (least as u8, most as u8)
    }
}

fn set_speed(fan: Fan, speed: u8) {
    // SAFETY: a plain number for the driver.
    unsafe {
        match fan {
            Fan::Top => ffi::fans_top_setspeed(speed),
            Fan::Left => ffi::fans_left_setspeed(speed),
            Fan::Right => ffi::fans_right_setspeed(speed),
        }
    }
}

/// A fan that follows its temperature.
#[derive(Clone, Copy)]
struct Follower {
    speed: u8,
    /// How long ago the speed changed. The temperature needs some time.
    waited: Option<u32>,
}

impl Follower {
    const NEW: Self = Self { speed: 2, waited: None };

    fn follow(&mut self, fan: Fan, temperature: i32) {
        if let Some(waited) = &mut self.waited {
            *waited += 1;
            if *waited == ffi::RESPEED_WAIT_TIME {
                self.waited = None;
            }
            return;
        }
        let (least, most) = fan.range();
        if temperature > ffi::FAN_TEMPERATURE_THR_H as i32 && self.speed != most {
            self.speed += 1;
        } else if temperature < ffi::FAN_TEMPERATURE_THR_L as i32 && self.speed != least {
            self.speed -= 1;
        } else {
            return;
        }
        self.waited = Some(0);
        info!("{} Fan speed: {} (T={temperature})", fan.name(), self.speed);
        set_speed(fan, self.speed);
    }
}

struct Control {
    was_auto: bool,
    /// In the order of `Fan`, as all of these.
    followers: [Follower; 3],
    /// The speeds that the pilot wants and that are set already.
    manual: [u8; 3],
    /// A fan that runs at full speed because it is too hot, and its speed before.
    rescues: [Option<u8>; 3],
}

static CONTROL: Mutex<Control> =
    Mutex::new(Control { was_auto: false, followers: [Follower::NEW; 3], manual: [0; 3], rescues: [None; 3] });

impl Control {
    fn start(&mut self) {
        self.followers = [Follower::NEW; 3];
        if IS_BOXPRO {
            set_speed(Fan::Top, Follower::NEW.speed);
        }
        set_speed(Fan::Left, Follower::NEW.speed);
        set_speed(Fan::Right, Follower::NEW.speed);
    }

    fn follow(&mut self, fan: Fan, temperature: i32) {
        self.followers[fan as usize].follow(fan, temperature);
    }

    /// Set what the pilot wants, if it is not set yet.
    fn set_manual(&mut self, fan: Fan, speed: u8) {
        if self.manual[fan as usize] != speed {
            set_speed(fan, speed);
            self.manual[fan as usize] = speed;
        }
    }

    /// Returns whether a fan is at full speed because of the heat.
    fn rescue(&mut self, temperatures: [i32; 3]) -> bool {
        const SIDE: (u32, u32) = (ffi::SIDE_TEMPERATURE_RISKH, ffi::FAN_TEMPERATURE_THR_L);
        const TOP: (u32, u32) = (ffi::TOP_TEMPERATURE_RISKH, ffi::TOP_TEMPERATURE_NORM);

        let limits = |fan| if fan == Fan::Top { TOP } else { SIDE };
        for fan in [Fan::Right, Fan::Left, Fan::Top] {
            let temperature = temperatures[fan as usize];
            let (hot, cool) = limits(fan);
            let rescue = &mut self.rescues[fan as usize];
            match *rescue {
                None if temperature > hot as i32 => {
                    // SAFETY: plain numbers.
                    let speed = unsafe { fan_speed };
                    *rescue = Some([speed.top, speed.left, speed.right][fan as usize]);
                    set_speed(fan, fan.range().1);
                    info!("{} fan: rescue ON.", fan.name());
                }
                Some(before) if temperature < cool as i32 => {
                    set_speed(fan, before);
                    *rescue = None;
                    info!("{} fan: rescue OFF.", fan.name());
                }
                _ => {}
            }
        }
        let is_rescuing = self.rescues.iter().any(Option::is_some);
        // SAFETY: plain values that only this thread sets.
        unsafe {
            g_temperature.is_rescuing = is_rescuing.into();
            g_temperature.is_overheat = ALL.iter().all(|&fan| temperatures[fan as usize] > limits(fan).0 as i32).into();
        }
        is_rescuing
    }
}

/// One thread calls it again and again. It does not need LVGL's mutex.
#[no_mangle]
extern "C" fn fans_auto_ctrl() {
    // SAFETY: plain numbers.
    let measured = unsafe { g_temperature };
    let (top, left, right) = (measured.top, measured.left, measured.right);
    let mut control = CONTROL.lock().unwrap();
    if control.rescue([top, left, right]) {
        return;
    }

    let is_auto = setting!(fans.auto_mode);
    let was_auto = std::mem::replace(&mut control.was_auto, is_auto);
    if is_auto {
        if !was_auto {
            control.start();
        }
        if IS_BOXPRO {
            control.follow(Fan::Top, top);
        }
        control.follow(Fan::Right, right);
        if !IS_BOXPRO && !was_auto {
            // Each side fan starts the control. For the right one it is too early
            // to follow anything anyway.
            control.start();
        }
        control.follow(Fan::Left, left);
    } else {
        if was_auto {
            // They are not at any speed that the pilot chose.
            control.manual = [0xff; 3];
        }
        control.set_manual(Fan::Right, setting!(fans.right_speed));
        control.set_manual(Fan::Left, setting!(fans.left_speed));
    }
    if !IS_BOXPRO || !is_auto {
        control.set_manual(Fan::Top, setting!(fans.top_speed));
    }
}
