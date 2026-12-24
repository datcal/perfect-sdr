// SPDX-License-Identifier: MPL-2.0

//! Recognizes the beacon in the middle of the transponder: 400 bits per second in Manchester code, sent by turning the
//! phase by half a circle. Nothing else there looks like that.

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::Arc;

use rustfft::{Fft, FftPlanner};

use crate::Complex32;

pub const BITS_PER_SECOND: f32 = 400.0;
/// Most of the beacon is within this distance of its middle, in Hz.
const REACH: f32 = 1500.0;
/// How far a guess may be beside the beacon in Hz.
const MISS: f32 = 700.0;
/// The core of it, in Hz from its middle.
const CORE: f32 = 1000.0;
/// Part of the power that has to follow the code. It is about 1 without noise, and below 0.2 for noise.
const FIT: f32 = 0.55;
/// Samples of a channel that are looked at together.
const SIZE: usize = 4096;
/// Signals in the band that are looked at.
const CANDIDATES: usize = 64;

pub struct Seen {
    /// In Hz from the middle of what was looked at.
    pub offset: f64,
    /// How much of the signal follows the code, 0 to 1.
    pub fit: f32,
    pub power: f32,
    /// Of the noise beside it, per Hz.
    pub noise: f32,
}

pub struct Finder {
    forward: Arc<dyn Fft<f32>>,
    backward: Arc<dyn Fft<f32>>,
}

impl Finder {
    pub fn new() -> Self {
        let mut planner = FftPlanner::new();
        Self {
            forward: planner.plan_fft_forward(SIZE),
            backward: planner.plan_fft_inverse(SIZE),
        }
    }

    /// Whether the beacon is in this channel, near `guess` Hz from its middle.
    pub fn examine(&self, channel: &[Complex32], rate: f32, guess: f32) -> Option<Seen> {
        let length = channel.len().min(SIZE);
        let mut spectrum = channel[..length].to_vec();
        spectrum.resize(SIZE, Complex32::default());
        self.forward.process(&mut spectrum);
        let width = rate / SIZE as f32;
        let hz = |bin: usize| {
            let bin = bin as f32;
            (if bin < SIZE as f32 / 2.0 {
                bin
            } else {
                bin - SIZE as f32
            }) * width
        };
        // Only the beacon, moved to the middle.
        let shift = (guess / width).round() as i64;
        let mut narrow: Vec<Complex32> = (0..SIZE)
            .map(|bin| match hz(bin).abs() < REACH + MISS {
                true => {
                    spectrum[(bin as i64 + shift).rem_euclid(SIZE as i64) as usize] / SIZE as f32
                }
                false => Complex32::default(),
            })
            .collect();
        self.backward.process(&mut narrow);
        narrow.truncate(length);

        // Its square no longer has the turns of the phase: what remains is a steady tone at twice the frequency.
        let mut square: Vec<Complex32> = narrow
            .iter()
            .enumerate()
            .map(|(i, x)| x * x * (0.5 - 0.5 * (TAU * i as f32 / length as f32).cos()))
            .collect();
        square.resize(SIZE, Complex32::default());
        self.forward.process(&mut square);
        let mut lines: Vec<(f32, f32)> = (0..SIZE)
            .filter(|bin| hz(*bin).abs() < 2.0 * MISS)
            .filter_map(|bin| {
                let level = |step: usize| square[(bin + step) % SIZE].norm();
                let (before, here, after) = (level(SIZE - 1), level(0), level(1));
                // The top of the curve through the three.
                let bend = before - 2.0 * here + after;
                (here > before && here >= after)
                    .then(|| (here, hz(bin) + 0.5 * (before - after) / bend * width))
            })
            .collect();
        lines.sort_by(|a, b| b.0.total_cmp(&a.0));
        let whole = |offset: f32| -> f32 {
            let middle = shift as f32 * width + offset;
            let core = (0..SIZE).filter(|bin| (hz(*bin) - middle).abs() < CORE);
            core.map(|bin| spectrum[bin].norm_sqr()).sum::<f32>() / SIZE as f32
        };
        // The rhythm of the code leaves weaker lines beside the true one.
        let (offset, fit) = lines
            .iter()
            .take(3)
            .map(|line| {
                let offset = line.1 / 2.0;
                (
                    offset,
                    coded(&narrow, rate, offset) / whole(offset).max(1e-20),
                )
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        if fit < FIT {
            return None;
        }
        let middle = shift as f32 * width + offset;
        // The transform of `length` samples.
        let scale = 1.0 / (length as f32 * SIZE as f32);
        let power = |from: f32, to: f32| {
            let inside = (0..SIZE).filter(|bin| (from..to).contains(&(hz(*bin) - middle).abs()));
            let (count, sum) = inside.fold((0, 0.0), |(count, sum), bin| {
                (count + 1, sum + spectrum[bin].norm_sqr() * scale)
            });
            (sum, count as f32 * width)
        };
        // Nobody sends within 5 kHz of the beacon, so there is only noise and a little of itself.
        // Of that there is least at 2400 Hz.
        let (sum, width) = power(2250.0, 2550.0);
        let noise = sum / width.max(1.0);
        let (sum, width) = power(0.0, REACH);
        Some(Seen {
            offset: middle as f64,
            fit,
            power: (sum - noise * width).max(noise),
            noise,
        })
    }
}

/// The energy that follows the Manchester code: in every bit the second half is the opposite of the first.
fn coded(signal: &[Complex32], rate: f32, offset: f32) -> f32 {
    let turned: Vec<Complex32> = signal
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let turns = (offset as f64 * i as f64 / rate as f64).fract() as f32;
            x * Complex32::from_polar(1.0, -TAU * turns)
        })
        .collect();
    let axis = turned.iter().map(|x| x * x).sum::<Complex32>().arg() / 2.0;
    let (sin, cos) = axis.sin_cos();
    let mut sums = Vec::with_capacity(signal.len() + 1);
    let mut sum = 0.0;
    sums.push(sum);
    for x in &turned {
        sum += x.re * cos + x.im * sin;
        sums.push(sum);
    }
    let until = |time: f32| {
        let index = (time as usize).min(sums.len() - 2);
        sums[index] + (sums[index + 1] - sums[index]) * (time - index as f32)
    };
    let bit = rate / BITS_PER_SECOND;
    let bits = (signal.len() as f32 / bit) as usize - 1;
    const STEPS: usize = 16;
    let best = (0..STEPS)
        .map(|step| {
            let start = step as f32 / STEPS as f32 * bit;
            let energy = |i: usize| {
                let from = start + i as f32 * bit;
                let half = until(from + bit / 2.0);
                (2.0 * half - until(from) - until(from + bit)).powi(2) / bit
            };
            (0..bits).map(energy).sum::<f32>()
        })
        .fold(0.0, f32::max);
    let part = bits as f32 * bit / signal.len() as f32;
    best / part
}

