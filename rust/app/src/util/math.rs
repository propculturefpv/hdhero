use std::ffi::c_int;

/// Bring a number into a range that wraps around at both ends.
#[no_mangle]
pub extern "C" fn normalize(value: f32, start: f32, end: f32) -> f32 {
    let width = end - start;
    let offset = value - start;
    (offset as f64 - ((offset / width) as f64).floor() * width as f64 + start as f64) as f32
}

/// Turn a point in space, around X, then Y, then Z.
pub fn turn(mut p: [f32; 3], angles: [f32; 3]) -> [f32; 3] {
    // The two axes that change, in the order that makes the turn positive.
    for (angle, a, b) in [(angles[0], 1, 2), (angles[1], 2, 0), (angles[2], 0, 1)] {
        if angle != 0.0 {
            let (sin, cos) = (f64::from(angle).sin(), f64::from(angle).cos());
            let (x, y) = (f64::from(p[a]), f64::from(p[b]));
            p[a] = (x * cos - y * sin) as f32;
            p[b] = (x * sin + y * cos) as f32;
        }
    }
    p
}

#[no_mangle]
unsafe extern "C" fn rotate(point: *mut [f32; 3], angles: *const [f32; 3]) {
    // SAFETY: the caller passes two arrays of three.
    unsafe { *point = turn(*point, *angles) }
}

#[no_mangle]
unsafe extern "C" fn safe_update_value(min: c_int, max: c_int, value: *mut c_int, delta: c_int) {
    // SAFETY: the caller passes a valid pointer. Not `clamp`: that panics if min
    // is above max.
    unsafe { *value = (*value).saturating_add(delta).max(min).min(max) }
}

#[test]
fn wraps_around() {
    assert_eq!(normalize(190.0, -180.0, 180.0), -170.0);
    assert_eq!(normalize(-190.0, -180.0, 180.0), 170.0);
    assert_eq!(normalize(725.0, 0.0, 360.0), 5.0);
}

#[test]
fn turns_by_the_right_hand() {
    use std::f32::consts::FRAC_PI_2;
    let near = |a: [f32; 3], b: [f32; 3]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6), "{a:?} {b:?}");
    near(turn([0.0, 1.0, 0.0], [FRAC_PI_2, 0.0, 0.0]), [0.0, 0.0, 1.0]);
    near(turn([0.0, 0.0, 1.0], [0.0, FRAC_PI_2, 0.0]), [1.0, 0.0, 0.0]);
    near(turn([1.0, 0.0, 0.0], [0.0, 0.0, FRAC_PI_2]), [0.0, 1.0, 0.0]);
    near(turn([0.0, 1.0, 0.0], [FRAC_PI_2, FRAC_PI_2, 0.0]), [1.0, 0.0, 0.0]);
}

#[test]
fn stays_within_limits() {
    let step = |mut value, delta| {
        // SAFETY: the pointer is valid.
        unsafe { safe_update_value(0, 10, &mut value, delta) };
        value
    };
    assert_eq!([step(5, 3), step(5, 9), step(5, -9), step(5, c_int::MAX)], [8, 10, 0, 10]);
}
