// SPDX-License-Identifier: MPL-2.0

//! What is done to the sound of all radios together: volume, tone and which ear gets what.

use std::f32::consts::{FRAC_1_SQRT_2, TAU};

/// How everything sounds that is played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    /// 0 to 1, on top of the volume of each receiver.
    pub volume: f32,
    /// Below this many Hz it gets quieter, against hum.
    pub low_cut: Option<f32>,
    /// Above this many Hz it gets quieter, against hiss.
    pub high_cut: Option<f32>,
    /// The same in both ears, whatever side the radios are on.
    pub mono: bool,
    /// Left and right change places.
    pub swapped: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            volume: 1.0,
            low_cut: None,
            high_cut: None,
            mono: false,
            swapped: false,
        }
    }
}

/// A filter of second order after the well-known formulas of Robert Bristow-Johnson, for two channels.
#[derive(Clone, Copy)]
struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    past: [[f32; 2]; 2],
}

impl Filter {
    fn new(cut: f32, rate: u32, keeps_high: bool) -> Self {
        // It must stay below half of the sample rate.
        let turn = TAU * (cut / rate as f32).clamp(1e-4, 0.45);
        let (sin, cos) = turn.sin_cos();
        let alpha = sin * FRAC_1_SQRT_2;
        let all = 1.0 + alpha;
        let (middle, edge) = match keeps_high {
            true => (-(1.0 + cos), (1.0 + cos) / 2.0),
            false => (1.0 - cos, (1.0 - cos) / 2.0),
        };
        Self {
            b: [edge / all, middle / all, edge / all],
            a: [-2.0 * cos / all, (1.0 - alpha) / all],
            past: [[0.0; 2]; 2],
        }
    }

    fn next(&mut self, channel: usize, x: f32) -> f32 {
        let past = &mut self.past[channel];
        let y = self.b[0] * x + past[0];
        past[0] = self.b[1] * x - self.a[0] * y + past[1];
        past[1] = self.b[2] * x - self.a[1] * y;
        // Numbers next to nothing would make the processor slow.
        past.iter_mut()
            .filter(|p| p.abs() < 1e-20)
            .for_each(|p| *p = 0.0);
        y
    }
}

pub(super) struct Tone {
    sound: Sound,
    rate: u32,
    filters: [Option<Filter>; 2],
    /// Follows the wanted volume, so that a change does not click.
    volume: f32,
}

impl Tone {
    pub fn new(sound: Sound, rate: u32) -> Self {
        Self {
            sound,
            rate,
            filters: [
                sound.low_cut.map(|cut| Filter::new(cut, rate, true)),
                sound.high_cut.map(|cut| Filter::new(cut, rate, false)),
            ],
            volume: sound.volume * sound.volume,
        }
    }

    pub fn sound(&self) -> Sound {
        self.sound
    }

    pub fn set(&mut self, sound: Sound) {
        let old = self.sound;
        if (sound.low_cut, sound.high_cut) != (old.low_cut, old.high_cut) {
            let volume = self.volume;
            *self = Self::new(sound, self.rate);
            self.volume = volume;
        }
        self.sound = sound;
    }

    /// Works on frames of `channels` samples, of which the first two are left and right.
    pub fn process(&mut self, output: &mut [f32], channels: usize) {
        // Loudness that follows the slider evenly, like the volume of the receivers.
        let wanted = self.sound.volume * self.sound.volume;
        for frame in output.chunks_exact_mut(channels) {
            self.volume += (wanted - self.volume) * 0.002;
            if let [left, right, ..] = frame {
                if self.sound.mono {
                    (*left, *right) = ((*left + *right) / 2.0, (*left + *right) / 2.0);
                }
                if self.sound.swapped {
                    std::mem::swap(left, right);
                }
            }
            for (channel, x) in frame.iter_mut().enumerate() {
                if channel < 2 {
                    for filter in self.filters.iter_mut().flatten() {
                        *x = filter.next(channel, *x);
                    }
                }
                *x *= self.volume;
            }
        }
    }
}

/// A steady tone whose pitch says how strong something is, to turn a dish by ear.
pub(super) struct Aim {
    rate: f32,
    /// In dB, 0 while there is nothing.
    level: f32,
    /// Follows the wanted pitch and loudness, so that nothing clicks.
    hz: f32,
    volume: f32,
    phase: f32,
    ending: bool,
}

impl Aim {
    const LOWEST: f32 = 220.0;

    pub fn new(rate: u32, level: f32) -> Self {
        Self {
            rate: rate as f32,
            level,
            hz: Self::pitch(level),
            volume: 0.0,
            phase: 0.0,
            ending: false,
        }
    }

    /// One octave for every 8 dB, up to 24 dB, so that half a decibel is heard.
    fn pitch(level: f32) -> f32 {
        Self::LOWEST * (level.clamp(0.0, 24.0) / 8.0).exp2()
    }

    /// `None` lets it fade out.
    pub fn set(&mut self, level: Option<f32>) {
        self.ending = level.is_none();
        self.level = level.unwrap_or(self.level);
    }

