// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::power_db;

/// Shape that every block of samples is faded in and out with.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Window {
    /// Narrow lines.
    #[default]
    Hann,
    /// Strong signals do not hide weak ones beside them.
    BlackmanHarris,
    /// Exact levels, wide lines.
    FlatTop,
}

impl Window {
    /// Value at `x` between 0 and 1: a sum of cosines.
    fn at(self, x: f32) -> f32 {
        let factors: &[f32] = match self {
            Window::Hann => &[0.5, 0.5],
            Window::BlackmanHarris => &[0.35875, 0.48829, 0.14128, 0.01168],
            Window::FlatTop => &[
                0.215_578_95,
                0.416_631_58,
                0.277_263_16,
                0.083_578_95,
                0.006_947_368,
            ],
        };
        let sign = |i: usize| if i.is_multiple_of(2) { 1.0 } else { -1.0 };
        let term =
            |(i, f): (usize, &f32)| sign(i) * f * (std::f32::consts::TAU * i as f32 * x).cos();
        factors.iter().enumerate().map(term).sum()
    }
}

/// Averaged power spectrum, lowest frequency first.
pub struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    scale: f32,
    pending: Vec<Complex32>,
    work: Vec<Complex32>,
    scratch: Vec<Complex32>,
    sums: Vec<f32>,
    averaged: usize,
    averages: usize,
}

impl Spectrum {
    /// Produces about `frames_per_second` spectra of `size` bins each. `size` must be even.
    pub fn new(rate: u32, size: usize, frames_per_second: f32, shape: Window) -> Self {
        assert!(size >= 2 && size.is_multiple_of(2));
        let fft = FftPlanner::new().plan_fft_forward(size);
        let window: Vec<f32> = (0..size)
            .map(|i| shape.at(i as f32 / size as f32))
            .collect();
        let gain: f32 = window.iter().sum();
        Self {
            scratch: vec![Complex32::default(); fft.get_inplace_scratch_len()],
            fft,
            window,
            scale: 1.0 / (gain * gain),
            pending: Vec::with_capacity(size),
            work: Vec::with_capacity(size),
            sums: vec![0.0; size],
            averaged: 0,
            averages: ((rate as f32 / size as f32 / frames_per_second).round() as usize).max(1),
        }
    }

    /// Adds samples and calls `on_frame` with the level of every bin (dB, a full scale carrier is 0) when one is complete.
    pub fn process(&mut self, mut input: &[Complex32], mut on_frame: impl FnMut(Vec<f32>)) {
        let size = self.window.len();
        while !input.is_empty() {
            let take = (size - self.pending.len()).min(input.len());
            self.pending.extend_from_slice(&input[..take]);
            input = &input[take..];
            if self.pending.len() < size {
                return;
            }
            self.work.clear();
            self.work
                .extend(self.pending.iter().zip(&self.window).map(|(x, w)| x * w));
            self.pending.clear();
            self.fft
                .process_with_scratch(&mut self.work, &mut self.scratch);
            // The FFT starts at 0 Hz; the negative frequencies are in its second half.
            for (i, sum) in self.sums.iter_mut().enumerate() {
                *sum += self.work[(i + size / 2) % size].norm_sqr();
            }
            self.averaged += 1;
            if self.averaged == self.averages {
                let scale = self.scale / self.averages as f32;
                on_frame(self.sums.iter().map(|s| power_db(s * scale)).collect());
                self.reset();
            }
        }
    }

    /// Forgets the frame in progress, for example after the receiver was tuned.
    pub fn reset(&mut self) {
        self.pending.clear();
        self.sums.fill(0.0);
        self.averaged = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carrier_shows_at_its_frequency_and_level() {
        let (rate, size) = (960_000u32, 4096usize);
        let bin = 3000; // above the centre bin 2048
        let freq = (bin as f64 - 2048.0) * rate as f64 / size as f64;
        let input: Vec<_> = (0..rate as usize / 2)
            .map(|i| {
                Complex32::from_polar(
                    0.1,
                    ((std::f64::consts::TAU * freq * i as f64 / rate as f64)
                        % std::f64::consts::TAU) as f32,
                )
            })
            .collect();
        for window in [Window::Hann, Window::BlackmanHarris, Window::FlatTop] {
            let mut frames = Vec::new();
            Spectrum::new(rate, size, 25.0, window).process(&input, |f| frames.push(f));
            assert!((12..=13).contains(&frames.len()), "{}", frames.len());
            let peak = frames[0]
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            assert_eq!(peak.0, bin);
            assert!((peak.1 + 20.0).abs() < 0.1, "{window:?} {}", peak.1);
            assert!(frames[0][1000] < -90.0, "{window:?} {}", frames[0][1000]);
        }
    }
}
