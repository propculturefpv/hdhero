//! Write the frame rate into the encoder's stream header (SPS), so that players
//! show the right speed. For H.264 also say that the pixels are full range:
//! players otherwise stretch them and bright areas turn into green speckle.
//!
//! The header is a string of bits. New fields go in the middle, and what comes
//! after them (the rest of the SPS and the PPS) moves along.

struct Bits {
    data: Vec<u8>,
    /// All in bits.
    len: usize,
    at: usize,
    sps_start: usize,
    sps_end: usize,
}

impl Bits {
    /// Find the SPS: a start code followed by this first byte.
    fn find(header: &[u8], nal: u8) -> Option<Self> {
        let start = header.windows(4).position(|w| w == [0, 0, 1, nal])? + 3;
        let end = header[start..].windows(3).position(|w| w[0] == 0 && w[1] == 0 && w[2] <= 1);
        let len = header.len() * 8;
        let sps_end = end.map_or(len, |n| (start + n) * 8);
        Some(Self { data: header.to_vec(), len, at: start * 8, sps_start: start * 8, sps_end })
    }

    /// Read bits. Past the end everything is 0.
    fn u(&mut self, count: usize) -> u32 {
        let mut value = 0;
        for _ in 0..count {
            if self.at >= self.len {
                return 0;
            }
            value = value << 1 | (self.data[self.at / 8] >> (7 - self.at % 8) & 1) as u32;
            self.at += 1;
        }
        value
    }

    fn flag(&mut self) -> bool {
        self.u(1) == 1
    }

    /// Exp-Golomb number, unsigned.
    fn ue(&mut self) -> u32 {
        let mut zeros = 0;
        while !self.flag() && self.at < self.len && zeros < 32 {
            zeros += 1;
        }
        (((1u64 << zeros) - 1) as u32).wrapping_add(self.u(zeros))
    }

    fn skip_ue(&mut self, count: usize) {
        for _ in 0..count {
            self.ue();
        }
    }

    fn set(&mut self, at: usize, bit: bool) {
        if at / 8 >= self.data.len() {
            self.data.resize(at / 8 + 1, 0);
        }
        let mask = 0x80 >> (at % 8);
        if bit {
            self.data[at / 8] |= mask
        } else {
            self.data[at / 8] &= !mask
        }
    }

    fn overwrite(&mut self, value: u32, count: usize) {
        for i in (0..count).rev() {
            self.set(self.at, value >> i & 1 == 1);
            self.at += 1;
        }
    }

    fn insert(&mut self, value: u32, count: usize) {
        for i in (self.at..self.len).rev() {
            let bit = self.data[i / 8] >> (7 - i % 8) & 1 == 1;
            self.set(i + count, bit);
        }
        self.len += count;
        self.sps_end += count;
        self.overwrite(value, count);
    }

    /// 00 00 03 stands for 00 00 inside a header. Take the 03 out while editing.
    fn remove_emulation(&mut self) {
        let mut i = self.sps_start / 8;
        while i + 2 < self.sps_end / 8 {
            if self.data[i..i + 3] == [0, 0, 3] {
                self.data.remove(i + 2);
                self.len -= 8;
                self.sps_end -= 8;
            }
            i += 1;
        }
    }

    fn add_emulation(&mut self) {
        let mut i = self.sps_start / 8 + 2;
        while i < self.sps_end / 8 {
            if self.data[i - 2] == 0 && self.data[i - 1] == 0 && self.data[i] <= 3 {
                self.at = i * 8;
                self.insert(3, 8);
                i += 1;
            }
            i += 1;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        self.at = self.sps_end;
        if self.sps_end % 8 != 0 {
            self.insert(0, 8 - self.sps_end % 8);
        }
        self.add_emulation();
        self.data.truncate(self.len / 8);
        self.data
    }

    /// The part of the video usability information both codecs share.
    fn skip_vui_colour(&mut self) {
        if self.flag() && self.u(8) == 255 {
            self.u(32); // aspect ratio
        }
        if self.flag() {
            self.u(1); // overscan
        }
        if self.flag() {
            self.u(4); // video format, full range
            if self.flag() {
                self.u(24); // colour description
            }
        }
        if self.flag() {
            self.skip_ue(2); // chroma location
        }
    }
}

/// `None` leaves the header as the encoder made it.
pub fn patch_h264(header: &[u8], fps: u32) -> Option<Vec<u8>> {
    let fps = fps * 2; // H.264 counts fields.
    let mut b = Bits::find(header, 0x67)?;
    b.remove_emulation();
    b.u(8);
    let profile = b.u(8);
    b.u(16); // constraints, level
    b.ue();
    if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
        let chroma = b.ue();
        if chroma == 3 {
            b.u(1);
        }
        b.skip_ue(2); // bit depths
        b.u(1);
        if b.flag() {
            // Scaling lists themselves are not read, as this encoder has none.
            b.u(if chroma != 3 { 8 } else { 12 });
        }
    }
    b.ue();
    match b.ue() {
        0 => b.skip_ue(1),
        1 => {
            b.u(1);
            b.skip_ue(2);
            let cycle = b.ue();
            b.skip_ue(cycle.min(4096) as usize);
        }
        _ => {}
    }
    b.ue();
    b.u(1);
    b.skip_ue(2); // width, height
    if !b.flag() {
        b.u(1);
    }
    b.u(1);
    if b.flag() {
        b.skip_ue(4); // cropping
    }
    if b.flag() {
        b.skip_vui_colour();
        if b.flag() {
            b.overwrite(1, 32);
            b.overwrite(fps, 32);
            b.overwrite(1, 1);
        } else {
            b.at -= 1;
            b.overwrite(1, 1);
            b.insert(1, 32);
            b.insert(fps, 32);
            b.insert(1, 1);
        }
    } else {
        b.at -= 1;
        b.overwrite(1, 1);
        b.insert(0b00, 2); // no aspect ratio, no overscan
        b.insert(0b1_101_1_0, 6); // video signal: format unspecified, full range, no colours
        b.insert(0, 1); // no chroma location
        b.insert(1, 1); // timing: units in tick, time scale, fixed rate
        b.insert(1, 32);
        b.insert(fps, 32);
        b.insert(1, 1);
        b.insert(0, 4); // no hrd (twice), no pic_struct, no restrictions
    }
    Some(b.finish())
}