    /// Adds it to the output; `false` once it has faded out.
    pub fn mix_into(&mut self, output: &mut [f32], channels: usize) -> bool {
        let wanted = if self.ending { 0.0 } else { 0.1 };
        let hz = Self::pitch(self.level);
        // About a twentieth of a second.
        let step = 20.0 / self.rate;
        for frame in output.chunks_exact_mut(channels) {
            self.volume += (wanted - self.volume) * step;
            self.hz += (hz - self.hz) * step;
            self.phase = (self.phase + self.hz / self.rate).fract();
            let x = self.volume * (TAU * self.phase).sin();
            frame.iter_mut().take(2).for_each(|out| *out += x);
        }
        !self.ending || self.volume > 1e-4
    }
}

/// Two notes, the first on the left and the second on the right, to hear which speaker is which.
pub(super) struct Test {
    rate: f32,
    frame: usize,
}

impl Test {
    /// Seconds of each note, and of the silence before the second one.
    const NOTE: f32 = 0.6;
    const BREAK: f32 = 0.2;

    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate as f32,
            frame: 0,
        }
    }

    /// Adds it to the output; `false` once it is over.
    pub fn mix_into(&mut self, output: &mut [f32], channels: usize) -> bool {
        for frame in output.chunks_exact_mut(channels) {
            let time = self.frame as f32 / self.rate;
            self.frame += 1;
            let (side, start, hz) = match time < Self::NOTE {
                true => (0, 0.0, 523.25),
                false => (1, Self::NOTE + Self::BREAK, 659.25),
            };
            let inside = time - start;
            if !(0.0..Self::NOTE).contains(&inside) {
                continue;
            }
            // Fades in and out, so that it does not click.
            let edge = (inside.min(Self::NOTE - inside) / 0.05).min(1.0);
            frame[side.min(channels - 1)] += 0.15 * edge * (TAU * hz * inside).sin();
        }
        self.frame as f32 / self.rate < 2.0 * Self::NOTE + Self::BREAK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// How much of a tone is left, on the left and on the right.
    fn left_of(sound: Sound, hz: f32, sides: [f32; 2]) -> [f32; 2] {
        let mut tone = Tone::new(sound, RATE);
        let mut output: Vec<f32> = (0..RATE as usize)
            .flat_map(|i| {
                let x = (TAU * hz * i as f32 / RATE as f32).sin();
                [x * sides[0], x * sides[1]]
            })
            .collect();
        tone.process(&mut output, 2);
        let late = &output[output.len() / 2..];
        [0, 1].map(|side| {
            let all = late.iter().skip(side).step_by(2);
            all.fold(0.0f32, |most, x| most.max(x.abs()))
        })
    }

    #[test]
    fn cuts_hum_and_hiss_but_not_the_voice() {
        let sound = Sound {
            low_cut: Some(200.0),
            high_cut: Some(3000.0),
            ..Sound::default()
        };
        let level = |hz| left_of(sound, hz, [1.0, 1.0])[0];
        assert!(level(50.0) < 0.08, "{}", level(50.0));
        assert!(level(800.0) > 0.95, "{}", level(800.0));
        assert!(level(12_000.0) < 0.08, "{}", level(12_000.0));
    }

    #[test]
    fn swaps_and_joins_the_ears() {
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.01;
        let sides = [1.0, 0.5];
        let swapped = Sound {
            swapped: true,
            ..Sound::default()
        };
        assert!(near(left_of(swapped, 1000.0, sides), [0.5, 1.0]));
        let mono = Sound {
            mono: true,
            volume: 0.5,
            ..Sound::default()
        };
        assert!(near(left_of(mono, 1000.0, sides), [0.1875, 0.1875]));
        assert!(near(left_of(Sound::default(), 1000.0, sides), sides));
    }

    #[test]
    fn the_tone_rises_with_the_beacon() {
        // Crossings of zero in a second, once it has settled.
        let pitch = |aim: &mut Aim| {
            let mut output = vec![0.0; RATE as usize * 2];
            assert!(aim.mix_into(&mut output, 2));
            let mut output = vec![0.0; RATE as usize * 2];
            aim.mix_into(&mut output, 2);
            let left: Vec<f32> = output.iter().step_by(2).copied().collect();
            left.windows(2)
                .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
                .count() as i32
        };
        let mut aim = Aim::new(RATE, 0.0);
        assert!((pitch(&mut aim) - 220).abs() < 3);
        aim.set(Some(8.0));
        assert!((pitch(&mut aim) - 440).abs() < 3);
        aim.set(Some(16.0));
        assert!((pitch(&mut aim) - 880).abs() < 3);
        aim.set(None);
        assert!(!aim.mix_into(&mut vec![0.0; RATE as usize * 2], 2));
    }

    #[test]
    fn tests_one_side_after_the_other() {
        let mut test = Test::new(RATE);
        let mut output = vec![0.0; RATE as usize * 2 * 2];
        assert!(!test.mix_into(&mut output, 2));
        let loud = |from: f32, side: usize| {
            let start = (from * RATE as f32) as usize * 2;
            let part = &output[start..start + RATE as usize / 5];
            part.iter().skip(side).step_by(2).any(|x| x.abs() > 0.1)
        };
        assert!(loud(0.2, 0) && !loud(0.2, 1));
        assert!(!loud(1.0, 0) && loud(1.0, 1));
        // One speaker plays both notes.
        let mut single = vec![0.0; RATE as usize * 2];
        Test::new(RATE).mix_into(&mut single, 1);
        assert!(single[RATE as usize..].iter().any(|x| x.abs() > 0.1));
    }
}
