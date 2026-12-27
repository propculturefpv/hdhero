//! Follows the pilot's head: for the head tracker, for the alarm when the head
//! drops, and to notice when nobody wears the goggles.

mod fusion;
mod idle;

use std::ffi::{c_char, c_int};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::driver::{beep, hardware, screen};
use crate::ffi::{self, bmi2_sens_axes_data, g_setting};
use crate::log::info;
use crate::settings;
use crate::shared::Shared;
use crate::sleep::isSleeping;
use crate::state::g_key;
use crate::util::math::{normalize, turn};
use fusion::{Fusion, RATE_HZ};
use idle::{Action, Idle};

/// How the chip sits in the goggles: turns around X, then Y, then Z, in degrees.
/// The 23 degrees are the tilt of the visor. The values for the BoxPro were found
/// by trying. Do not change them without goggles.
const MOUNTING: [f64; 3] = if cfg!(feature = "boxpro") { [-30.0, -90.0, -67.0] } else { [0.0, -90.0, -90.0 + 23.0] };

/// The setting `alarm_angle` holds an angle once the pilot has set one. The
/// default, 1300, is none.
const ANGLES: std::ops::RangeInclusive<i32> = -180..=180;

/// Raw values, 1000 degrees per second and 2 g are 32768.
#[derive(Clone, Copy, Default)]
struct Sample {
    turn: [i16; 3],
    acceleration: [i16; 3],
}

fn degrees_per_second(value: f32) -> f32 {
    1000.0 / 32768.0 * value
}

/// The gyroscope reads a little more or less than zero while nothing turns.
/// Without a compass, the heading would drift away with that.
struct Zero {
    /// From the calibration, in whole steps.
    calibrated: [i32; 3],
    /// What is left. Followed all the time while the goggles lie still, but not
    /// while they move.
    rest: [f32; 3],
    still: u32,
}

impl Zero {
    const STILL_DEGREES_PER_SECOND: f32 = 1.5;
    const STILL_FOR: u32 = RATE_HZ / 2;
    const FOLLOW: f32 = 1.0 / (20 * RATE_HZ) as f32;

    fn correct(&self, turn: [i16; 3]) -> [f32; 3] {
        std::array::from_fn(|axis| f32::from(turn[axis]) - self.calibrated[axis] as f32 - self.rest[axis])
    }

    fn follow(&mut self, turn: [i16; 3]) {
        let turn = self.correct(turn);
        if !turn.iter().all(|&axis| degrees_per_second(axis).abs() < Self::STILL_DEGREES_PER_SECOND) {
            self.still = 0;
        } else if self.still < Self::STILL_FOR {
            self.still += 1;
        } else {
            for (rest, turn) in self.rest.iter_mut().zip(turn) {
                *rest += Self::FOLLOW * turn;
            }
        }
    }
}

/// Averages 256 samples while the goggles lie still.
#[derive(Default)]
struct Calibration {
    count: i32,
    turn: [i32; 3],
    acceleration: [i32; 3],
}

impl Calibration {
    const COUNT: i32 = 1 << ffi::CALIBRATION_BCNT;

    /// The average turn and acceleration, once there are enough.
    fn add(&mut self, sample: &Sample) -> Option<([i32; 3], [i32; 3])> {
        self.count += 1;
        for axis in 0..3 {
            self.turn[axis] += i32::from(sample.turn[axis]);
            self.acceleration[axis] += i32::from(sample.acceleration[axis]);
        }
        let average = |sums: [i32; 3]| sums.map(|sum| sum >> ffi::CALIBRATION_BCNT);
        (self.count == Self::COUNT).then(|| (average(self.turn), average(self.acceleration)))
    }
}

struct Tracker {
    enabled: bool,
    fusion: Fusion,
    zero: Zero,
    calibration: Option<Calibration>,
    /// The result of the last calibration, for whoever waits for it.
    calibrated: Option<([i32; 3], [i32; 3])>,
    /// Pan, tilt and roll in degrees, from the center that the pilot has set.
    angles: [f32; 3],
    center: [f32; 3],
    /// Pulse width for each degree.
    factor: f32,
    /// How many samples there were, until the first center is set.
    settled: Option<u32>,
}

