//! Works out how the goggles are turned from the gyroscope and the accelerometer.
//! This is Sebastian Madgwick's filter from 2011, in the version without a
//! compass: <https://x-io.co.uk/open-source-imu-and-ahrs-algorithms/>.

pub const RATE_HZ: u32 = 100;
/// How much the direction of gravity corrects the gyroscope.
const GAIN: f32 = 0.1;

/// The turn from the earth to the goggles, as a quaternion.
pub struct Fusion([f32; 4]);

/// In degrees.
pub struct Angles {
    pub roll: f32,
    pub pitch: f32,
    pub yaw: f32,
}

/// `1 / sqrt(x)`, near enough: the famous trick, with two rounds of Newton's
/// method.
fn inverse_square_root(x: f32) -> f32 {
    let half = 0.5 * x;
    let mut y = f32::from_bits(0x5f37_59df_u32.wrapping_sub(x.to_bits() >> 1));
    for _ in 0..2 {
        y *= 1.5 - half * y * y;
    }
    y
}

fn normalize<const N: usize>(vector: [f32; N]) -> [f32; N] {
    let scale = inverse_square_root(vector.iter().map(|x| x * x).sum());
    vector.map(|x| x * scale)
}

impl Fusion {
    pub const fn new() -> Self {
        Self([1.0, 0.0, 0.0, 0.0])
    }

    /// `turn` is in radians per second. The length of `gravity` does not matter.
    pub fn update(&mut self, turn: [f32; 3], gravity: [f32; 3]) {
        let [q0, q1, q2, q3] = self.0;
        let [gx, gy, gz] = turn;
        let mut change = [
            0.5 * (-q1 * gx - q2 * gy - q3 * gz),
            0.5 * (q0 * gx + q2 * gz - q3 * gy),
            0.5 * (q0 * gy - q1 * gz + q3 * gx),
            0.5 * (q0 * gz + q1 * gy - q2 * gx),
        ];
        if gravity != [0.0; 3] {
            let [ax, ay, az] = normalize(gravity);
            // The direction in which the error grows fastest.
            let error = normalize([
                4.0 * q0 * q2 * q2 + 2.0 * q2 * ax + 4.0 * q0 * q1 * q1 - 2.0 * q1 * ay,
                4.0 * q1 * q3 * q3 - 2.0 * q3 * ax + 4.0 * q0 * q0 * q1 - 2.0 * q0 * ay - 4.0 * q1
                    + 8.0 * q1 * q1 * q1
                    + 8.0 * q1 * q2 * q2
                    + 4.0 * q1 * az,
                4.0 * q0 * q0 * q2 + 2.0 * q0 * ax + 4.0 * q2 * q3 * q3 - 2.0 * q3 * ay - 4.0 * q2
                    + 8.0 * q2 * q1 * q1
                    + 8.0 * q2 * q2 * q2
                    + 4.0 * q2 * az,
                4.0 * q1 * q1 * q3 - 2.0 * q1 * ax + 4.0 * q2 * q2 * q3 - 2.0 * q2 * ay,
            ]);
            for (change, error) in change.iter_mut().zip(error) {
                *change -= GAIN * error;
            }
        }
        for (q, change) in self.0.iter_mut().zip(change) {
            *q += change * (1.0 / RATE_HZ as f32);
        }
        self.0 = normalize(self.0);
    }

    pub fn angles(&self) -> Angles {
        let [q0, q1, q2, q3] = self.0;
        const DEGREES: f32 = 57.29578;
        Angles {
            roll: (q0 * q1 + q2 * q3).atan2(0.5 - q1 * q1 - q2 * q2) * DEGREES,
            pitch: (-2.0 * (q1 * q3 - q0 * q2)).asin() * DEGREES,
            yaw: (q1 * q2 + q0 * q3).atan2(0.5 - q2 * q2 - q3 * q3) * DEGREES,
        }
    }
}
