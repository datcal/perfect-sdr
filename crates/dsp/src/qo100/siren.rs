// SPDX-License-Identifier: MPL-2.0

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::Arc;

use rustfft::{Fft, FftPlanner};

use crate::{Complex32, power_db};

/// Samples of one look at the channel, about 30 ms, and from one to the next.
const SIZE: usize = 256;
const HOP: usize = SIZE / 2;
/// Seconds listened to at once.
const MEMORY: f32 = 3.6;
/// Time in seconds after which the siren repeats.
const PERIOD: (f32, f32) = (0.2, 1.0);
/// It has to be heard this often, because a voice can repeat itself once or twice by chance.
const TIMES: f32 = 3.5;
/// How well a tone has to repeat, 0 to 1. A voice on top of the siren spoils some of it.
const REPEATS: f32 = 0.6;
/// Most other parts of the channel that may repeat like the tones.
const OTHERS: usize = 3;
/// How much weaker than everything in the channel a tone may be, in dB. The siren is about as strong as the beacon, so
/// something fainter is only a trace of another signal.
const FAINT: f32 = 13.0;
/// Least distance of the two tones in Hz.
const APART: f32 = 120.0;
/// Seconds the siren counts as heard after the last sign of it.
const HOLD: f32 = 0.5;

/// Hears LEILA: two tones that take turns, always equally long.
///
/// Neither the pitch of the tones nor their length is published, so both are left open. What the siren lies on, a
/// voice for example, does not repeat itself for seconds; Morse code and data do not either.
pub struct Siren {
    rate: f32,
    edges: (f32, f32),
    fft: Arc<dyn Fft<f32>>,
    pending: Vec<Complex32>,
    /// Levels of the bins in dB, one line for each look.
    lines: VecDeque<Vec<f32>>,
    /// Power in the whole channel for each look of the last second.
    powers: VecDeque<f32>,
    /// The tones and how many looks ago they were last recognized.
    heard: Option<([f32; 2], usize)>,
}

impl Siren {
    /// `edges` are those of the channel in Hz from the middle of the reception.
    pub fn new(rate: f32, edges: (f32, f32)) -> Self {
        Self {
            rate,
            edges,
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            pending: Vec::new(),
            lines: VecDeque::new(),
            powers: VecDeque::new(),
            heard: None,
        }
    }

    pub fn reset(&mut self) {
        self.pending.clear();
        self.lines.clear();
        self.powers.clear();
        self.heard = None;
    }

    fn looks(&self, seconds: f32) -> usize {
        (seconds * self.rate / HOP as f32).round() as usize
    }

    fn bin(&self, hz: f32) -> i64 {
        (hz * SIZE as f32 / self.rate).round() as i64
    }

    /// The highest power in the channel during the last second.
    pub fn peak(&self) -> f32 {
        self.powers.iter().copied().fold(0.0, f32::max)
    }

    /// The two tones in Hz from the middle of the reception, the lower one first.
    pub fn heard(&self) -> Option<[f32; 2]> {
        self.heard.map(|h| h.0)
    }

    /// Adds samples of the channel, in which the middle of the reception is at `middle` Hz.
    pub fn process(&mut self, samples: &[Complex32], middle: f32) {
        self.pending.extend_from_slice(samples);
        let (low, high) = (
            self.bin(self.edges.0 + middle),
            self.bin(self.edges.1 + middle),
        );
        let mut looks = 0;
        while self.pending.len() >= SIZE {
            // The window has a power of 3/8.
            let scale = 1.0 / (SIZE as f32 * SIZE as f32 * 0.375);
            let mut block: Vec<Complex32> = self.pending[..SIZE]
                .iter()
                .enumerate()
                .map(|(i, x)| x * (0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos()))
                .collect();
            self.pending.drain(..HOP);
            self.fft.process(&mut block);
            let line: Vec<f32> = (low..=high)
                .map(|bin| block[bin.rem_euclid(SIZE as i64) as usize].norm_sqr() * scale)
                .collect();
            if self.powers.len() >= self.looks(1.0) {
                self.powers.pop_front();
            }
            self.powers.push_back(line.iter().sum());
            // The number of bins can change by one when the reception moves a little.
            if self.lines.front().is_some_and(|l| l.len() != line.len()) {
                self.lines.clear();
            }
            if self.lines.len() >= self.looks(MEMORY) {
                self.lines.pop_front();
            }
            self.lines
                .push_back(line.into_iter().map(power_db).collect());
            looks += 1;
        }
        if looks == 0 {
            return;
        }
        match self.recognize() {
            Some(tones) => self.heard = Some((tones, 0)),
            None => {
                let hold = self.looks(HOLD);
                self.heard = self
                    .heard
                    .map(|(tones, ago)| (tones, ago + looks))
                    .filter(|h| h.1 < hold);
            }
        }
    }

