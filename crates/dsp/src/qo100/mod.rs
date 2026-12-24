// SPDX-License-Identifier: MPL-2.0

//! Watches the narrow band transponder of the satellite QO-100 while somebody listens to it.
//!
//! The converter (LNB) at the dish turns 10 GHz into something a radio can receive, and drifts by many kHz while doing
//! so. The beacon in the middle of the transponder is on an exact frequency, so where it arrives tells the drift.
//! It is also the limit: no station may be stronger. LEILA, a guard on the ground, puts a siren on those that are.
//!
//! All of it works on blocks of samples that are transformed at once, from which narrow channels are cut out.

mod beacon;
mod channel;
mod siren;
pub mod test_signal;

use std::collections::VecDeque;

use crate::{Complex32, power_db};
use beacon::Finder;
use channel::{Blocks, NARROW};
pub use siren::Siren;

/// The channel a station is listened to on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Heard {
    /// Middle of the reception in Hz.
    pub frequency: f64,
    /// Edges of the channel relative to it in Hz.
    pub edges: (f32, f32),
}

/// What is known about the beacon.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Lock {
    #[default]
    Searching,
    /// Followed. Where it arrives, in Hz.
    Locked(f64),
    /// It was there until a moment ago. Where it was last; meanwhile it is searched.
    Lost(f64),
    /// The radio does not receive the part of the band where the beacon is expected.
    OutOfBand,
}