const PAN: usize = 0;
const TILT: usize = 1;
const ROLL: usize = 2;

/// Which of the three angles each channel shows, and its direction.
const CHANNELS: [(usize, f32); 3] = if cfg!(feature = "boxpro") {
    [(PAN, -1.0), (ROLL, -1.0), (TILT, -1.0)]
} else {
    [(PAN, -1.0), (TILT, 1.0), (ROLL, -1.0)]
};

/// The filter takes about this long to find out which way is down.
const SETTLE: u32 = 20 * RATE_HZ;

impl Tracker {
    const fn new() -> Self {
        Self {
            enabled: false,
            fusion: Fusion::new(),
            zero: Zero { calibrated: [0; 3], rest: [0.0; 3], still: 0 },
            calibration: None,
            calibrated: None,
            angles: [0.0; 3],
            center: [0.0; 3],
            factor: 0.0,
            settled: Some(0),
        }
    }

    fn set_max_angle(&mut self, angle: i32) {
        self.factor = (1000.0 / f64::from(angle)) as f32;
    }

    fn set_center(&mut self) {
        for (center, angle) in self.center.iter_mut().zip(self.angles) {
            *center += angle;
        }
    }

    /// The pulse widths of the three channels, 1000 to 2000, if they are new.
    fn add(&mut self, sample: &Sample) -> Option<[i16; 3]> {
        if let Some(calibration) = &mut self.calibration {
            if let Some(result) = calibration.add(sample) {
                self.calibration = None;
                self.calibrated = Some(result);
                self.zero = Zero { calibrated: result.0, rest: [0.0; 3], still: 0 };
            }
            return None;
        }
        if !self.enabled {
            return None;
        }
        self.zero.follow(sample.turn);

        let mounting = MOUNTING.map(|angle| (angle * ffi::DEG_TO_RAD) as f32);
        let rate = turn(self.zero.correct(sample.turn).map(degrees_per_second), mounting);
        let rate = rate.map(|axis| (f64::from(axis) * ffi::DEG_TO_RAD) as f32);
        let down = turn(sample.acceleration.map(|axis| f32::from(axis) / 16384.0), mounting);
        self.fusion.update(rate, down);

        let angles = self.fusion.angles();
        let now = [angles.yaw, angles.pitch, angles.roll];
        self.angles = std::array::from_fn(|axis| now[axis] - self.center[axis]);

        // The goggles are worn far from the filter's own center, on the BoxPro by
        // 80 degrees. Without this, all channels would start at their end.
        if let Some(count) = &mut self.settled {
            *count += 1;
            if *count == SETTLE {
                self.settled = None;
                self.set_center();
            }
        }
        Some(CHANNELS.map(|(axis, direction)| {
            let offset = normalize(self.angles[axis], -180.0, 180.0) * direction * self.factor + 0.5;
            (offset.clamp(-500.0, 500.0) + 1500.0) as i16
        }))
    }
}

static TRACKER: Mutex<Tracker> = Mutex::new(Tracker::new());
/// What the head tracker page shows.
static PULSES: Shared<[i16; 3]> = Shared::new([0; 3]);

/// Pulse widths as the numbers that a CRSF transmitter wants, 191 to 1792.
fn crsf(pulse: i16) -> u16 {
    ((f64::from(pulse) - 1000.0) * (1792.0 - 191.0) / 1000.0 + 191.0 + 0.5) as u16
}

fn send(pulses: [i16; 3]) {
    PULSES.set(pulses);
    let [a, b, c] = pulses.map(|pulse| pulse as u16);
    hardware::Set_HT_dat(a, b, c);
    // SAFETY: made for being called from here.
    unsafe {
        if ffi::elrs_headtracking_enabled() {
            let [a, b, c] = pulses.map(crsf);
            ffi::msp_ht_update(a, b, c);
        }
    }
}

