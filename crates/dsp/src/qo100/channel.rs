// SPDX-License-Identifier: MPL-2.0

use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::{Fft, FftPlanner};

use crate::Complex32;

/// Bins of a channel, which is 7.5 or 9.4 kHz wide.
const BINS: usize = 1024;
/// Samples that one block adds to a channel.
pub const NARROW: usize = BINS / 4 * 3;
/// Bins on each side that fade out.
const FADE: usize = BINS / 8;

/// Transforms blocks of samples and cuts channels out of them.
///
/// The blocks overlap by a quarter, and what the filter of a channel spoils at their ends is left out, so the channel
/// has no seams.
pub struct Blocks {
    rate: f64,
    size: usize,
    forward: Arc<dyn Fft<f32>>,
    backward: Arc<dyn Fft<f32>>,
    pending: Vec<Complex32>,
}

impl Blocks {
    pub fn new(sample_rate: u32) -> Self {
        let size = if sample_rate > 1_200_000 {
            1 << 18
        } else {
            1 << 17
        };
        let mut planner = FftPlanner::new();
        Self {
            rate: sample_rate as f64,
            size,
            forward: planner.plan_fft_forward(size),
            backward: planner.plan_fft_inverse(BINS),
            pending: Vec::new(),
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Sample rate of a channel.
    pub fn narrow_rate(&self) -> f32 {
        (self.rate * BINS as f64 / self.size as f64) as f32
    }

    /// Time from one block to the next.
    pub fn seconds(&self) -> f64 {
        self.size as f64 * 0.75 / self.rate
    }

    pub fn reset(&mut self) {
        self.pending.clear();
    }

    pub fn push(&mut self, samples: &[Complex32]) {
        self.pending.extend_from_slice(samples);
    }

    /// The transform of the next block, if there are enough samples for one. The middle of the band is first.
    pub fn next(&mut self) -> Option<Vec<Complex32>> {
        if self.pending.len() < self.size {
            return None;
        }
        let mut block = self.pending[..self.size].to_vec();
        self.pending.drain(..self.size / 4 * 3);
        self.forward.process(&mut block);
        Some(block)
    }

    /// Cuts out the channel around `offset` Hz from the middle of the band. Returns its samples and where its middle
    /// really is. `number` counts the blocks, so that the phase goes on from one to the next.
    pub fn cut(&self, spectrum: &[Complex32], offset: f64, number: usize) -> (Vec<Complex32>, f64) {
        let size = self.size as i64;
        let middle = (offset * self.size as f64 / self.rate).round() as i64;
        // Each block starts three quarters of its length later.
        let turns = (3 * middle * (number % 4) as i64).rem_euclid(4) as f32 / 4.0;
        let turn = Complex32::from_polar(1.0 / self.size as f32, -2.0 * PI * turns);
        let half = BINS as i64 / 2;
        let mut channel = vec![Complex32::default(); BINS];
        for bin in -half..half {
            let edge = (half - bin.abs()) as f32 / FADE as f32;
            let fade = 0.5 - 0.5 * (PI * edge.min(1.0)).cos();
            channel[bin.rem_euclid(BINS as i64) as usize] =
                spectrum[(middle + bin).rem_euclid(size) as usize] * turn * fade;
        }
        self.backward.process(&mut channel);
        channel.truncate(BINS / 8 * 7);
        channel.drain(..BINS / 8);
        (channel, middle as f64 * self.rate / self.size as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_has_no_seams() {
        for (rate, hz) in [(960_000, 123_456.0), (2_400_000, -701_234.0)] {
            let mut blocks = Blocks::new(rate);
            let samples: Vec<Complex32> = (0..blocks.size * 4)
                .map(|i| {
                    let turns = hz * i as f64 / rate as f64;
                    Complex32::from_polar(0.5, (turns.fract() * std::f64::consts::TAU) as f32)
                })
                .collect();
            blocks.push(&samples);
            let (mut channel, mut middle, mut number) = (Vec::new(), 0.0, 0);
            while let Some(spectrum) = blocks.next() {
                let (part, at) = blocks.cut(&spectrum, hz + 1000.0, number);
                channel.extend(part);
                (middle, number) = (at, number + 1);
            }
            assert_eq!(channel.len(), number * NARROW);
            let step =
                Complex32::from_polar(1.0, 2.0 * PI * (hz - middle) as f32 / blocks.narrow_rate());
            for pair in channel.windows(2) {
                assert!((pair[0].norm() - 0.5).abs() < 0.01);
                assert!((pair[0] * step - pair[1]).norm() < 0.01);
            }
        }
    }
}
