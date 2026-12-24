// SPDX-License-Identifier: MPL-2.0

//! Automatic gain control.

use std::collections::VecDeque;

use crate::AUDIO_RATE;

/// How quickly the gain rises again after a strong signal. It always falls at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Agc {
    /// A fixed gain of 40 dB, but strong signals do not get louder than with the others.
    Off,
    Fast,
    #[default]
    Medium,
    Slow,
}

impl Agc {
    /// Seconds the gain waits, and seconds in which it then rises by a factor of 2.7.
    fn times(self) -> (f32, f32) {
        match self {
            Agc::Off | Agc::Fast => (0.05, 0.1),
            Agc::Medium => (0.25, 0.5),
            Agc::Slow => (1.0, 1.5),
        }
    }
}

const FIXED_GAIN: f32 = 100.0;
/// 80 dB, so that a missing signal is not turned into full noise.
const MOST_GAIN: f32 = 10_000.0;
/// Highest level of the sound.
const TARGET: f32 = 0.5;
/// The sound waits this long, so that the gain is already lower when a strong signal begins.
const AHEAD: usize = AUDIO_RATE as usize / 100;

pub(crate) struct GainControl {
    speed: Agc,
    /// Recent highest level of the signal.
    level: f32,
    waiting: u32,
    delay: VecDeque<f32>,
    gains: Vec<f32>,
}

impl GainControl {
    pub fn new() -> Self {
        Self {
            speed: Agc::default(),
            level: 0.0,
            waiting: 0,
            delay: VecDeque::from(vec![0.0; AHEAD]),
            gains: Vec::new(),
        }
    }

    pub fn set_speed(&mut self, speed: Agc) {
        self.speed = speed;
    }

    /// Finds the gain for each of the next samples from the strength of the signal.
    pub fn follow(&mut self, strength: impl Iterator<Item = f32>) {
        let (wait, rise) = self.speed.times();
        let rate = AUDIO_RATE as f32;
        let wait = (wait * rate) as u32;
        let fall = (-1.0 / (rise * rate)).exp();
        let most = match self.speed {
            Agc::Off => FIXED_GAIN,
            _ => MOST_GAIN,
        };
        self.gains.clear();
        for strength in strength {
            if strength > self.level {
                self.level += (strength - self.level) * (1.0 / 72.0);
                self.waiting = wait;
            } else if self.waiting > 0 {
                self.waiting -= 1;
            } else {
                self.level *= fall;
            }
            self.gains.push(TARGET / self.level.max(TARGET / most));
        }
    }

    /// Applies what [`GainControl::follow`] has found to the same number of samples.
    pub fn apply(&mut self, audio: &mut [f32]) {
        for (sample, gain) in audio.iter_mut().zip(&self.gains) {
            self.delay.push_back(*sample);
            *sample = self.delay.pop_front().unwrap_or(0.0) * gain;
        }
    }
}