fn read_sensor() -> Sample {
    if cfg!(feature = "emulator") {
        return Sample::default();
    }
    let zero = bmi2_sens_axes_data { x: 0, y: 0, z: 0, virt_sens_time: 0 };
    let mut data = ffi::bmi2_sens_data { acc: zero, gyr: zero, aux_data: [0; 8], sens_time: 0 };
    // SAFETY: only this thread reads the sensor. This waits for new data.
    unsafe { ffi::get_bmi270(&mut data) };
    let axes = |axes: bmi2_sens_axes_data| [axes.x, axes.y, axes.z];
    Sample { turn: axes(data.gyr), acceleration: axes(data.acc) }
}

/// Whether the goggles moved, or a key was pressed. Compared once a second.
#[derive(Default)]
struct Motion {
    count: u32,
    last: [i16; 3],
}

static MOVING: AtomicBool = AtomicBool::new(true);
static CHECK_IDLE: AtomicBool = AtomicBool::new(false);

impl Motion {
    fn add(&mut self, turn: [i16; 3]) {
        self.count += 1;
        if self.count < RATE_HZ {
            return;
        }
        self.count = 0;
        let difference = |axis: usize| i32::from(turn[axis].wrapping_sub(self.last[axis]));
        let sum: u32 = [0, 1, 2].map(|axis| difference(axis).unsigned_abs().pow(2)).iter().sum();
        self.last = turn;
        let key = g_key.swap(0, Relaxed) > 0;
        MOVING.store(sum > ffi::MOTION_GYRO_THR || key, Relaxed);
        CHECK_IDLE.store(true, Relaxed);
    }
}

fn follow_head() {
    const PERIOD: Duration = Duration::from_millis(1000 / RATE_HZ as u64);
    let mut motion = Motion::default();
    let mut next = Instant::now() + Duration::from_secs(1);
    loop {
        let now = Instant::now();
        std::thread::sleep(next.saturating_duration_since(now));
        // After a delay, go on from there. Do not hurry to catch up.
        next = next.max(now) + PERIOD;
        let sample = read_sensor();
        motion.add(sample.turn);
        let pulses = TRACKER.lock().unwrap().add(&sample);
        if let Some(pulses) = pulses {
            send(pulses);
        }
    }
}

#[no_mangle]
extern "C" fn ht_init() {
    // SAFETY: plain numbers.
    let ht = unsafe { g_setting.ht };
    let mut tracker = TRACKER.lock().unwrap();
    tracker.set_max_angle(ht.max_angle);
    tracker.zero.calibrated = [ht.gyr_x, ht.gyr_y, ht.gyr_z];
    std::thread::spawn(follow_head);
}

fn enable(on: bool) {
    TRACKER.lock().unwrap().enabled = on;
    const FRAME_PERIOD: u8 = 10;
    const SYNC_LENGTH: u8 = 200;
    hardware::Set_HT_status(on.into(), FRAME_PERIOD, SYNC_LENGTH);
}

#[no_mangle]
extern "C" fn ht_enable() {
    enable(true);
}

#[no_mangle]
extern "C" fn ht_disable() {
    enable(false);
}

#[no_mangle]
extern "C" fn ht_set_maxangle(angle: c_int) {
    TRACKER.lock().unwrap().set_max_angle(angle);
}

#[no_mangle]
pub extern "C" fn ht_set_center_position() {
    TRACKER.lock().unwrap().set_center();
}

/// Takes 2.6 seconds, in which the goggles have to lie still.
#[no_mangle]
extern "C" fn ht_calibrate() {
    info!("head tracker: calibrating");
    {
        let mut tracker = TRACKER.lock().unwrap();
        tracker.calibrated = None;
        tracker.calibration = Some(Calibration::default());
    }
    let (turn, acceleration) = loop {
        std::thread::sleep(Duration::from_millis(100));
        if let Some(result) = TRACKER.lock().unwrap().calibrated.take() {
            break result;
        }
    };
    for (keys, values) in [([c"acc_x", c"acc_y", c"acc_z"], acceleration), ([c"gyr_x", c"gyr_y", c"gyr_z"], turn)] {
        for (key, value) in keys.into_iter().zip(values) {
            settings::save(c"ht", key, value);
        }
    }
    info!("head tracker: calibrated, turn {turn:?}, acceleration {acceleration:?}");
}

