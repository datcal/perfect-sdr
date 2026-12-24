// SPDX-License-Identifier: MPL-2.0

//! Removes whistles from the sound.

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::AUDIO_RATE;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Notch {
    /// Finds up to [`MOST`] steady tones by itself.
    Auto,
    /// Removes this tone, in Hz.
    At(f32),
}

/// Whistles that are removed at the same time.
const MOST: usize = 4;
const SIZE: usize = 4096;
const HOP: usize = SIZE / 2;
/// Spectra in which a tone has to be to count as steady, half a second.
const STEADY: usize = 12;
const BIN: f32 = AUDIO_RATE as f32 / SIZE as f32;

/// Second-order filter that lets everything pass but one tone.
struct Filter {
    frequency: f32,
    width: f32,
    /// Coefficients: outer and middle of the input, middle and last of the output.
    b: f32,
    middle: f32,
    a: f32,
    state: [f32; 2],
}

impl Filter {
    fn new(frequency: f32, width: f32) -> Self {
        let mut filter = Self {
            frequency: 0.0,
            width,
            b: 1.0,
            middle: 0.0,
            a: 0.0,
            state: [0.0; 2],
        };
        filter.tune(frequency);
        filter
    }

    fn tune(&mut self, frequency: f32) {
        self.frequency = frequency.clamp(20.0, AUDIO_RATE as f32 * 0.49);
        let angle = TAU * self.frequency / AUDIO_RATE as f32;
        let alpha = angle.sin() * self.width / (2.0 * self.frequency);
        self.b = 1.0 / (1.0 + alpha);
        self.middle = -2.0 * angle.cos() * self.b;
        self.a = (1.0 - alpha) * self.b;
    }

    fn process(&mut self, audio: &mut [f32]) {
        for sample in audio {
            let x = *sample;
            let y = self.b * x + self.state[0];
            self.state[0] = self.middle * (x - y) + self.state[1];
            self.state[1] = self.b * x - self.a * y;
            *sample = y;
        }
    }
}

pub(crate) struct Whistles {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    recent: VecDeque<Vec<f32>>,
    filters: Vec<Filter>,
}

impl Whistles {
    pub fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(SIZE);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        Self {
            fft,
            window: (0..SIZE)
                .map(|i| {
                    let w = 2.0 * PI * i as f32 / SIZE as f32;
                    0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos()
                })
                .collect(),
            input: Vec::with_capacity(SIZE),
            spectrum: Vec::with_capacity(SIZE),
            scratch,
            recent: VecDeque::new(),
            filters: Vec::new(),
        }
    }

    pub fn process(&mut self, audio: &mut [f32], notch: Notch) {
        match notch {
            Notch::At(frequency) => match self.filters.as_mut_slice() {
                [filter] if filter.width == 120.0 => {
                    if filter.frequency != frequency {
                        filter.tune(frequency);
                    }
                }
                _ => self.filters = vec![Filter::new(frequency, 120.0)],
            },
            Notch::Auto => {
                self.filters.retain(|f| f.width == 60.0);
                for &sample in audio.iter() {
                    self.input.push(sample);
                    if self.input.len() == SIZE {
                        self.look();
                        self.input.drain(..HOP);
                    }
                }
            }
        }
        for filter in &mut self.filters {
            filter.process(audio);
        }
    }

    /// Looks for tones that were there all the time.
    fn look(&mut self) {
        self.spectrum.clear();
        let samples = self.input.iter().zip(&self.window);
        self.spectrum
            .extend(samples.map(|(x, w)| Complex32::new(x * w, 0.0)));
        self.fft
            .process_with_scratch(&mut self.spectrum, &mut self.scratch);
        if self.recent.len() == STEADY {
            self.recent.pop_front();
        }
        let half = &self.spectrum[..SIZE / 2];
        self.recent
            .push_back(half.iter().map(|x| x.norm_sqr()).collect());
        if self.recent.len() < STEADY {
            return;
        }
        // Voices move, so in most tones they leave little of themselves in the lowest level.
        let mut lowest = self.recent[0].clone();
        for spectrum in self.recent.iter().skip(1) {
            for (low, x) in lowest.iter_mut().zip(spectrum) {
                *low = low.min(*x);
            }
        }
        let mut found: Vec<(f32, f32)> = Vec::new();
        for i in 8..lowest.len() - 32 {
            let level = lowest[i];
            if level < 1e-12 || level < lowest[i - 1] || level <= lowest[i + 1] {
                continue;
            }
            let below = &lowest[i.saturating_sub(32)..i - 5];
            let above = &lowest[i + 6..i + 33];
            let around = (below.iter().sum::<f32>() + above.iter().sum::<f32>())
                / (below.len() + above.len()) as f32;
            // Where the peak between two steps of the spectrum lies.
            let [left, middle, right] = [i - 1, i, i + 1].map(|i| lowest[i].max(1e-20).ln());
            let part = 0.5 * (left - right) / (left - 2.0 * middle + right).min(-1e-6);
            let frequency = (i as f32 + part.clamp(-0.5, 0.5)) * BIN;
            let known = self
                .filters
                .iter()
                .any(|f| (f.frequency - frequency).abs() < 2.0 * BIN);
            if level > around * if known { 10.0 } else { 40.0 } {
                found.push((level, frequency));
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found.truncate(MOST);
        self.filters.retain(|f| {
            found
                .iter()
                .any(|(_, hz)| (f.frequency - hz).abs() < 2.0 * BIN)
        });
        for (_, frequency) in found {
            let known = self
                .filters
                .iter_mut()
                .find(|f| (f.frequency - frequency).abs() < 2.0 * BIN);
            match known {
                Some(filter) => filter.tune(frequency),
                None => self.filters.push(Filter::new(frequency, 60.0)),
            }
        }
    }
}
