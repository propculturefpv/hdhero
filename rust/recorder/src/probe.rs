//! Where is the picture inside a raw captured frame? For the "squashed with
//! green fill" analog recordings (Ripples issue #4); see docs/analog-dvr.md.
//! NV21 memory that nothing wrote to is all zeros, and that displays as green.

const STEP: usize = 8; // Look at every 8th pixel of every 8th row.

#[derive(Debug, PartialEq, Eq)]
pub struct Probe {
    /// Left, top, right, bottom of the picture, to the nearest step.
    pub picture: Option<[usize; 4]>,
    /// Percent of the frame.
    pub green: usize,
    pub black: usize,
}

/// `None` if the planes are too small for the size.
pub fn probe(luma: &[u8], chroma: &[u8], stride: usize, width: usize, height: usize) -> Option<Probe> {
    let (mut picture, mut green, mut black, mut total) = (None::<[usize; 4]>, 0, 0, 0);
    for row in (0..height).step_by(STEP) {
        let y = luma.get(row * stride..)?;
        let vu = chroma.get(row / 2 * stride..)?;
        for col in (0..width).step_by(STEP) {
            total += 1;
            if *vu.get(col)? < 16 && *vu.get(col + 1)? < 16 {
                green += 1;
            } else if *y.get(col)? < 24 {
                black += 1;
            } else {
                let [left, _, right, bottom] = picture.get_or_insert([col, row, col, row]);
                *left = col.min(*left);
                *right = col.max(*right);
                *bottom = row;
            }
        }
    }
    let total = total.max(1);
    Some(Probe { picture, green: green * 100 / total, black: black * 100 / total })
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 1280;
    const H: usize = 720;

    struct Frame(Vec<u8>, Vec<u8>);

    impl Frame {
        fn fill(&mut self, [left, top, right, bottom]: [usize; 4], luma: u8, chroma: u8) {
            for row in top..bottom {
                self.0[row * W + left..row * W + right].fill(luma);
                self.1[row / 2 * W + left..row / 2 * W + right].fill(chroma);
            }
        }

        fn check(&self, picture: Option<[usize; 4]>, green: usize, black: usize) {
            assert_eq!(probe(&self.0, &self.1, W, W, H), Some(Probe { picture, green, black }));
        }
    }

    #[test]
    fn full_short_narrow_and_empty_frames() {
        let mut frame = Frame(vec![128; W * H], vec![128; W * H / 2]);
        frame.check(Some([0, 0, 1272, 712]), 0, 0);
        frame.fill([0, 480, W, H], 0, 0); // Only 480 lines arrived.
        frame.check(Some([0, 0, 1272, 472]), 33, 0);
        frame.fill([0, 0, W, H], 16, 128); // A 4:3 picture with black bars is healthy.
        frame.fill([160, 0, 1120, H], 90, 120);
        frame.check(Some([160, 0, 1112, 712]), 0, 25);
        frame.fill([0, 0, W, H], 0, 0);
        frame.check(None, 100, 0);
        assert_eq!(probe(&frame.0, &frame.1[..100], W, W, H), None);
    }
}