/// Pan, tilt and roll. Each of them can be read at any time.
#[no_mangle]
extern "C" fn ht_get_channels() -> *mut i16 {
    PULSES.as_ptr().cast()
}

#[no_mangle]
extern "C" fn ht_get_pan_angle() -> f32 {
    TRACKER.lock().unwrap().angles[PAN]
}

#[no_mangle]
extern "C" fn ht_get_tilt_angle() -> f32 {
    let angles = TRACKER.lock().unwrap().angles;
    if cfg!(feature = "boxpro") {
        normalize(-angles[ROLL], -180.0, 180.0)
    } else {
        angles[TILT]
    }
}

/// The alarm sounds below the angle that the head has now.
#[no_mangle]
extern "C" fn ht_set_alarm_angle() {
    let angle = ht_get_tilt_angle() as c_int;
    // SAFETY: a plain number.
    unsafe { g_setting.ht.alarm_angle = angle };
    settings::save(c"ht", c"alarm_angle", angle);
}

/// Beeps while the head hangs too low. What it returns is how long to wait.
fn check_alarm() -> Duration {
    // SAFETY: plain numbers.
    let ht = unsafe { g_setting.ht };
    let (off, armed, video) =
        (ffi::SETTING_HT_ALARM_STATE_OFF, ffi::SETTING_HT_ALARM_STATE_ARM, ffi::SETTING_HT_ALARM_STATE_VIDEO);
    if !TRACKER.lock().unwrap().enabled || ht.alarm_state == off || !ANGLES.contains(&ht.alarm_angle) {
        return Duration::from_secs(3);
    }
    if !(ht.alarm_on_arm && ht.alarm_state == armed || ht.alarm_on_video && ht.alarm_state == video) {
        return Duration::from_millis(250);
    }
    let too_low = || {
        // SAFETY: a plain number. The pilot may just be setting it.
        ht_get_tilt_angle() < unsafe { g_setting.ht.alarm_angle } as f32
    };
    if too_low() {
        beep::beep_dur(ffi::BEEP_SHORT as c_int);
        std::thread::sleep(Duration::from_millis(100));
        beep::beep_dur(ffi::BEEP_SHORT as c_int);
        for _ in 0..30 {
            if !too_low() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Duration::from_millis(150)
}

#[no_mangle]
extern "C" fn head_alarm_init() {
    std::thread::spawn(|| loop {
        std::thread::sleep(check_alarm());
    });
}

static IDLE: Mutex<Idle> = Mutex::new(Idle::new());

/// The main loop calls this in every pass. It does something once a second.
#[no_mangle]
extern "C" fn ht_detect_motion() {
    if isSleeping.load(Relaxed) || !CHECK_IDLE.swap(false, Relaxed) {
        return;
    }
    // SAFETY: plain numbers.
    let image = unsafe { g_setting.image };
    let action = IDLE.lock().unwrap().tick(MOVING.load(Relaxed), hardware::has_live_video(), image.auto_off);
    match action {
        Some(Action::Dim) => {
            info!("Nobody there: dimming the display");
            screen::set_brightness(0);
        }
        Some(Action::TurnOff) => {
            info!("Nobody there: turning the display off");
            beep::beep_dur(ffi::BEEP_SHORT as c_int);
            // Only the screens. The receiver goes on, so that a picture can turn
            // them on again.
            screen::hold(ffi::SCREEN_INHIBIT_IDLE, true);
        }
        Some(Action::Brighten) => screen::set_brightness(image.oled),
        Some(Action::TurnOn) => {
            screen::set_brightness(image.oled);
            screen::hold(ffi::SCREEN_INHIBIT_IDLE, false);
        }
        None => {}
    }
}

/// What to show before the display goes off, or nothing.
#[no_mangle]
extern "C" fn display_sleep_notice() -> *const c_char {
    if IDLE.lock().unwrap().warning() {
        c"Display will turn off. Move your head or press a button.".as_ptr()
    } else {
        null()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The input of the recording was made with this.
    struct Noise(u32);

    impl Noise {
        fn next(&mut self, range: i32) -> i32 {
            self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (self.0 >> 16 & 0x7fff) as i32 % (2 * range + 1) - range
        }
    }

    /// 90 seconds, in turn still and moving.
    #[test]
    fn follows_a_head_like_the_c_version() {
        let expected = if cfg!(feature = "boxpro") {
            include_str!("../testdata/head_tracker-boxpro.txt")
        } else {
            include_str!("../testdata/head_tracker-goggle.txt")
        };
        let mut expected = expected.lines();
        let mut tracker = Tracker::new();
        tracker.zero.calibrated = [9, -4, 3];
        tracker.enabled = true;
        tracker.set_max_angle(60);
        let mut noise = Noise(1);
        for n in 0..9000 {
            let moving = n / 500 % 2 == 1;
            let axis = if moving { n / 1000 % 3 + 1 } else { 0 };
            let mut sample = [0; 6];
            sample[0] = 12 + noise.next(3) + i32::from(axis == 1) * noise.next(6000);
            sample[1] = -7 + noise.next(3) + if axis == 2 { [1500, -1400][n as usize % 200 / 100] } else { 0 };
            sample[2] = 5 + noise.next(3) + if axis == 3 { [-2500, 2600][n as usize % 250 / 125] } else { 0 };
            sample[3] = 900 * (n / 1000 % 5) + noise.next(200);
            sample[4] = 15000 - 700 * (n / 1000 % 7) + noise.next(200);
            sample[5] = 3000 + noise.next(200) + i32::from(moving) * noise.next(4000);
            let [a, b, c, d, e, f] = sample.map(|value| value as i16);
            if n == 6100 {
                tracker.set_center();
            }
            if n == 7000 {
                tracker.set_max_angle(120);
            }
            let pulses = tracker.add(&Sample { turn: [a, b, c], acceleration: [d, e, f] }).unwrap();
            if n % 50 == 49 {
                let line = expected.next().unwrap();
                let numbers: Vec<f32> = line.split(' ').map(|word| word.parse().unwrap()).collect();
                let crsf = pulses.map(crsf);
                let got = [pulses[0], pulses[1], pulses[2], crsf[0] as i16, crsf[1] as i16, crsf[2] as i16];
                for (got, expected) in got.iter().zip(&numbers) {
                    assert!((f32::from(*got) - expected).abs() <= 2.0, "{n}: {got:?}, {line}");
                }
                assert!((tracker.angles[PAN] - numbers[6]).abs() < 0.1, "{n}: {:?}, {line}", tracker.angles);
            }
        }
        assert!(expected.next().is_none());
    }

    /// The C version filled up its running sums while it still used them as the
    /// zero, so the view turned away during a calibration.
    #[test]
    fn a_calibration_does_not_turn_the_view() {
        let mut tracker = Tracker::new();
        tracker.enabled = true;
        tracker.set_max_angle(90);
        let still = Sample { turn: [20, -15, 40], acceleration: [0, 16384, 0] };
        (0..3000).for_each(|_| assert!(tracker.add(&still).is_some()));
        let before = tracker.angles;
        tracker.calibration = Some(Calibration::default());
        (0..Calibration::COUNT).for_each(|_| assert!(tracker.add(&still).is_none()));
        assert_eq!(tracker.calibrated, Some(([20, -15, 40], [0, 16384, 0])));
        assert!(tracker.add(&still).is_some());
        for (before, after) in before.iter().zip(tracker.angles) {
            assert!((before - after).abs() < 0.5, "{before} {after}");
        }
    }
}
