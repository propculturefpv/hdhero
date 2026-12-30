//! Which channels are in use, from what a sweep has measured. Nothing here knows
//! the receiver or the display.
//!
//! The noise is not the same everywhere, so everything is compared with the noise
//! of the sweep itself, and never with a fixed voltage.

use crate::scan::scan_analog_idx_to_mhz as CHANNELS;

/// needs-hardware: nobody has measured any of these yet. `MENU.md` tells how to.
/// With "Logging" on, the log has what is needed for that.
pub mod threshold {
    /// This part of the bins, in percent, is quieter than what counts as the noise.
    pub const FLOOR_PERCENTILE: usize = 20;
    /// A signal is this much above the noise, in millivolts.
    pub const ENTER_MV: u16 = 120;
    /// And is still there until it is only this much above it.
    pub const LEAVE_MV: u16 = 80;
    /// Between two signals, the level has to fall by this much below the weaker one.
    pub const VALLEY_MV: u16 = 40;
    /// For so many sweeps in a row before a state changes.
    pub const SWEEPS: u8 = 2;
    /// A signal further away than this has nothing to do with a channel.
    pub const NEAR_MHZ: u16 = 10;
}
use threshold::*;

/// Millivolts at a frequency. 0: not measured yet.
#[derive(Clone, Copy)]
pub struct Bin {
    pub mhz: u16,
    pub now: u16,
    /// The most since the peaks were reset.
    pub most: u16,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Channel {
    pub band: char,
    pub number: u8,
    pub mhz: u16,
}

impl Channel {
    pub fn name(self) -> String {
        format!("{}{}", self.band, self.number)
    }

    /// The channels that pilots go by. The others are only marked.
    pub fn is_main(self) -> bool {
        self.band == 'R' || self.band == 'L'
    }
}

/// All channels with a mark, by frequency: R and L, and those of the other bands
/// that HDZero has too.
pub fn marked(from: u16, to: u16) -> Vec<Channel> {
    let all = CHANNELS.iter().enumerate().map(|(index, &mhz)| Channel {
        band: ['A', 'B', 'E', 'F', 'R', 'L'][index / 8],
        number: (index % 8 + 1) as u8,
        mhz,
    });
    let is_marked =
        |channel: &Channel| channel.is_main() || matches!((channel.band, channel.number), ('E', 1) | ('F', 1 | 2 | 4));
    let mut channels: Vec<_> = all.filter(is_marked).filter(|channel| (from..=to).contains(&channel.mhz)).collect();
    channels.sort_by_key(|channel| channel.mhz);
    channels
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Clear,
    /// There was a signal since the peaks were reset.
    Earlier,
    /// There is a signal, but it is closer to this channel.
    Near(Channel),
    InUse,
}

impl State {
    fn is_there(self) -> bool {
        matches!(self, Self::Near(_) | Self::InUse)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub channel: Channel,
    pub state: State,
    /// The most within `NEAR_MHZ`, in millivolts.
    pub level: u16,
}

pub struct Detector {
    reports: Vec<Report>,
    /// What each may change to, and for how many sweeps it looked like that.
    next: Vec<(State, u8)>,
    pub floor: Option<u16>,
    last_sweep: u32,
}

/// The level that most of the quiet bins are below.
fn floor(bins: &[Bin]) -> Option<u16> {
    let mut levels: Vec<_> = bins.iter().map(|bin| bin.now).filter(|&level| level > 0).collect();
    levels.sort_unstable();
    levels.get(levels.len() * FLOOR_PERCENTILE / 100).copied()
}

/// Frequency and level of each signal: higher than what is around it, with a
/// valley between it and any higher one.
fn signals(points: &[(u16, u16)]) -> Vec<(u16, u16)> {
    let mut found = Vec::new();
    let mut start = 0;
    while start < points.len() {
        let level = points[start].1;
        // Several bins can have the same level.
        let end = start + points[start..].iter().take_while(|point| point.1 == level).count();
        // How far it goes down on the way to something higher, or to the end. There, a
        // signal can be cut in half, so the end is no valley, but needs none either.
        let valley = |side: &mut dyn Iterator<Item = &(u16, u16)>| {
            let mut least = level;
            for &(_, other) in side {
                if other > level {
                    return Some(least);
                }
                least = least.min(other);
            }
            None
        };
        let sides = [valley(&mut points[..start].iter().rev()), valley(&mut points[end..].iter())];
        if sides.into_iter().flatten().all(|least| level - least >= VALLEY_MV) {
            // The middle of these bins.
            found.push(((points[start].0 + points[end - 1].0) / 2, level));
        }
        start = end;
    }
    found
}

fn nearest(channels: &[Report], mhz: u16) -> Option<Channel> {
    channels.iter().map(|report| report.channel).min_by_key(|channel| channel.mhz.abs_diff(mhz))
}

impl Detector {
    pub const fn new() -> Self {
        Self { reports: Vec::new(), next: Vec::new(), floor: None, last_sweep: 0 }
    }

