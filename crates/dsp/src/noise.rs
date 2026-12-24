// SPDX-License-Identifier: MPL-2.0

//! Against noise: a blanker for short pulses and a reduction of steady hiss.

use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::CHANNEL_RATE;

/// Samples that are removed before and after a pulse.
const MARGIN: usize = 8;

/// Cuts out short pulses, such as those of ignitions and power supplies, before the narrow filters stretch them.
pub(crate) struct Blanker {
    /// Usual magnitude of the signal.
    usual: f32,
    remove: usize,
    /// Average of the last few samples, which fills the gaps.
    recent: Complex32,
    delay: VecDeque<Complex32>,
}

impl Blanker {
    pub fn new() -> Self {
        Self {
            usual: 0.0,
            remove: 0,
            recent: Complex32::default(),
            delay: VecDeque::from(vec![Complex32::default(); MARGIN]),
        }
    }

    /// Removes what is more than `limit` times as strong as usual.
    pub fn process(&mut self, samples: &mut [Complex32], limit: f32) {
        let smoothing = 1.0 / (0.005 * CHANNEL_RATE as f32);
        for sample in samples {
            let magnitude = sample.norm();
            if self.usual == 0.0 {
                self.usual = magnitude;
            }
            if magnitude > limit * self.usual {
                self.remove = 2 * MARGIN;
            }
            // A pulse counts only up to the limit, but a signal that stays becomes the usual one.
            self.usual += smoothing * (magnitude.min(limit * self.usual) - self.usual);
            self.delay.push_back(*sample);
            let old = self.delay.pop_front().unwrap_or_default();
            *sample = if self.remove > 0 {
                self.remove -= 1;
                self.recent
            } else {
                self.recent += (old - self.recent) * (2.0 / MARGIN as f32);
                old
            };
        }
    }
}

const SIZE: usize = 1024;
const HOP: usize = SIZE / 2;
/// Hops in half of the time in which the quietest moment is taken as the noise, about 0.75 s.
const MEMORY: u32 = 70;
/// How far the quietest moment lies below the average of the noise.
const BIAS: f32 = 2.2;

/// What is known about one tone of the sound.
#[derive(Clone, Copy, Default)]
struct Tone {
    power: f32,
    lowest: f32,
    lowest_now: f32,
    /// Power of the previous result relative to the noise.
    clean: f32,
}

/// Lowers the tones that hold only noise (a Wiener filter over short spectra).
///
/// The noise is what remains in the quietest moment of the last seconds, so no pause has to be marked.
/// The sound comes out [`SIZE`] samples later.
pub(crate) struct Reduction {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    tones: Vec<Tone>,
    age: u32,
    started: bool,
    input: Vec<f32>,
    output: Vec<f32>,
    filled: usize,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Reduction {
    pub fn new() -> Self {
        let mut planner = FftPlanner::new();
        let (forward, inverse) = (
            planner.plan_fft_forward(SIZE),
            planner.plan_fft_inverse(SIZE),
        );
        let scratch = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        Self {
            forward,
            inverse,
            // Used twice, before and after; the squares of two neighbours add up to 1.
            window: (0..SIZE)
                .map(|i| (PI * (i as f32 + 0.5) / SIZE as f32).sin())
                .collect(),
            tones: vec![Tone::default(); SIZE / 2 + 1],
            age: 0,
            started: false,
            input: vec![0.0; SIZE],
            output: vec![0.0; SIZE],
            filled: 0,
            spectrum: vec![Complex32::default(); SIZE],
            scratch: vec![Complex32::default(); scratch],
        }
    }

    /// `depth_db` is how much noise is lowered at most.
    pub fn process(&mut self, audio: &mut [f32], depth_db: f32) {
        let least = 10f32.powf(-depth_db / 20.0);
        for sample in audio {
            self.input[HOP + self.filled] = *sample;
            *sample = self.output[self.filled];
            self.filled += 1;
            if self.filled == HOP {
                self.filled = 0;
                self.hop(least);
            }
        }
    }

    fn hop(&mut self, least: f32) {
        for ((bin, x), w) in self.spectrum.iter_mut().zip(&self.input).zip(&self.window) {
            *bin = Complex32::new(x * w, 0.0);
        }
        self.input.copy_within(HOP.., 0);
        self.forward
            .process_with_scratch(&mut self.spectrum, &mut self.scratch);

        self.age += 1;
        let renew = self.age == MEMORY;
        if renew {
            self.age = 0;
        }
        for (i, tone) in self.tones.iter_mut().enumerate() {
            let power = self.spectrum[i].norm_sqr().max(1e-20);
            if self.started {
                tone.power += 0.2 * (power - tone.power);
                tone.lowest = tone.lowest.min(tone.power);
                tone.lowest_now = tone.lowest_now.min(tone.power);
            } else {
                (tone.power, tone.lowest, tone.lowest_now) = (power, power, power);
            }
            if renew {
                tone.lowest = tone.lowest_now.min(tone.power);
                tone.lowest_now = tone.power;
            }
            let ratio = power / (BIAS * tone.lowest);
            // Mostly the previous result, which avoids the chirping of gains that jump with the noise.
            let signal = 0.96 * tone.clean + 0.04 * (ratio - 1.0).max(0.0);
            let gain = signal / (1.0 + signal);
            tone.clean = gain * gain * ratio;
            let gain = gain.max(least);
            self.spectrum[i] *= gain;
            if i > 0 && i < SIZE / 2 {
                self.spectrum[SIZE - i] *= gain;
            }
        }
        self.started = true;

        self.inverse
            .process_with_scratch(&mut self.spectrum, &mut self.scratch);
        self.output.copy_within(HOP.., 0);
        self.output[HOP..].fill(0.0);
        for ((out, bin), w) in self.output.iter_mut().zip(&self.spectrum).zip(&self.window) {
            *out += bin.re * w / SIZE as f32;
        }
    }
}
