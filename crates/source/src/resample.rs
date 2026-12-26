// SPDX-License-Identifier: MPL-2.0

//! Changes the sample rate by any fraction.

use std::f64::consts::PI;

use num_complex::Complex32;

/// Length of the filter in samples of the lower rate.
const TAPS: f64 = 64.0;
/// Shape of the window for 80 dB between what is kept and what is not.
const BETA: f64 = 7.86;

/// Makes `up` samples of every `down`. What does not fit into the lower rate is filtered out.
pub(crate) struct Resampler {
    up: usize,
    down: usize,
    /// One filter for each position between two samples, one after the other.
    filters: Vec<f32>,
    taps: usize,
    /// Which of them is next.
    phase: usize,
    /// Samples that are needed again.
    kept: Vec<Complex32>,
}

impl Resampler {
    pub fn new(from: u64, to: u64) -> Self {
        let common = gcd(from, to);
        let (up, down) = ((to / common) as usize, (from / common) as usize);
        // In parts of the old rate.
        let lower = (up as f64 / down as f64).min(1.0);
        let taps = (TAPS / lower).ceil() as usize;
        // The filter ends where the lower rate does.
        let edge = lower * (0.5 - 2.5 / TAPS);
        let middle = taps as f64 / 2.0;
        let mut filters = Vec::with_capacity(up * taps);
        for phase in 0..up {
            let late = phase as f64 / up as f64;
            // The newest sample is the last one.
            let filter: Vec<f64> = (0..taps)
                .map(|i| {
                    let t = i as f64 + 1.0 - middle - late;
                    2.0 * edge * sinc(2.0 * edge * t) * window(t / middle)
                })
                .collect();
            let sum: f64 = filter.iter().sum();
            filters.extend(filter.iter().map(|x| (x / sum) as f32));
        }
        Self {
            up,
            down,
            filters,
            taps,
            phase: 0,
            kept: vec![Complex32::ZERO; taps - 1],
        }
    }

    /// Adds the new samples to `output`.
    pub fn process(&mut self, input: &[Complex32], output: &mut Vec<Complex32>) {
        if self.up == self.down {
            output.extend_from_slice(input);
            return;
        }
        self.kept.extend_from_slice(input);
        let mut at = 0;
        while at + self.taps <= self.kept.len() {
            let filter = &self.filters[self.phase * self.taps..][..self.taps];
            let samples = &self.kept[at..at + self.taps];
            let sum = samples
                .iter()
                .zip(filter)
                .fold(Complex32::ZERO, |sum, (x, k)| sum + x * k);
            output.push(sum);
            self.phase += self.down;
            at += self.phase / self.up;
            self.phase %= self.up;
        }
        // It may go on behind the end of what has arrived, but never by a whole filter.
        self.kept.drain(..at.min(self.kept.len()));
    }
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// The Kaiser window from -1 to 1.
fn window(x: f64) -> f64 {
    if x.abs() > 1.0 {
        return 0.0;
    }
    bessel(BETA * (1.0 - x * x).sqrt()) / bessel(BETA)
}

/// The modified Bessel function of order zero.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: f64, hz: f64, count: usize) -> Vec<Complex32> {
        let turn = |i: usize| (i as f64 * hz / rate).fract() * 2.0 * PI;
        (0..count)
            .map(|i| Complex32::new(turn(i).cos() as f32, turn(i).sin() as f32))
            .collect()
    }

    /// Level of a tone after the change, and of everything else, in dB.
    fn measured(from: u64, to: u64, hz: f64) -> (f64, f64) {
        let mut resampler = Resampler::new(from, to);
        let mut output = Vec::new();
        // In blocks of an odd size, as they come from a network.
        for block in tone(from as f64, hz, from as usize / 20).chunks(1237) {
            resampler.process(block, &mut output);
        }
        let expected = to as f64 / 20.0;
        assert!((output.len() as f64 - expected).abs() < 100.0);
        let output = &output[200..];
        let wanted = tone(to as f64, hz, output.len());
        let count = output.len() as f64;
        let both = || output.iter().zip(&wanted);
        // With f32 the sum of so many numbers is not exact enough.
        let same = both().fold((0.0, 0.0), |sum, (a, b)| {
            let turned = a * b.conj();
            (sum.0 + f64::from(turned.re), sum.1 + f64::from(turned.im))
        });
        let same = Complex32::new((same.0 / count) as f32, (same.1 / count) as f32);
        let rest: f64 = both()
            .map(|(a, b)| f64::from((a - b * same).norm_sqr()))
            .sum();
        let db = |x: f64| 10.0 * x.max(1e-12).log10();
        (db(f64::from(same.norm_sqr())), db(rest / count))
    }

    #[test]
    fn keeps_the_band_and_nothing_else() {
        for (from, to) in [
            (2_500_000, 2_400_000),
            (768_000, 720_000),
            (600_000, 720_000),
            (737_500, 720_000),
            (300_000, 480_000),
            (1_200_000, 1_200_000),
        ] {
            let lower = from.min(to) as f64;
            for part in [-0.42, -0.1, 0.0, 0.2, 0.42] {
                let (level, rest) = measured(from, to, lower * part);
                assert!(level.abs() < 0.2, "{from} to {to} at {part}: {level}");
                assert!(rest < -70.0, "{from} to {to} at {part}: {rest}");
            }
        }
        // It would appear at another place.
        let (_, rest) = measured(2_500_000, 2_400_000, 1_220_000.0);
        assert!(rest < -55.0, "{rest}");
    }
}
