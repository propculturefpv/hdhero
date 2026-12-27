//! The clock that keeps time while the goggles are off, if its battery is good.
//! Dates are UTC as far as this file knows. The pilot sets local time.

use std::ffi::{c_char, c_int, c_uint};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

use crate::c::put;
use crate::ffi::{self, g_setting, rtc_date};
use crate::log::info;

#[cfg(not(feature = "emulator"))]
use chip::{log_devices, read, write};
#[cfg(feature = "emulator")]
use emulated::{log_devices, read, write};

const NOTHING_SET: rtc_date = rtc_date { year: 1970, month: 1, day: 1, hour: 0, min: 0, sec: 0 };

static HAS_BATTERY: AtomicBool = AtomicBool::new(false);

fn days_in_month(year: u32, month: u32) -> u32 {
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn is_valid(date: &rtc_date) -> bool {
    date.year >= 1970
        && (1..=12).contains(&date.month)
        && date.day <= days_in_month(date.year as u32, date.month as u32) as c_int
        && date.hour < 24
        && date.min < 60
        && date.sec < 60
}

/// Seconds since 1970. 32 bits are enough until 2106.
fn seconds(date: &rtc_date) -> u32 {
    let (mut year, mut month) = (date.year as u32, date.month - 2);
    if month <= 0 {
        // Starting in March puts the leap day at the end of the year.
        month += 12;
        year = year.wrapping_sub(1);
    }
    (year / 4)
        .wrapping_sub(year / 100)
        .wrapping_add(year / 400)
        .wrapping_add((month as u32).wrapping_mul(367) / 12)
        .wrapping_add(date.day as u32)
        .wrapping_add(year.wrapping_mul(365))
        .wrapping_sub(719_499)
        .wrapping_mul(24)
        .wrapping_add(date.hour as u32)
        .wrapping_mul(60)
        .wrapping_add(date.min as u32)
        .wrapping_mul(60)
        .wrapping_add(date.sec as u32)
}

fn now() -> rtc_date {
    let mut date = NOTHING_SET;
    read(&mut date);
    date
}

fn set(date: &rtc_date) {
    if write(date) > 0 {
        HAS_BATTERY.store(true, Relaxed);
    }
}

/// Months count from 0 here.
#[no_mangle]
extern "C" fn rtc_days_per_month(year: c_uint, month: c_uint) -> c_int {
    days_in_month(year, month.wrapping_add(1)) as c_int
}

/// 0 if it is valid.
#[no_mangle]
unsafe extern "C" fn rtc_has_valid_date(date: *mut rtc_date) -> c_int {
    // SAFETY: the caller passes a date.
    if is_valid(unsafe { &*date }) {
        0
    } else {
        -libc::EINVAL
    }
}

/// 0 if there is one.
#[no_mangle]
extern "C" fn rtc_has_battery() -> c_int {
    if HAS_BATTERY.load(Relaxed) {
        0
    } else {
        -libc::ENODEV
    }
}

/// If the clock lost its time, go on from the last time that was saved.
#[no_mangle]
extern "C" fn rtc_init() {
    log_devices();
    let date = now();
    // Without a battery it starts at 1970 again.
    let has_battery = date.year > 1970;
    HAS_BATTERY.store(has_battery, Relaxed);
    info!("the clock {} a battery", if has_battery { "has" } else { "does not have" });
    if date.year == 1970 {
        // SAFETY: plain numbers, copied.
        let saved = unsafe { g_setting.clock };
        set(&rtc_date {
            year: saved.year,
            month: saved.month,
            day: saved.day,
            hour: saved.hour,
            min: saved.min,
            sec: saved.sec,
        });
    }
}

/// Save the time every 5 minutes, for goggles whose clock has no good battery.
/// After a restart they are then only as late as they were off. The main loop
/// calls this.
#[no_mangle]
extern "C" fn rtc_persist_tick() {
    static LAST: Mutex<Option<u64>> = Mutex::new(None);
    let uptime = hdhero_common::time::monotonic_ms() / 1000;
    let mut last = LAST.lock().unwrap();
    if last.is_some_and(|last| uptime < last + 300) {
        return;
    }
    *last = Some(uptime);

    let date = now();
    if date.year <= 1970 || !is_valid(&date) {
        return;
    }
    // Saving one value rewrites the whole settings file, so save only what has
    // changed. Seconds would not make it more exact.
    // SAFETY: plain numbers, that only the main loop changes.
    unsafe {
        let saved = &raw mut g_setting.clock;
        save(&raw mut (*saved).year, c"year", date.year);
        save(&raw mut (*saved).month, c"month", date.month);
        save(&raw mut (*saved).day, c"day", date.day);
        save(&raw mut (*saved).hour, c"hour", date.hour);
        save(&raw mut (*saved).min, c"min", date.min);
    }
}

/// # Safety
/// `setting` must point to a number in `g_setting`.
unsafe fn save(setting: *mut c_int, key: &std::ffi::CStr, value: c_int) {
    // SAFETY: promised by the caller. The rest are C strings.
    unsafe {
        if *setting != value {
            *setting = value;
            ffi::ini_putl(c"clock".as_ptr(), key.as_ptr(), value.into(), ffi::SETTING_INI.as_ptr().cast());
        }
    }
}

/// Also sets the time of the system.
#[no_mangle]
unsafe extern "C" fn rtc_set_clock(date: *const rtc_date) {
    // SAFETY: the caller passes a date.
    set(unsafe { &*date });
}

#[no_mangle]
unsafe extern "C" fn rtc_get_clock(date: *mut rtc_date) {
    // SAFETY: the caller passes room for a date.
    unsafe { date.write(now()) };
}

/// Date, time and AM or PM for the OSD. Gives the length of all three.
#[no_mangle]
unsafe extern "C" fn rtc_get_clock_osd_str(
    date: *mut c_char,
    date_size: c_int,
    time: *mut c_char,
    time_size: c_int,
    half: *mut c_char,
    half_size: c_int,
) -> c_int {
    let now = now();
    // SAFETY: a plain number.
    let (hour, half_text) = match unsafe { g_setting.clock.format } {
        0 => ((now.hour + 11) % 12 + 1, if now.hour > 11 { "PM" } else { "AM" }),
        _ => (now.hour, ""),
    };
    // SAFETY: the caller passes buffers of these sizes.
    unsafe {
        put(half, half_size, half_text)
            + put(date, date_size, &format!("{:04}/{:02}/{:02}", now.year, now.month, now.day))
            + put(time, time_size, &format!("{hour:02}:{:02}:{:02}", now.min, now.sec))
    }
}

/// `/dev/rtc0` to `/dev/rtc3`. Some goggles have two: one in the processor that
/// forgets the time, and one with a battery.
#[cfg(not(feature = "emulator"))]
mod chip {
    use std::ffi::c_int;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::fd::AsRawFd;

    use super::{is_valid, seconds};
    use crate::ffi::rtc_date;
    use crate::log::{error, info};

    /// If none of the numbered ones is there.
    const FALLBACK: &str = "/dev/rtc";

    /// `struct rtc_time` in `linux/rtc.h`.
    #[repr(C)]
    #[derive(Default)]
    struct Time {
        sec: c_int,
        min: c_int,
        hour: c_int,
        day: c_int,
        month: c_int,
        year: c_int,
        unused: [c_int; 3],
    }

    const RTC_RD_TIME: u32 = 0x8024_7009;
    const RTC_SET_TIME: u32 = 0x4024_700a;
    const _: () = assert!(size_of::<Time>() == 0x24);

    fn devices() -> impl Iterator<Item = String> {
        (0..4).map(|n| format!("/dev/rtc{n}"))
    }

    fn read_from(device: &File) -> io::Result<rtc_date> {
        let mut time = Time::default();
        // SAFETY: the pointer is valid, and the size is part of the request.
        if unsafe { libc::ioctl(device.as_raw_fd(), RTC_RD_TIME as _, &raw mut time) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(rtc_date {
            year: time.year + 1900,
            month: time.month + 1,
            day: time.day,
            hour: time.hour,
            min: time.min,
            sec: time.sec,
        })
    }

    fn write_to(device: &File, date: &rtc_date) -> io::Result<()> {
        let time = Time {
            sec: date.sec,
            min: date.min,
            hour: date.hour,
            day: date.day,
            month: date.month.wrapping_sub(1),
            year: date.year.wrapping_sub(1900),
            unused: [0; 3],
        };
        // SAFETY: as above.
        match unsafe { libc::ioctl(device.as_raw_fd(), RTC_SET_TIME as _, &raw const time) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    /// The latest valid time that any of them knows. Leaves `date` alone if
    /// there is none.
    pub fn read(date: &mut rtc_date) {
        let mut best = 0;
        let mut found = false;
        for path in devices() {
            let Ok(device) = File::open(&path) else { continue };
            found = true;
            match read_from(&device) {
                Ok(candidate) if is_valid(&candidate) && (best == 0 || seconds(&candidate) > best) => {
                    best = seconds(&candidate);
                    *date = candidate;
                }
                Ok(_) => {}
                Err(e) => error!("{path}: {e}"),
            }
        }
        if !found {
            match File::open(FALLBACK).and_then(|device| read_from(&device)) {
                Ok(only) => *date = only,
                Err(e) => error!("{FALLBACK}: {e}"),
            }
        }
    }

    /// How many of them took it.
    pub fn write(date: &rtc_date) -> usize {
        // SAFETY: zeros are valid, and so is the pointer.
        unsafe {
            let mut time: libc::timeval = std::mem::zeroed();
            time.tv_sec = seconds(date) as _;
            if libc::settimeofday(&time, std::ptr::null()) != 0 {
                error!("cannot set the time of the system: {}", io::Error::last_os_error());
            }
        }
        let open = |path: &str| OpenOptions::new().write(true).open(path);
        let mut written = 0;
        for path in devices() {
            let Ok(device) = open(&path) else { continue };
            match write_to(&device, date) {
                Ok(()) => written += 1,
                Err(e) => error!("{path}: {e}"),
            }
        }
        if written == 0 {
            match open(FALLBACK).and_then(|device| write_to(&device, date)) {
                Ok(()) => written = 1,
                Err(e) => error!("{FALLBACK}: {e}"),
            }
        }
        written
    }

    /// Shows after a start which of them kept its time.
    pub fn log_devices() {
        for path in devices() {
            let name = path.replace("/dev/", "/sys/class/rtc/") + "/name";
            let name = std::fs::read_to_string(name).unwrap_or("?".into());
            let Ok(device) = File::open(&path) else { continue };
            match read_from(&device) {
                Ok(date) => info!("{path} ({}): {date:?}", name.trim_ascii()),
                Err(e) => info!("{path} ({}): {e}", name.trim_ascii()),
            }
        }
    }
}

/// Begins at 1970 like new goggles, and never touches the computer's clock.
#[cfg(feature = "emulator")]
mod emulated {
    use std::sync::Mutex;
    use std::time::Instant;

    use super::{days_in_month, seconds};
    use crate::ffi::rtc_date;

    static SET: Mutex<Option<(u32, Instant)>> = Mutex::new(None);

    pub fn read(date: &mut rtc_date) {
        if let Some((start, at)) = *SET.lock().unwrap() {
            *date = from_seconds(start.wrapping_add(at.elapsed().as_secs() as u32));
        }
    }

    pub fn write(date: &rtc_date) -> usize {
        *SET.lock().unwrap() = Some((seconds(date), Instant::now()));
        1
    }

    pub fn log_devices() {}

    pub fn from_seconds(seconds: u32) -> rtc_date {
        let (mut day, rest) = (seconds / 86400, (seconds % 86400) as i32);
        let (mut year, mut month) = (1970, 1);
        while day >= days_in_month(year, month) {
            day -= days_in_month(year, month);
            month += 1;
            if month > 12 {
                (year, month) = (year + 1, 1);
            }
        }
        rtc_date {
            year: year as i32,
            month: month as i32,
            day: day as i32 + 1,
            hour: rest / 3600,
            min: rest / 60 % 60,
            sec: rest % 60,
        }
    }

    #[test]
    fn there_and_back() {
        for start in (0..u32::MAX).step_by(12_345_678) {
            assert_eq!(seconds(&from_seconds(start)), start);
        }
    }
}
