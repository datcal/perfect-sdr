// SPDX-License-Identifier: MPL-2.0

//! Tones, and where the lines of a picture are.

use std::f64::consts::TAU;

use num_complex::Complex32;

/// Rate of the signal the decoder works with, in Hz.
pub const RATE: f64 = 12_000.0;
/// The tone in the middle of all, which is at zero in that signal.
pub const MIDDLE: f64 = 1700.0;

/// Samples in this many ms.
pub fn samples(ms: f64) -> f64 {
    ms * RATE / 1000.0
}

/// How much the signal turns in `lag` samples, and how alike it stays.
pub fn slip(signal: &[Complex32], lag: usize) -> Complex32 {
    signal
        .iter()
        .zip(&signal[lag.min(signal.len())..])
        .map(|(a, b)| b * a.conj())
        .sum()
}

/// The tone in Hz that turns like this in `lag` samples.
pub fn frequency(slip: Complex32, lag: usize) -> f64 {
    slip.arg() as f64 * RATE / TAU / lag as f64 + MIDDLE
}

/// Part of the signal that is this tone, from 0 to 1.
pub fn power(signal: &[Complex32], tone: f64) -> f32 {
    let step = -TAU * (tone - MIDDLE) / RATE;
    let step = Complex32::new(step.cos() as f32, step.sin() as f32);
    let mut turn = Complex32::new(1.0, 0.0);
    let (mut sum, mut energy) = (Complex32::default(), 0.0);
    for x in signal {
        sum += x * turn;
        turn *= step;
        energy += x.norm_sqr();
    }
    if energy < 1e-12 {
        return 0.0;
    }
    sum.norm_sqr() / (energy * signal.len() as f32)
}

/// A pulse that was found.
#[derive(Clone, Copy, Debug)]
pub struct Pulse {
    /// Where it starts, in samples.
    pub at: f64,
    /// From 0 to 1, see [`power`].
    pub strength: f32,
}

/// Finds the pulse of `length` samples closest to `near`, at most `reach` samples away.
pub fn pulse(
    signal: &[Complex32],
    near: f64,
    reach: usize,
    length: usize,
    tone: f64,
) -> Option<Pulse> {
    const STEP: usize = 2;
    let half = length / 2 / STEP;
    let edge = reach + half * STEP;
    let from = (near.round() as usize).checked_sub(edge)?;
    let to = from + 2 * edge;
    if to + length > signal.len() {
        return None;
    }
    let strengths: Vec<f32> = (from..=to)
        .step_by(STEP)
        .map(|at| power(&signal[at..at + length], tone))
        .collect();
    let inner = half..strengths.len() - half;
    let peak = inner.max_by(|a, b| strengths[*a].total_cmp(&strengths[*b]))?;
    // The peak is flat, but the slopes on both sides of it are steep: it is where both are equally high.
    let tilt = |i: usize| Some(strengths.get(i + half)? - strengths.get(i.checked_sub(half)?)?);
    let mut at = peak as f64;
    for i in peak.saturating_sub(half / 2)..peak + half / 2 {
        if let (Some(a), Some(b)) = (tilt(i), tilt(i + 1))
            && a >= 0.0
            && b < 0.0
        {
            let zero = i as f64 + (a / (a - b)) as f64;
            if at == peak as f64 || (zero - peak as f64).abs() < (at - peak as f64).abs() {
                at = zero;
            }
        }
    }
    Some(Pulse {
        at: from as f64 + at * STEP as f64,
        strength: strengths[peak],
    })
}

/// Where the lines start, as found out from their pulses: evenly spaced, except where samples were lost.
#[derive(Clone, Debug)]
pub struct Course {
    /// Start of the first line and time between two of them, in samples.
    first: f64,
    period: f64,
    usual: f64,
    expected: f64,
    /// How sure `expected` is.
    trust: f64,
    /// From this line on everything comes by so much later.
    jumps: Vec<(usize, f64)>,
}

impl Course {
    /// `sure` if the place of the first line is known from a header.
    pub fn new(first: f64, period: f64, sure: bool) -> Self {
        Self {
            first,
            period,
            usual: period,
            expected: first,
            trust: if sure { 0.2 } else { 0.0 },
            jumps: Vec::new(),
        }
    }

    fn shift(&self, line: usize) -> f64 {
        let all = self.jumps.iter().filter(|j| j.0 <= line);
        all.map(|j| j.1).sum()
    }

    pub fn start(&self, line: usize) -> f64 {
        self.first + self.period * line as f64 + self.shift(line)
    }

    pub fn period(&self) -> f64 {
        self.period
    }

    /// How much slower than it should the clock of the sender runs, compared to that of the receiver.
    pub fn drift(&self) -> f64 {
        self.period / self.usual - 1.0
    }

    pub fn jump(&mut self, line: usize, samples: f64) {
        self.jumps.push((line, samples));
    }

    /// Follows the pulses, given as start and strength of each line. Those that do not fit to the others are ignored.
    pub fn fit(&mut self, starts: &[Option<Pulse>]) {
        let points: Vec<(f64, f64, f64)> = starts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.map(|p| (i, p)))
            .map(|(i, p)| (i as f64, p.at - self.shift(i), p.strength as f64))
            .collect();
        for _ in 0..12 {
            let miss = |p: &(f64, f64, f64)| (p.1 - self.first - self.period * p.0).abs();
            let mut misses: Vec<f64> = points.iter().map(miss).collect();
            misses.sort_by(f64::total_cmp);
            let Some(usual) = misses.get(misses.len() / 2) else {
                return;
            };
            let limit = (2.0 * usual).max(samples(0.1));
            // Least squares. What is expected counts like a few more pulses.
            let relative = self.usual * 1e-3 / samples(0.2);
            let slope = 1.0 / (relative * relative);
            let (mut w, mut x, mut y, mut xx, mut xy) = (
                self.trust + 1e-9,
                0.0,
                self.trust * self.expected + 1e-9 * self.first,
                slope,
                slope * self.usual,
            );
            for p in &points {
                let weight = p.2 / (1.0 + (miss(p) / limit).powi(2));
                w += weight;
                x += weight * p.0;
                y += weight * p.1;
                xx += weight * p.0 * p.0;
                xy += weight * p.0 * p.1;
            }
            let divisor = w * xx - x * x;
            if divisor.abs() < 1e-9 {
                return;
            }
            self.period = (w * xy - x * y) / divisor;
            self.first = (y - self.period * x) / w;
        }
    }
}
