// SPDX-License-Identifier: MPL-2.0

use std::f32::consts::PI;
use std::ops::{AddAssign, Mul};

/// Windowed-sinc low-pass filter with unity gain at DC.
///
/// `cutoff` is the middle of the transition band. The Blackman window gives about 74 dB of stopband rejection.
pub fn lowpass_taps(rate: f32, cutoff: f32, transition: f32) -> Vec<f32> {
    let len = ((5.5 * rate / transition).ceil() as usize) | 1;
    let mid = (len - 1) as f32 / 2.0;
    let fc = cutoff / rate;
    let mut taps: Vec<f32> = (0..len)
        .map(|i| {
            let x = i as f32 - mid;
            let sinc = if x == 0.0 {
                2.0 * fc
            } else {
                (2.0 * PI * fc * x).sin() / (PI * x)
            };
            let w = 2.0 * PI * i as f32 / (len - 1) as f32;
            sinc * (0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
        })
        .collect();
    let sum: f32 = taps.iter().sum();
    taps.iter_mut().for_each(|t| *t /= sum);
    taps
}

/// FIR filter that only computes the output samples it keeps.
pub struct DecimatingFir<T> {
    taps: Vec<f32>,
    decimation: usize,
    /// Unconsumed input, starting with the first sample the next output needs.
    buffer: Vec<T>,
}

impl<T: Copy + Default + AddAssign + Mul<f32, Output = T>> DecimatingFir<T> {
    /// `taps` must be symmetric, which every filter of [`lowpass_taps`] is.
    pub fn new(taps: Vec<f32>, decimation: usize) -> Self {
        assert!(decimation > 0 && !taps.is_empty());
        let buffer = vec![T::default(); taps.len() - 1];
        Self {
            taps,
            decimation,
            buffer,
        }
    }

    /// Changes what passes without a gap in the sound. The number of taps has to stay the same.
    pub fn set_taps(&mut self, taps: Vec<f32>) {
        assert_eq!(taps.len(), self.taps.len());
        self.taps = taps;
    }

    /// Filters `input` and appends the result to `output`. Blocks may have any length.
    pub fn process(&mut self, input: &[T], output: &mut Vec<T>) {
        self.buffer.extend_from_slice(input);
        let mut start = 0;
        while start + self.taps.len() <= self.buffer.len() {
            output.push(dot(
                &self.buffer[start..start + self.taps.len()],
                &self.taps,
            ));
            start += self.decimation;
        }
        // `start` can be past the end if the decimation exceeds the filter length.
        assert!(
            start <= self.buffer.len(),
            "decimation larger than the filter"
        );
        self.buffer.drain(..start);
    }
}

/// Eight independent sums, which the compiler turns into SIMD code.
fn dot<T: Copy + Default + AddAssign + Mul<f32, Output = T>>(samples: &[T], taps: &[f32]) -> T {
    let mut lanes = [T::default(); 8];
    let (s, t) = (samples.chunks_exact(8), taps.chunks_exact(8));
    let mut sum = T::default();
    for (&x, &h) in s.remainder().iter().zip(t.remainder()) {
        sum += x * h;
    }
    for (x, h) in s.zip(t) {
        for i in 0..8 {
            lanes[i] += x[i] * h[i];
        }
    }
    for lane in lanes {
        sum += lane;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_at(freq: f32) -> f32 {
        let rate = 960_000.0;
        let mut fir = DecimatingFir::new(lowpass_taps(rate, 120_000.0, 40_000.0), 4);
        let input: Vec<f32> = (0..40_000)
            .map(|i| (2.0 * PI * ((freq * i as f32) % rate) / rate).sin())
            .collect();
        let mut out = Vec::new();
        fir.process(&input, &mut out);
        let tail = &out[1000..];
        (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32 * 2.0).sqrt()
    }

    #[test]
    fn passes_the_passband_and_rejects_aliases() {
        assert!((gain_at(50_000.0) - 1.0).abs() < 0.01);
        assert!(gain_at(150_000.0) < 0.001);
        assert!(gain_at(400_000.0) < 0.001);
    }

    #[test]
    fn block_size_does_not_change_the_result() {
        let input: Vec<f32> = (0..5000)
            .map(|i| ((i * 7919) % 1000) as f32 / 1000.0)
            .collect();
        let taps = lowpass_taps(48_000.0, 5_000.0, 4_000.0);
        let (mut whole, mut parts) = (Vec::new(), Vec::new());
        DecimatingFir::new(taps.clone(), 5).process(&input, &mut whole);
        let mut fir = DecimatingFir::new(taps, 5);
        for block in input.chunks(37) {
            fir.process(block, &mut parts);
        }
        assert_eq!(whole, parts);
        assert_eq!(whole.len(), 1000);
    }
}