impl Lock {
    /// Where the beacon arrives, or did last.
    pub fn frequency(self) -> Option<f64> {
        match self {
            Lock::Locked(hz) | Lock::Lost(hz) => Some(hz),
            Lock::Searching | Lock::OutOfBand => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Report {
    pub lock: Lock,
    /// Strength of the beacon above the noise in 2.7 kHz, in dB, while it is locked.
    pub beacon_db: Option<f32>,
    /// The highest level of the last second on the listened channel compared with the beacon, in dB.
    /// Above 0 a station is stronger than allowed.
    pub over_beacon_db: Option<f32>,
    /// The two tones of the siren while it is heard on the listened channel, in Hz from the middle of the reception.
    pub siren: Option<[f32; 2]>,
}

/// Blocks looked at together to find or follow the beacon, a third to half a second.
const TOGETHER: usize = 4;
/// Without the beacon for this many seconds it counts as lost.
const PATIENCE: f32 = 3.0;
/// Seconds after a change of the band in which samples of the old one may still arrive, which would mislead.
const SETTLE: f64 = 0.8;
/// No converter that is of any use is further off than this in Hz.
const FARTHEST: f64 = 800e3;
/// Two sightings this close in Hz are the same beacon.
const SAME: f64 = 150.0;
/// The channel follows small steps in tuning only when they add up to this, because a new one has to listen anew.
const STEP: f64 = 300.0;

pub struct Watch {
    blocks: Blocks,
    finder: Finder,
    /// Middle of the received band in Hz.
    center: f64,
    /// Where the beacon would arrive without any drift.
    expected: f64,
    spectra: VecDeque<Vec<Complex32>>,
    /// Blocks since the start, which gives the channels their phase.
    count: usize,
    waited: usize,
    /// Blocks to let pass before the beacon is looked for.
    settling: usize,
    /// A first sighting that has to be confirmed.
    sighting: Option<f64>,
    /// Blocks since the beacon was seen.
    unseen: usize,
    /// Power of the beacon and of the noise per Hz.
    strength: Option<(f32, f32)>,
    heard: Option<(Heard, Siren)>,
    report: Report,
}

impl Watch {
    /// `expected` is where the beacon would arrive without any drift, in Hz like `center`, the middle of the band.
    pub fn new(sample_rate: u32, center: f64, expected: f64) -> Self {
        let mut watch = Self {
            blocks: Blocks::new(sample_rate),
            finder: Finder::new(),
            center,
            expected,
            spectra: VecDeque::new(),
            count: 0,
            waited: 0,
            settling: 0,
            sighting: None,
            unseen: 0,
            strength: None,
            heard: None,
            report: Report::default(),
        };
        watch.set_center(center);
        watch
    }

    pub fn report(&self) -> Report {
        self.report
    }

    /// Starts anew in another band; the beacon stays known, because the drift does not change with it.
    pub fn set_center(&mut self, center: f64) {
        self.center = center;
        self.interrupt();
        self.settling = (SETTLE / self.blocks.seconds()).ceil() as usize;
        self.report.lock = match self.report.lock {
            Lock::Locked(hz) | Lock::Lost(hz) => Lock::Lost(hz),
            _ if self.reaches(self.expected) => Lock::Searching,
            _ => Lock::OutOfBand,
        };
    }

    /// Forgets the samples, for example while the radio is still changing its frequency.
    pub fn interrupt(&mut self) {
        self.blocks.reset();
        self.spectra.clear();
        self.sighting = None;
        self.report.over_beacon_db = None;
        self.report.siren = None;
        if let Some((_, siren)) = &mut self.heard {
            siren.reset();
        }
    }

    /// The channel to compare with the beacon and to listen for the siren on.
    pub fn listen(&mut self, new: Option<Heard>) {
        let same = match (&self.heard, &new) {
            (Some((old, _)), Some(new)) => {
                old.edges == new.edges && (old.frequency - new.frequency).abs() < STEP
            }
            (old, new) => old.is_none() && new.is_none(),
        };
        if !same {
            self.heard = new.map(|n| (n, Siren::new(self.blocks.narrow_rate(), n.edges)));
            self.report.siren = None;
            self.report.over_beacon_db = None;
        }
    }

    fn reaches(&self, hz: f64) -> bool {
        (hz - self.center).abs() < self.blocks.rate() * 0.47
    }

    pub fn process(&mut self, samples: &[Complex32]) {
        self.blocks.push(samples);
        while let Some(spectrum) = self.blocks.next() {
            self.count += 1;
            self.listen_to(&spectrum);
            if self.spectra.len() == TOGETHER {
                self.spectra.pop_front();
            }
            self.spectra.push_back(spectrum);
            self.waited += 1;
            self.unseen += 1;
            if self.settling > 0 {
                self.settling -= 1;
                continue;
            }
            if self.spectra.len() == TOGETHER && self.waited >= TOGETHER {
                self.waited = 0;
                self.look();
            }
        }
    }

    /// The channel of the station.
    fn listen_to(&mut self, spectrum: &[Complex32]) {
        let Some((heard, siren)) = &mut self.heard else {
            return;
        };
        let offset = heard.frequency - self.center;
        if offset.abs() > self.blocks.rate() * 0.47 {
            self.report.siren = None;
            self.report.over_beacon_db = None;
            return;
        }
        let (channel, middle) = self.blocks.cut(spectrum, offset, self.count);
        siren.process(&channel, (offset - middle) as f32);
        self.report.siren = siren.heard();
        self.report.over_beacon_db = self.strength.map(|(beacon, noise)| {
            let signal = siren.peak() - noise * (heard.edges.1 - heard.edges.0);
            // Below that it is only noise.
            power_db((signal / beacon).max(1e-3))
        });
    }

    /// One channel through the last blocks, and where its middle is relative to the band.
    fn channel(&self, offset: f64) -> (Vec<Complex32>, f64) {
        let mut all = Vec::with_capacity(TOGETHER * NARROW);
        let mut middle = 0.0;
        for (i, spectrum) in self.spectra.iter().enumerate() {
            let (part, at) = self.blocks.cut(spectrum, offset, self.count + i);
            all.extend(part);
            middle = at;
        }
        (all, middle)
    }

    /// Looks for the beacon, first where it was.
    fn look(&mut self) {
        let last = self.report.lock.frequency().or(self.sighting);
        let mut found = last.and_then(|hz| self.examine(hz - self.center));
        let locked = matches!(self.report.lock, Lock::Locked(_));
        if found.is_none() && !locked {
            found = self.search();
        }
        match found {
            Some(seen) => {
                let hz = self.center + seen.offset;
                // Either where it was, or confirmed at a new place.
                let mut known = [self.report.lock.frequency(), self.sighting]
                    .into_iter()
                    .flatten();
                match known.find(|k| (k - hz).abs() < SAME) {
                    Some(known) => {
                        // Averages out the noise, but follows a converter that warms up.
                        let hz = match locked {
                            true => known + (hz - known) * 0.4,
                            false => hz,
                        };
                        self.report.lock = Lock::Locked(hz);
                        self.sighting = None;
                    }
                    None => self.sighting = Some(hz),
                }
                if matches!(self.report.lock, Lock::Locked(_)) {
                    self.unseen = 0;
                    let new = (seen.power, seen.noise);
                    let (power, noise) = self.strength.unwrap_or(new);
                    let strength = (power + (new.0 - power) * 0.2, noise + (new.1 - noise) * 0.2);
                    self.strength = Some(strength);
                    self.report.beacon_db = Some(power_db(strength.0 / (strength.1 * 2700.0)));
                }
            }
            None => {
                self.sighting = None;
                let patience = (PATIENCE as f64 / self.blocks.seconds()) as usize;
                if let Lock::Locked(hz) = self.report.lock
                    && self.unseen > patience
                {
                    self.report.lock = Lock::Lost(hz);
                }
            }
        }
        if !matches!(self.report.lock, Lock::Locked(_)) {
            self.strength = None;
            self.report.beacon_db = None;
        }
    }

    fn examine(&self, offset: f64) -> Option<beacon::Seen> {
        if offset.abs() > self.blocks.rate() * 0.49 {
            return None;
        }
        let (channel, middle) = self.channel(offset);
        let seen = self.finder.examine(
            &channel,
            self.blocks.narrow_rate(),
            (offset - middle) as f32,
        )?;
        Some(beacon::Seen {
            offset: seen.offset + middle,
            ..seen
        })
    }

    /// Looks at everything in the band that stands out.
    fn search(&self) -> Option<beacon::Seen> {
        beacon::candidates(&self.spectra, self.blocks.rate())
            .into_iter()
            .filter(|offset| (self.center + offset - self.expected).abs() < FARTHEST)
            .filter_map(|offset| self.examine(offset))
            .max_by(|a, b| a.fit.total_cmp(&b.fit))
    }
}

#[cfg(test)]
mod tests {
    use super::test_signal::{Station, Transponder};
    use super::*;

    const EXPECTED: f64 = 739_750_000.0;
    const CENTER: f64 = 739_700_000.0;

    fn run(watch: &mut Watch, sky: &mut Transponder, seconds: f64) {
        for _ in 0..(seconds * sky.rate() / 65_536.0).ceil() as usize {
            watch.process(&sky.block(65_536));
        }
    }

    fn error(watch: &Watch, drift: f64) -> f64 {
        match watch.report().lock {
            Lock::Locked(hz) => (hz - EXPECTED - drift).abs(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn finds_the_beacon_wherever_the_converter_has_drifted() {
        for (rate, drift) in [
            (2_400_000, 0.0),
            (2_400_000, 31_234.5),
            (2_400_000, -612_345.0),
            (1_920_000, 87_000.0),
            (960_000, -23_456.7),
        ] {
            let mut sky = Transponder::new(rate, EXPECTED - CENTER + drift, 45.0);
            sky.crowd();
            let mut watch = Watch::new(rate, CENTER, EXPECTED);
            run(&mut watch, &mut sky, 2.4);
            assert!(error(&watch, drift) < 3.0, "{rate} {drift}");
            let level = watch.report().beacon_db.unwrap();
            assert!((level - 10.7).abs() < 1.0, "{level}");
        }
    }

    #[test]
    fn follows_the_drift_and_a_weak_beacon() {
        let mut sky = Transponder::new(960_000, EXPECTED - CENTER + 5_000.0, 38.0);
        sky.creep = 8.0;
        let mut watch = Watch::new(960_000, CENTER, EXPECTED);
        run(&mut watch, &mut sky, 6.0);
        let error = error(&watch, 5_000.0 + 8.0 * sky.seconds());
        assert!(error < 20.0, "{error}");
    }

    #[test]
    fn takes_nothing_else_for_the_beacon() {
        let mut sky = Transponder::new(960_000, EXPECTED - CENTER, 45.0);
        sky.crowd();
        sky.beacon = false;
        let mut watch = Watch::new(960_000, CENTER, EXPECTED);
        for _ in 0..8 {
            run(&mut watch, &mut sky, 1.0);
            assert_eq!(watch.report().lock, Lock::Searching);
        }
    }

    #[test]
    fn keeps_the_drift_when_the_beacon_is_gone_and_finds_it_again() {
        let mut sky = Transponder::new(960_000, EXPECTED - CENTER + 9_000.0, 45.0);
        let mut watch = Watch::new(960_000, CENTER, EXPECTED);
        run(&mut watch, &mut sky, 2.8);
        sky.beacon = false;
        run(&mut watch, &mut sky, 2.0);
        assert!(error(&watch, 9_000.0) < 3.0, "a short gap is no loss");
        run(&mut watch, &mut sky, 2.5);
        let lock = watch.report().lock;
        assert!(matches!(lock, Lock::Lost(hz) if (hz - EXPECTED - 9_000.0).abs() < 3.0));
        assert_eq!(watch.report().beacon_db, None);
        // Somebody has bumped into the dish, and the converter is colder now.
        sky.beacon = true;
        sky.offset -= 20_000.0;
        run(&mut watch, &mut sky, 2.5);
        assert!(error(&watch, -11_000.0) < 3.0);
    }

    #[test]
    fn says_when_the_beacon_is_out_of_the_band() {
        let mut watch = Watch::new(960_000, CENTER + 2e6, EXPECTED);
        assert_eq!(watch.report().lock, Lock::OutOfBand);
        watch.set_center(CENTER);
        assert_eq!(watch.report().lock, Lock::Searching);
    }

    #[test]
    fn compares_a_station_with_the_beacon_and_hears_the_siren() {
        for (rate, over) in [(960_000, -10.0), (2_400_000, 4.0)] {
            let mut sky = Transponder::new(rate, EXPECTED - CENTER, 45.0);
            sky.station = Some(Station {
                offset: 60_000.0,
                over_beacon_db: over,
                siren: None,
            });
            let mut watch = Watch::new(rate, CENTER, EXPECTED);
            watch.listen(Some(Heard {
                frequency: EXPECTED + 60_000.0,
                edges: (-500.0, 3200.0),
            }));
            run(&mut watch, &mut sky, 6.0);
            let report = watch.report();
            let level = report.over_beacon_db.unwrap();
            assert!((level - over).abs() < 3.0, "{level} instead of {over}");
            assert_eq!(report.siren, None);
            sky.station.as_mut().unwrap().siren = Some((1100.0, 1700.0, 0.2));
            run(&mut watch, &mut sky, 3.0);
            let [low, high] = watch.report().siren.expect("siren");
            assert!((low - 1100.0).abs() < 60.0 && (high - 1700.0).abs() < 60.0);
            sky.station.as_mut().unwrap().siren = None;
            run(&mut watch, &mut sky, 3.0);
            assert_eq!(watch.report().siren, None);
        }
    }
}