    /// For a new sweep over these frequencies.
    pub fn restart(&mut self, from: u16, to: u16) {
        let new = |channel| Report { channel, state: State::Clear, level: 0 };
        self.reports = marked(from, to).into_iter().map(new).collect();
        self.next = vec![(State::Clear, 0); self.reports.len()];
        self.floor = None;
        self.last_sweep = 0;
    }

    pub fn reports(&self) -> &[Report] {
        &self.reports
    }

    /// `sweeps` is how many are complete. Without a new one, nothing changes.
    pub fn update(&mut self, bins: &[Bin], sweeps: u32, holds_peaks: bool) {
        if sweeps == self.last_sweep {
            return;
        }
        self.last_sweep = sweeps;
        self.floor = floor(bins);
        let points = |level: fn(&Bin) -> u16| -> Vec<_> {
            bins.iter().map(|bin| (bin.mhz, level(bin))).filter(|point| point.1 > 0).collect()
        };
        let now = points(|bin| bin.now);
        let signals_now = signals(&now);
        let signals_before = if holds_peaks { signals(&points(|bin| bin.most)) } else { Vec::new() };

        for index in 0..self.reports.len() {
            let Report { channel, state, .. } = self.reports[index];
            let is_near = |&&(mhz, _): &&(u16, u16)| channel.mhz.abs_diff(mhz) <= NEAR_MHZ;
            let floor = self.floor.unwrap_or(u16::MAX);
            let find = |signals: &[(u16, u16)], above: u16| {
                let mut found = None;
                for &(mhz, _) in signals.iter().filter(is_near).filter(|signal| signal.1 >= floor.saturating_add(above))
                {
                    match nearest(&self.reports, mhz) {
                        Some(nearest) if nearest == channel => return Some(State::InUse),
                        other => found = other.map(State::Near),
                    }
                }
                found
            };
            let seen = find(&signals_now, if state.is_there() { LEAVE_MV } else { ENTER_MV });
            let seen = seen.unwrap_or(match find(&signals_before, ENTER_MV) {
                Some(State::InUse) => State::Earlier,
                _ => State::Clear,
            });

            let next = &mut self.next[index];
            *next = if next.0 == seen { (seen, next.1.saturating_add(1)) } else { (seen, 1) };
            let report = &mut self.reports[index];
            // Only what a signal does needs time, not a button that the pilot presses.
            if next.1 >= SWEEPS || !seen.is_there() && !state.is_there() {
                report.state = seen;
            }
            report.level = now.iter().filter(is_near).map(|point| point.1).max().unwrap_or(0);
        }
    }