/// Where something as wide as the beacon stands out of the band, in Hz from its middle.
pub fn candidates(spectra: &VecDeque<Vec<Complex32>>, rate: f64) -> Vec<f64> {
    let Some(size) = spectra.front().map(Vec::len) else {
        return Vec::new();
    };
    let width = rate / size as f64;
    // Steps of about 200 Hz, lowest frequency first.
    let step = (200.0 / width).round() as usize;
    let levels: Vec<f32> = (0..size / step)
        .map(|i| {
            let from = i * step;
            let bins = (from..from + step).map(|bin| (bin + size / 2) % size);
            bins.flat_map(|bin| spectra.iter().map(move |s| s[bin].norm_sqr()))
                .sum()
        })
        .collect();
    let mean = |around: usize| -> Vec<f32> {
        let mut sums = vec![0.0f64];
        for level in &levels {
            sums.push(sums[sums.len() - 1] + *level as f64);
        }
        (0..levels.len())
            .map(|i| {
                let (from, to) = (i.saturating_sub(around), (i + around + 1).min(levels.len()));
                ((sums[to] - sums[from]) / (to - from) as f64) as f32
            })
            .collect()
    };
    let (near, far) = (mean(3), mean(100));
    let mut order: Vec<(usize, f32)> = (0..levels.len())
        .map(|i| (i, near[i] / far[i].max(1e-20)))
        .filter(|c| c.1 > 1.2)
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut chosen: Vec<usize> = Vec::new();
    for (i, _) in order {
        if chosen.len() == CANDIDATES {
            break;
        }
        if chosen.iter().all(|c| c.abs_diff(i) > 3) {
            chosen.push(i);
        }
    }
    let hz = |i: usize| ((i as f64 + 0.5) * step as f64 - size as f64 / 2.0) * width;
    chosen.into_iter().map(hz).collect()
}
