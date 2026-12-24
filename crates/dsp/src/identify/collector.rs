// SPDX-License-Identifier: MPL-2.0

use std::f64::consts::TAU;

use num_complex::Complex32;

use super::features::{SEEN, density, quantile};
use super::{Finding, SECONDS, identify};
use crate::{DecimatingFir, lowpass_taps};

/// Fewer samples per second would leave too little for narrow signals.
const LEAST_RATE: f64 = 12e3;
/// Wide signals show what they are sooner.
const MOST: usize = 1 << 20;
/// Values and blocks for the noise in the whole band.
const SIZE: usize = 4096;
const BLOCKS: usize = 24;

/// Gathers a part of the received band until there is enough for [`identify`].
pub struct Collector {
    /// In turns per sample.
    step: f64,
    turn: f64,
    filter: DecimatingFir<Complex32>,
    whole: Vec<Complex32>,
    whole_rate: f32,
    kept: Vec<Complex32>,
    wanted: usize,
    rate: f32,
    reach: f32,
}

impl Collector {
    /// `reach` Hz to both sides of `offset`, which is relative to the middle of the band.
    pub fn new(rate: u32, offset: f64, reach: f64) -> Self {
        let whole = rate as f64;
        // Boxes are often drawn too narrow, so what is beside them is kept too.
        let decimation = ((whole / (reach * 5.0).max(LEAST_RATE)) as usize).max(1);
        let rate = whole / decimation as f64;
        let taps = match decimation {
            1 => vec![1.0],
            _ => lowpass_taps(
                whole as f32,
                rate as f32 / 2.0,
                rate as f32 * (1.0 - 2.0 * SEEN),
            ),
        };
        Self {
            step: offset / whole,
            turn: 0.0,
            filter: DecimatingFir::new(taps, decimation),
            whole: Vec::with_capacity(SIZE * BLOCKS),
            whole_rate: whole as f32,
            kept: Vec::new(),
            wanted: ((rate * SECONDS as f64) as usize).min(MOST),
            rate: rate as f32,
            reach: reach as f32,
        }
    }

    /// Adds samples that follow the last ones. True when there are enough.
    pub fn push(&mut self, samples: &[Complex32]) -> bool {
        let missing = (SIZE * BLOCKS).saturating_sub(self.whole.len());
        self.whole
            .extend_from_slice(&samples[..missing.min(samples.len())]);
        let turned: Vec<_> = samples
            .iter()
            .map(|x| {
                let turned = x * Complex32::from_polar(1.0, -(TAU * self.turn) as f32);
                self.turn = (self.turn + self.step).fract();
                turned
            })
            .collect();
        self.filter.process(&turned, &mut self.kept);
        self.kept.len() >= self.wanted
    }

    /// `frequency` is where the middle of the part is in the radio spectrum. The collector is empty afterwards.
    pub fn identify(&mut self, frequency: f64) -> Option<Finding> {
        // Stations can fill a good part of the band, but hardly ever two thirds of it.
        let powers = density(&self.whole, self.whole_rate, SIZE);
        let noise = quantile(&powers, 0.3);
        self.whole.clear();
        let samples = std::mem::take(&mut self.kept);
        identify(&samples, self.rate, self.reach, noise, frequency)
    }
}