    /// The strongest signal that is there now.
    pub fn strongest(&self, bins: &[Bin]) -> Option<Bin> {
        let least = self.floor?.saturating_add(LEAVE_MV);
        bins.iter().copied().filter(|bin| bin.now >= least).max_by_key(|bin| (bin.now, std::cmp::Reverse(bin.mhz)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANGES: [(u16, u16); 4] = [(5645, 5945), (5325, 5945), (5760, 5840), (5325, 5402)];
    const NOISE: u16 = 500;

    /// Some noise, and signals of so many millivolts that are gone after 14 MHz.
    fn sweep((from, to): (u16, u16), step: u16, noise: u16, signals: &[(u16, u16)]) -> Vec<Bin> {
        let level = |mhz: u16| {
            let signal = signals.iter().map(|&(center, height)| {
                u32::from(height) * u32::from(14u16.saturating_sub(center.abs_diff(mhz))) / 14
            });
            noise + (mhz * 7 % 23) + signal.max().unwrap_or(0) as u16
        };
        (from..=to).step_by(step.into()).map(|mhz| Bin { mhz, now: level(mhz), most: level(mhz) }).collect()
    }

    struct Test {
        detector: Detector,
        sweeps: u32,
    }

    impl Test {
        fn new((from, to): (u16, u16)) -> Self {
            let mut detector = Detector::new();
            detector.restart(from, to);
            Self { detector, sweeps: 0 }
        }

        fn see(&mut self, bins: &[Bin], times: u32) -> &mut Self {
            for _ in 0..times {
                self.sweeps += 1;
                self.detector.update(bins, self.sweeps, true);
            }
            self
        }

        fn state(&self, name: &str) -> State {
            self.detector.reports().iter().find(|report| report.channel.name() == name).unwrap().state
        }

        /// All that are not clear.
        fn all(&self) -> Vec<String> {
            let busy = self.detector.reports().iter().filter(|report| report.state != State::Clear);
            let text = |report: &Report| match report.state {
                State::Near(other) => format!("{} near {}", report.channel.name(), other.name()),
                state => format!("{} {state:?}", report.channel.name()),
            };
            busy.map(text).collect()
        }
    }

    const USUAL: (u16, u16) = RANGES[0];

    #[test]
    fn marked_channels() {
        let names = |(from, to)| marked(from, to).into_iter().map(Channel::name).collect::<Vec<_>>().join(" ");
        assert_eq!(names(USUAL), "R1 R2 E1 R3 F1 F2 R4 F4 R5 R6 R7 R8");
        assert_eq!(names(RANGES[1]), "L1 L2 L3 L4 L5 L6 L7 L8 R1 R2 E1 R3 F1 F2 R4 F4 R5 R6 R7 R8");
        assert_eq!(names(RANGES[2]), "F2 R4 F4 R5");
    }

    #[test]
    fn no_signal_in_any_range_with_any_step() {
        for range in RANGES {
            for step in [2, 4, 8] {
                let mut test = Test::new(range);
                assert!(test.see(&sweep(range, step, NOISE, &[]), 5).all().is_empty(), "{range:?} {step}");
            }
        }
    }

    #[test]
    fn one_signal_in_any_range_with_any_step() {
        for (range, mhz, name) in
            [(USUAL, 5880, "R7"), (RANGES[1], 5436, "L3"), (RANGES[2], 5769, "R4"), (RANGES[3], 5399, "L2")]
        {
            for step in [2, 4, 8] {
                let mut test = Test::new(range);
                test.see(&sweep(range, step, NOISE, &[(mhz, 700)]), 2);
                assert_eq!(test.state(name), State::InUse, "{range:?} {step} {:?}", test.all());
                let others = test.detector.reports().iter().filter(|report| report.state == State::InUse);
                assert_eq!(others.count(), 1);
            }
        }
    }

    #[test]
    fn a_signal_belongs_to_the_nearest_channel() {
        let mut test = Test::new(USUAL);
        test.see(&sweep(USUAL, 2, NOISE, &[(5800, 700)]), 2);
        assert_eq!(test.all(), ["F4 InUse", "R5 near F4"]);
        // Between F2 at 5760 and R4 at 5769.
        let mut test = Test::new(USUAL);
        test.see(&sweep(USUAL, 2, NOISE, &[(5767, 700)]), 2);
        assert_eq!(test.all(), ["F2 near R4", "R4 InUse"]);
    }

    #[test]
    fn two_signals_6_mhz_apart() {
        let mut test = Test::new(USUAL);
        test.see(&sweep(USUAL, 2, NOISE, &[(5801, 700), (5807, 600)]), 2);
        assert_eq!(test.all(), ["F4 InUse", "R5 InUse"]);
        // Here the sweep misses both peaks, and there is no valley left between them.
        // Nothing can tell that there are two then, but R5 is not clear either.
        let mut test = Test::new(USUAL);
        test.see(&sweep(USUAL, 2, NOISE, &[(5800, 700), (5806, 600)]), 2);
        assert_eq!(test.all(), ["F4 InUse", "R5 near F4"]);
    }

    #[test]
    fn far_from_all_channels() {
        let mut test = Test::new(USUAL);
        test.see(&sweep(USUAL, 2, NOISE, &[(5862, 700)]), 2);
        assert!(test.all().is_empty(), "{:?}", test.all());
    }

    #[test]
    fn more_noise_is_not_a_signal() {
        let mut test = Test::new(USUAL);
        test.see(&sweep(USUAL, 2, NOISE, &[(5658, 700)]), 3).see(&sweep(USUAL, 2, NOISE + 400, &[(5658, 700)]), 3);
        assert_eq!(test.all(), ["R1 InUse"]);
    }

    #[test]
    fn a_signal_comes_and_goes() {
        let (quiet, busy) = (sweep(USUAL, 2, NOISE, &[]), sweep(USUAL, 2, NOISE, &[(5880, 700)]));
        let after: Vec<_> = quiet.iter().zip(&busy).map(|(now, then)| Bin { most: then.most, ..*now }).collect();
        let mut test = Test::new(USUAL);
        assert_eq!(test.see(&quiet, 3).state("R7"), State::Clear);
        // A single sweep is not enough.
        assert_ne!(test.see(&busy, 1).state("R7"), State::InUse);
        assert_eq!(test.see(&busy, 1).state("R7"), State::InUse);
        assert_eq!(test.see(&after, 1).state("R7"), State::InUse);
        assert_eq!(test.see(&after, 1).state("R7"), State::Earlier);
        // The peaks were reset.
        assert_eq!(test.see(&quiet, 1).state("R7"), State::Clear);
        // Without peak hold, nothing was there earlier.
        let mut test = Test::new(USUAL);
        test.see(&busy, 2);
        for _ in 0..2 {
            test.sweeps += 1;
            test.detector.update(&after, test.sweeps, false);
        }
        assert_eq!(test.state("R7"), State::Clear);
    }

    /// A level between the two thresholds changes nothing.
    #[test]
    fn a_weak_signal_does_not_flicker() {
        let with = |height| sweep(USUAL, 1, NOISE, &[(5880, height)]);
        let middle = (ENTER_MV + LEAVE_MV) / 2;
        let mut test = Test::new(USUAL);
        test.see(&with(middle), 5);
        assert_eq!(test.state("R7"), State::Clear);
        test.see(&with(ENTER_MV + 40), 2);
        assert_eq!(test.state("R7"), State::InUse);
        assert_eq!(test.see(&with(middle), 5).state("R7"), State::InUse);
        // Every other sweep is not twice in a row.
        for _ in 0..5 {
            assert_eq!(test.see(&with(0), 1).see(&with(middle), 1).state("R7"), State::InUse);
        }
    }

    #[test]
    fn nothing_measured() {
        let missing: Vec<_> = sweep(USUAL, 2, NOISE, &[]).iter().map(|bin| Bin { now: 0, most: 0, ..*bin }).collect();
        for bins in [&missing[..], &[]] {
            let mut test = Test::new(USUAL);
            assert!(test.see(bins, 3).all().is_empty());
            assert_eq!(test.detector.floor, None);
            assert!(test.detector.strongest(bins).is_none());
        }
        // Some of them.
        let mut some = sweep(USUAL, 2, NOISE, &[(5880, 700)]);
        some.iter_mut().step_by(3).for_each(|bin| (bin.now, bin.most) = (0, 0));
        assert_eq!(Test::new(USUAL).see(&some, 2).state("R7"), State::InUse);
    }

    #[test]
    fn strongest_of_two() {
        let bins = sweep(USUAL, 1, NOISE, &[(5658, 500), (5880, 700)]);
        let mut test = Test::new(USUAL);
        test.see(&bins, 1);
        assert_eq!(test.detector.strongest(&bins).unwrap().mhz, 5880);
    }
}