    fn recognize(&self) -> Option<[f32; 2]> {
        // A second and a half has to be enough for a fast siren, because it is a request to stop.
        let least = self.looks(1.5);
        let (whole, lines) = (self.lines.len(), &self.lines);
        [least, self.looks(2.4), self.looks(MEMORY)]
            .into_iter()
            .filter(|count| *count <= whole)
            .find_map(|count| self.recognize_in(&lines.range(whole - count..).collect::<Vec<_>>()))
    }

    fn recognize_in(&self, lines: &[&Vec<f32>]) -> Option<[f32; 2]> {
        let count = lines.len();
        // The mean power of the channel, and what each bin reaches for a quarter of the time.
        let linear = |db: f32| 10f32.powf(db / 10.0);
        let sum: f32 = lines
            .iter()
            .flat_map(|l| l.iter())
            .map(|x| linear(*x))
            .sum();
        let least = power_db(sum / count as f32) - FAINT;
        let is_loud = |bin: usize| lines.iter().filter(|l| l[bin] > least).count() * 4 >= count;
        // Each bin through time, around its mean and with a power of 1.
        let bins: Vec<Option<Vec<f32>>> = (0..lines[0].len())
            .map(|bin| {
                if !is_loud(bin) {
                    return None;
                }
                let mean = lines.iter().map(|l| l[bin]).sum::<f32>() / count as f32;
                let mut course: Vec<f32> = lines.iter().map(|l| l[bin] - mean).collect();
                let power = course.iter().map(|x| x * x).sum::<f32>() / count as f32;
                // A tone that comes and goes changes the level more than noise does, which has 5.6 dB.
                (power > 6.5 * 6.5).then(|| {
                    let scale = power.sqrt().recip();
                    course.iter_mut().for_each(|x| *x *= scale);
                    course
                })
            })
            .collect();
        let alike = |a: &[f32], b: &[f32]| {
            a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>() / a.len().min(b.len()) as f32
        };
        let apart = self.bin(APART) as usize;
        let longest = self.looks(PERIOD.1).min((count as f32 / TIMES) as usize);
        let mut best: Option<(f32, usize, usize)> = None;
        for period in self.looks(PERIOD.0)..=longest {
            // Which bins repeat after this time and are the opposite after half of it?
            // Those that repeat otherwise are too many in a picture, whose lines are alike.
            let mut others: Vec<usize> = Vec::new();
            let good: Vec<(usize, f32, &Vec<f32>)> = bins
                .iter()
                .enumerate()
                .filter_map(|(bin, course)| {
                    let course = course.as_ref()?;
                    let again = alike(course, &course[period..]);
                    if again < REPEATS {
                        return None;
                    }
                    let opposite = -alike(course, &course[period / 2..]);
                    // The other way around it is a click whenever the tones change.
                    if opposite > -0.2 {
                        others.push(bin);
                    }
                    (opposite > REPEATS * 0.8).then_some((bin, again + opposite, course))
                })
                .collect();
            for (i, a) in good.iter().enumerate() {
                for b in good[i + 1..].iter().filter(|b| b.0 >= a.0 + apart) {
                    let beside = |bin: &&usize| bin.abs_diff(a.0) > 4 && bin.abs_diff(b.0) > 4;
                    if others.iter().filter(beside).count() > OTHERS {
                        continue;
                    }
                    // While one is there, the other is not.
                    let turns = -alike(a.2, b.2);
                    let score = a.1 + b.1 + turns;
                    if turns > REPEATS && best.is_none_or(|b| score > b.0) {
                        best = Some((score, a.0, b.0));
                    }
                }
            }
        }
        let (_, low, high) = best?;
        // Both are tones: most of the power near each is in a few bins.
        let hz = |bin: usize| self.edges.0 + bin as f32 * self.rate / SIZE as f32;
        let loudest = |near: usize| {
            let range = near.saturating_sub(3)..(near + 4).min(bins.len());
            range.max_by(|a, b| {
                let level = |bin: usize| lines.iter().map(|l| l[bin]).sum::<f32>();
                level(*a).total_cmp(&level(*b))
            })
        };
        Some([hz(loudest(low)?), hz(loudest(high)?)])
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_signal::{Noise, Voice, siren};
    use super::*;
    use crate::sstv;

    const RATE: f32 = 7500.0;
    const EDGES: (f32, f32) = (-500.0, 3200.0);

    /// Seconds until the siren is heard in what `signal` makes for each sample, with noise 20 dB below 1 in 2.7 kHz.
    fn listen(seconds: f32, mut signal: impl FnMut(f32) -> Complex32) -> Option<f32> {
        let mut noise = Noise::new(7);
        let mut ear = Siren::new(RATE, EDGES);
        let level = (0.01 * RATE / 2700.0).sqrt();
        for block in 0..(seconds * RATE) as usize / 750 {
            let samples: Vec<Complex32> = (0..750)
                .map(|i| signal((block * 750 + i) as f32 / RATE) + noise.sample() * level)
                .collect();
            ear.process(&samples, 0.0);
            if ear.heard().is_some() {
                return Some((block + 1) as f32 * 750.0 / RATE);
            }
        }
        None
    }

    #[test]
    fn hears_sirens_of_all_kinds() {
        for (low, high, length) in [
            (1050.0, 1650.0, 0.2),
            (600.0, 900.0, 0.125),
            (-300.0, 300.0, 0.2),
            (800.0, 2400.0, 0.35),
            (1000.0, 1250.0, 0.5),
        ] {
            let time = listen(5.0, |t| siren(t, low, high, length));
            let most = if length > 0.25 { 3.8 } else { 1.8 };
            assert!(
                time.is_some_and(|t| t < most),
                "{low} {high} {length}: {time:?}"
            );
        }
    }

    #[test]
    fn hears_the_siren_on_top_of_a_voice() {
        for seed in 0..6 {
            // The station is as strong as the beacon or stronger, and it goes on talking.
            let mut voice = Voice::new(seed);
            let time = listen(6.0, |t| {
                voice.next(t, RATE) * 1.4 + siren(t, 1050.0, 1650.0, 0.2)
            });
            assert!(time.is_some_and(|t| t < 4.0), "{seed}: {time:?}");
        }
    }

    #[test]
    fn takes_no_voice_for_the_siren() {
        assert_eq!(listen(20.0, |_| Complex32::default()), None, "noise");
        for seed in 0..12 {
            let mut voice = Voice::new(seed);
            assert_eq!(listen(60.0, |t| voice.next(t, RATE)), None, "voice {seed}");
        }
    }

    #[test]
    fn takes_no_picture_for_the_siren() {
        for mode in [
            sstv::Mode::Robot36,
            sstv::Mode::Robot72,
            sstv::Mode::Martin1,
            sstv::Mode::Scottie1,
            sstv::Mode::ScottieDx,
            sstv::Mode::Pd120,
            sstv::Mode::Pd180,
        ] {
            let sound = sstv::test_signal::sound(mode, &sstv::test_signal::picture(mode), 0.0, 0.0);
            let picture = |t: f32| {
                let at = (t * crate::AUDIO_RATE as f32) as usize;
                // Only one side of the sound, as USB sends it.
                Complex32::new(sound[at], sound[at + 6]) * 2.0
            };
            assert_eq!(listen(35.0, picture), None, "{mode:?}");
        }
    }

    #[test]
    fn takes_no_code_or_data_for_the_siren() {
        let tone = |t: f32, hz: f32| Complex32::from_polar(1.0, (TAU * hz * t) % TAU);
        // VVV and a callsign: 1 is a sign, 0 a pause.
        let code = b"1010101110001010101110001010101110000000\
            111010101000101110001110101110100010111010001110101110100000000";
        let on = |t: f32, dot: f32| code[(t / dot) as usize % code.len()] == b'1';
        for dot in [0.1, 0.06] {
            let morse = |t| {
                if on(t, dot) {
                    tone(t, 700.0)
                } else {
                    tone(t, 0.0) * 0.0
                }
            };
            assert_eq!(listen(30.0, morse), None, "Morse code {dot}");
            // The beacons at the edges change their frequency instead of pausing.
            let shifted = |t| tone(t, if on(t, dot) { 1000.0 } else { 600.0 });
            assert_eq!(listen(30.0, shifted), None, "shifted Morse code {dot}");
        }
        // Eight tones that change every 160 ms, as in FT8.
        let mut random = Noise::new(3);
        let tones: Vec<f32> = (0..400)
            .map(|_| 1500.0 + 6.25 * (random.uniform() * 8.0).floor())
            .collect();
        assert_eq!(listen(30.0, |t| tone(t, tones[(t / 0.16) as usize])), None);
        // Radio teletype.
        let bits: Vec<bool> = (0..2000).map(|_| random.uniform() < 0.5).collect();
        let teletype = |t: f32| {
            tone(
                t,
                if bits[(t / 0.022) as usize] {
                    2125.0
                } else {
                    2295.0
                },
            )
        };
        assert_eq!(listen(30.0, teletype), None);
        // A tone that is only switched on and off.
        let beeps = |t: f32| tone(t, 1000.0) * if t % 0.4 < 0.2 { 1.0 } else { 0.0 };
        assert_eq!(listen(20.0, beeps), None);
    }
}
