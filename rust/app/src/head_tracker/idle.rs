//! Turns the display off while nobody uses the goggles, to save the panels.

use crate::ffi::{DISPLAY_SLEEP_WARN_S, MOTION_DUR_1MINUTE};

const MINUTE: u32 = MOTION_DUR_1MINUTE;
/// The setting for a display that never goes off.
pub const NEVER: u8 = 4;

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    On,
    Dim,
    Off,
}

/// What to do with the display.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Dim,
    TurnOff,
    /// Back to normal, from dim.
    Brighten,
    /// Back to normal, from off.
    TurnOn,
}

pub struct Idle {
    state: State,
    seconds: u32,
    /// From the warning until the display is off.
    warning: bool,
}

impl Idle {
    pub const fn new() -> Self {
        Self { state: State::On, seconds: 0, warning: false }
    }

    pub fn warning(&self) -> bool {
        self.warning
    }

    /// Call this once a second. `setting` is `image.auto_off`: 1, 3, 5 or 7
    /// minutes, or never.
    pub fn tick(&mut self, moving: bool, live_video: bool, setting: u8) -> Option<Action> {
        let keep_on = live_video || setting == NEVER;
        self.seconds += 1;
        if keep_on || moving {
            // A bump is not enough to turn it on, but a picture is.
            if self.state == State::Off && !keep_on && self.seconds < 2 {
                return None;
            }
            let before = std::mem::replace(self, Self::new());
            return match before.state {
                State::On => None,
                State::Dim => Some(Action::Brighten),
                State::Off => Some(Action::TurnOn),
            };
        }
        let dim_after = MINUTE * (u32::from(setting) * 2 + 1);
        match self.state {
            State::On => {
                if self.seconds == dim_after - DISPLAY_SLEEP_WARN_S {
                    self.warning = true;
                }
                if self.seconds > dim_after {
                    (self.state, self.seconds) = (State::Dim, 0);
                    return Some(Action::Dim);
                }
            }
            State::Dim if self.seconds == MINUTE => {
                *self = Self { state: State::Off, ..Self::new() };
                return Some(Action::TurnOff);
            }
            State::Dim => {}
            State::Off => self.seconds = 0,
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The display as the pilot sees it.
    struct Display {
        idle: Idle,
        on: bool,
        dim: bool,
    }

    impl Display {
        fn tick(&mut self, moving: bool, live_video: bool, setting: u8) {
            match self.idle.tick(moving, live_video, setting) {
                Some(Action::Dim) => {
                    assert!(self.on && !self.dim);
                    self.dim = true;
                }
                Some(Action::TurnOff) => {
                    assert!(self.on && self.dim);
                    self.on = false;
                }
                Some(Action::Brighten) => {
                    assert!(self.on && self.dim);
                    self.dim = false;
                }
                Some(Action::TurnOn) => {
                    assert!(!self.on && self.dim);
                    (self.on, self.dim) = (true, false);
                }
                None => {}
            }
        }

        fn still(&mut self, seconds: u32) {
            (0..seconds).for_each(|_| self.tick(false, false, 0));
        }

        fn watch(&mut self) {
            for _ in 0..3 * MINUTE {
                self.tick(false, true, 0);
                assert!(self.on && !self.dim);
            }
        }
    }

    const NEW: Display = Display { idle: Idle::new(), on: true, dim: false };

    #[test]
    fn video_keeps_it_on_and_brings_it_back() {
        let mut display = NEW;
        display.watch();
        // A short loss must not count toward the next one.
        display.still(MINUTE);
        display.watch();
        display.still(MINUTE);
        assert!(!display.dim);
        display.still(1);
        assert!(display.dim && display.on);
        display.watch();
        display.still(2 * MINUTE + 1);
        assert!(!display.on);
        display.watch();
    }

    #[test]
    fn only_a_real_movement_brings_it_back() {
        let mut display = NEW;
        display.still(2 * MINUTE + 1);
        assert!(!display.on);
        display.tick(true, false, 0);
        assert!(!display.on);
        display.tick(true, false, 0);
        assert!(display.on && !display.dim);

        // One bump, and nothing for a while, is still only one.
        display.still(2 * MINUTE + 1);
        for _ in 0..10 {
            display.tick(true, false, 0);
            assert!(!display.on);
            display.still(1);
        }
    }

    #[test]
    fn there_is_a_warning_and_time_to_react() {
        let mut display = NEW;
        display.still(MINUTE - DISPLAY_SLEEP_WARN_S - 1);
        assert!(!display.idle.warning());
        display.still(1);
        assert!(display.idle.warning() && !display.dim);
        display.tick(true, false, 0);
        assert!(!display.idle.warning());
        // It stays while the display is dim, and ends with it.
        display.still(MINUTE + 1);
        assert!(display.idle.warning() && display.dim);
        display.still(MINUTE);
        assert!(!display.idle.warning() && !display.on);
    }

    #[test]
    fn never_means_never() {
        let mut display = NEW;
        for _ in 0..20 * MINUTE {
            display.tick(false, false, NEVER);
            assert!(display.on && !display.dim && !display.idle.warning());
        }
    }
}