fn skip_profile_tier_level(b: &mut Bits, sub_layers: usize) {
    b.u(88);
    b.u(8);
    let present: Vec<_> = (0..sub_layers).map(|_| (b.flag(), b.flag())).collect();
    if sub_layers > 0 {
        b.u(2 * (8 - sub_layers));
    }
    for (profile, level) in present {
        if profile {
            b.u(88);
        }
        if level {
            b.u(8);
        }
    }
}

fn skip_scaling_lists(b: &mut Bits) {
    for size in 0..4 {
        for _ in 0..if size == 3 { 2 } else { 6 } {
            if !b.flag() {
                b.ue();
            } else {
                if size > 1 {
                    b.ue();
                }
                b.skip_ue(64.min(1 << (4 + 2 * size)));
            }
        }
    }
}

/// The next set may need to know how many pictures this one refers to.
fn skip_reference_sets(b: &mut Bits, count: u32) -> Option<()> {
    if count > 64 {
        return None;
    }
    let mut previous = 0;
    for i in 0..count {
        if i != 0 && b.flag() {
            b.u(1);
            b.ue();
            let mut pictures = 0;
            for _ in 0..=previous {
                if b.flag() || b.flag() {
                    pictures += 1;
                }
            }
            previous = pictures;
        } else {
            let (before, after) = (b.ue(), b.ue());
            if before > 16 || after > 16 {
                return None;
            }
            previous = before + after;
            for _ in 0..previous {
                b.ue();
                b.u(1);
            }
        }
    }
    Some(())
}

/// `None` leaves the header as the encoder made it.
pub fn patch_h265(header: &[u8], fps: u32) -> Option<Vec<u8>> {
    let mut b = Bits::find(header, 0x42)?;
    b.remove_emulation();
    b.u(20);
    let sub_layers = b.u(3) as usize;
    b.u(1);
    skip_profile_tier_level(&mut b, sub_layers);
    b.ue();
    if b.ue() == 3 {
        b.u(1);
    }
    b.skip_ue(2); // width, height
    if b.flag() {
        b.skip_ue(4); // window
    }
    b.skip_ue(2); // bit depths
    let order_bits = b.ue();
    let layers = if b.flag() { sub_layers + 1 } else { 1 };
    b.skip_ue(3 * layers);
    b.skip_ue(6);
    if b.flag() && b.flag() {
        skip_scaling_lists(&mut b);
    }
    b.u(2);
    if b.flag() {
        b.u(8);
        b.skip_ue(2);
        b.u(1);
    }
    let sets = b.ue();
    skip_reference_sets(&mut b, sets)?;
    if b.flag() {
        for _ in 0..b.ue().min(32) {
            b.u(order_bits.min(12) as usize + 4 + 1);
        }
    }
    b.u(2);
    if b.flag() {
        b.skip_vui_colour();
        b.u(3);
        if b.flag() {
            b.skip_ue(4); // display window
        }
        if b.flag() {
            b.overwrite(1, 32);
            b.overwrite(fps, 32);
        } else {
            b.at -= 1;
            b.overwrite(1, 1);
            b.insert(1, 32);
            b.insert(fps, 32);
            b.insert(0, 2); // not tied to picture order, no hrd
        }
    } else {
        b.at -= 1;
        b.overwrite(1, 1);
        b.insert(0, 8); // none of the colour, field and window fields
        b.insert(1, 1);
        b.insert(1, 32);
        b.insert(fps, 32);
        b.insert(0, 3); // not tied to picture order, no hrd, no restrictions
    }
    Some(b.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    /// `testdata/sps.txt` holds the output of the C code this replaced, for
    /// generated headers, some of them damaged. Left out are the few that
    /// hit its two misreadings of the standard: H.265 profiles 4 to 7 and
    /// long-term reference pictures. The goggles' encoder uses neither.
    #[test]
    fn same_result_as_the_c_version() {
        let text = include_str!("../testdata/sps.txt");
        let (mut cases, mut wrong) = (0, 0);
        for line in text.lines() {
            let field: Vec<_> = line.split(' ').collect();
            let (input, fps) = (bytes(field[2]), field[1].parse().unwrap());
            let result = if field[0] == "265" { patch_h265(&input, fps) } else { patch_h264(&input, fps) };
            if result != (field[4] != "-").then(|| bytes(field[4])) {
                wrong += 1;
                eprintln!("{line}\n  got {result:02x?}");
            }
            cases += 1;
        }
        assert!(cases >= 300 && wrong == 0, "{wrong} of {cases} differ");
    }

    /// The C version never came back from a header with scaling lists.
    #[test]
    fn damaged_headers_neither_hang_nor_panic() {
        let mut seed = 1u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for _ in 0..20_000 {
            let mut header = vec![0, 0, 0, 1, if next() % 2 == 0 { 0x67 } else { 0x42 }, 1];
            header.extend((0..next() % 60).map(|_| (next() >> 8) as u8 & (next() >> 8) as u8));
            patch_h264(&header, 60);
            patch_h265(&header, 60);
        }
        assert_eq!(patch_h264(&[], 60), None);
        assert_eq!(patch_h265(&[0, 0, 1], 60), None);
    }
}
