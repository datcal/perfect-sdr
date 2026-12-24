// SPDX-License-Identifier: MPL-2.0

//! Signals of every kind, to test with. Nothing here transmits.

use std::f64::consts::TAU;

use num_complex::Complex32;

use crate::sstv::test_signal::noise;
use crate::{AUDIO_RATE, sstv};

/// Even numbers between 0 and 1, the same in every run.
pub struct Chance(u64);

impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() * count as f64) as usize
    }
}

fn turn(phases: impl Iterator<Item = f64>) -> Vec<Complex32> {
    phases
        .map(|p| Complex32::from_polar(1.0, (p % TAU) as f32))
        .collect()
}

pub fn carrier(rate: f64, count: usize) -> Vec<Complex32> {
    turn((0..count).map(|i| TAU * 13.0 * i as f64 / rate))
}

/// Frequency modulation with values from -1 to 1.
pub fn fm(rate: f64, sound: &[f32], deviation: f64) -> Vec<Complex32> {
    let mut phase = 0.0;
    turn(sound.iter().map(|s| {
        phase += TAU * deviation * *s as f64 / rate;
        phase
    }))
}

/// Something with the rhythm and the tones of a voice, from -1 to 1: harmonics of a changing pitch that vowels shape.
pub fn voice(rate: f64, count: usize, seed: u64) -> Vec<f32> {
    let mut chance = Chance::new(seed);
    let mut sound = Vec::with_capacity(count);
    let mut phase = 0.0;
    while sound.len() < count {
        let length = (rate * (0.09 + 0.16 * chance.next())) as usize;
        let (pitch, glide) = (100.0 + 80.0 * chance.next(), 30.0 * (chance.next() - 0.5));
        let vowel = [
            300.0 + 500.0 * chance.next(),
            900.0 + 1300.0 * chance.next(),
            2500.0,
        ];
        let loud = if chance.next() < 0.22 {
            0.0
        } else {
            0.4 + 0.6 * chance.next()
        };
        let weights: Vec<f64> = (1..30)
            .map(|h| {
                let hz = h as f64 * pitch;
                let near = |center: f64, width: f64| (-((hz - center) / width).powi(2)).exp();
                let shape = near(vowel[0], 160.0)
                    + 0.5 * near(vowel[1], 220.0)
                    + 0.2 * near(vowel[2], 300.0);
                shape * f64::from((280.0..2_800.0).contains(&hz))
            })
            .collect();
        let hiss = chance.next() < 0.2;
        for i in 0..length {
            let t = i as f64 / length as f64;
            phase += TAU * (pitch + glide * t) / rate;
            let sum: f64 = match hiss {
                true => (8..24)
                    .map(|h| (phase * h as f64 * 1.013 + (h * h) as f64).sin() * 0.12)
                    .sum(),
                false => weights
                    .iter()
                    .enumerate()
                    .map(|(h, w)| w * (phase * (h + 1) as f64).sin())
                    .sum(),
            };
            sound.push((sum * loud * (t * TAU / 2.0).sin()) as f32);
        }
    }
    sound.truncate(count);
    let most = sound.iter().fold(0.01f32, |m, s| m.max(s.abs()));
    // Transmitters lift the quiet parts.
    sound.iter_mut().for_each(|s| *s = (*s / most * 2.5).tanh());
    sound
}

pub fn am(sound: &[f32], depth: f32) -> Vec<Complex32> {
    sound
        .iter()
        .map(|s| Complex32::new(1.0 + depth * s, 0.0))
        .collect()
}

/// One sideband, 1500 Hz beside the carrier in the middle.
pub fn sideband(rate: f64, sound: &[f32], upper: bool) -> Vec<Complex32> {
    let middle = if upper { 1_500.0 } else { -1_500.0 };
    let turned: Vec<_> = sound
        .iter()
        .enumerate()
        .map(|(i, s)| Complex32::from_polar(*s, (-TAU * middle * i as f64 / rate % TAU) as f32))
        .collect();
    let mut kept = Vec::new();
    let taps = crate::lowpass_taps(rate as f32, 1_350.0, 300.0);
    crate::DecimatingFir::new(taps, 1).process(&turned, &mut kept);
    kept
}

pub fn morse(rate: f64, count: usize, words_per_minute: f64, seed: u64) -> Vec<Complex32> {
    let mut chance = Chance::new(seed);
    let dot = rate * 1.2 / words_per_minute;
    let mut keys = Vec::with_capacity(count);
    while keys.len() < count {
        for _ in 0..1 + chance.below(4) {
            let on = if chance.next() < 0.5 { 1.0 } else { 3.0 };
            keys.resize(keys.len() + (dot * on) as usize, 1.0);
            keys.resize(keys.len() + dot as usize, 0.0);
        }
        keys.resize(keys.len() + (dot * 2.0) as usize, 0.0f32);
    }
    // Soft edges of 5 ms, as every good transmitter has them.
    let length = (rate * 0.005) as usize;
    let mut sum = 0.0;
    (0..count)
        .map(|i| {
            sum += keys[i] - if i >= length { keys[i - length] } else { 0.0 };
            Complex32::new(sum / length as f32, 0.0)
        })
        .collect()
}

pub fn keyed(rate: f64, count: usize, baud: f64, seed: u64) -> Vec<Complex32> {
    let mut chance = Chance::new(seed);
    let bits: Vec<f32> = (0..count).map(|_| f32::from(chance.next() < 0.5)).collect();
    (0..count)
        .map(|i| {
            let on = bits[(i as f64 * baud / rate) as usize];
            Complex32::from_polar(on, (TAU * 40.0 * i as f64 / rate % TAU) as f32)
        })
        .collect()
}

/// Jumps between `levels` frequencies, rounded like GMSK if `soft`.
pub fn shifted(
    rate: f64,
    count: usize,
    baud: f64,
    shift: f64,
    levels: usize,
    soft: bool,
    seed: u64,
) -> Vec<Complex32> {
    let mut chance = Chance::new(seed);
    let steps: Vec<f32> = (0..count)
        .map(|_| chance.below(levels) as f32 / (levels - 1) as f32 * 2.0 - 1.0)
        .collect();
    let mut wave: Vec<f32> = (0..count)
        .map(|i| steps[(i as f64 * baud / rate) as usize])
        .collect();
    if soft {
        let mut kept = Vec::new();
        let taps = crate::lowpass_taps(rate as f32, baud as f32 * 0.5, baud as f32);
        crate::DecimatingFir::new(taps, 1).process(&wave, &mut kept);
        wave = kept;
    }
    fm(rate, &wave, shift / 2.0)
}

/// Jumps between two frequencies that take as long as a symbol, so that they have no clear moment.
pub fn gliding(rate: f64, count: usize, baud: f64, shift: f64, seed: u64) -> Vec<Complex32> {
    let mut chance = Chance::new(seed);
    let steps: Vec<f32> = (0..count)
        .map(|_| chance.below(2) as f32 * 2.0 - 1.0)
        .collect();
    let wave: Vec<f32> = (0..count)
        .map(|i| {
            let at = i as f64 * baud / rate;
            let (now, part) = (at as usize, at.fract() as f32);
            steps[now] * (1.0 - part) + steps[now + 1] * part
        })
        .collect();
    fm(rate, &wave, shift / 2.0)
}

/// Phase jumps through a root raised cosine filter.
pub fn phases(rate: f64, count: usize, baud: f64, order: usize, seed: u64) -> Vec<Complex32> {
    let mut chance = Chance::new(seed);
    let (length, roll) = (rate / baud, 0.35);
    let pulse = |t: f64| {
        let t = t.abs();
        let pi = TAU / 2.0;
        if t < 1e-6 {
            1.0 - roll + 4.0 * roll / pi
        } else if (t - 1.0 / (4.0 * roll)).abs() < 1e-6 {
            let a = pi / (4.0 * roll);
            roll / 2f64.sqrt() * ((1.0 + 2.0 / pi) * a.sin() + (1.0 - 2.0 / pi) * a.cos())
        } else {
            ((pi * t * (1.0 - roll)).sin() + 4.0 * roll * t * (pi * t * (1.0 + roll)).cos())
                / (pi * t * (1.0 - (4.0 * roll * t).powi(2)))
        }
    };
    let mut wave = vec![Complex32::default(); count];
    let reach = (length * 5.0) as i64;
    for n in 0..(count as f64 / length) as usize {
        let angle = TAU * chance.below(order) as f64 / order as f64;
        let middle = n as f64 * length;
        for i in (middle as i64 - reach).max(0)..(middle as i64 + reach).min(count as i64) {
            let height = pulse((i as f64 - middle) / length);
            wave[i as usize] += Complex32::from_polar(height as f32, angle as f32);
        }
    }
    wave
}

/// Reversals of the phase that fade over a whole symbol, as in PSK31.
pub fn soft_phases(rate: f64, count: usize, baud: f64, seed: u64) -> Vec<Complex32> {
    let mut chance = Chance::new(seed);
    let signs: Vec<f64> = (0..count)
        .map(|_| if chance.next() < 0.5 { 1.0 } else { -1.0 })
        .collect();
    (0..count)
        .map(|i| {
            let at = i as f64 * baud / rate;
            let (n, part) = (at as usize, 0.5 - 0.5 * (at.fract() * TAU / 2.0).cos());
            Complex32::new((signs[n] * (1.0 - part) + signs[n + 1] * part) as f32, 0.0)
        })
        .collect()
}

/// Tones of 1200 and 2200 Hz as sound.
pub fn packet_sound(rate: f64, count: usize, seed: u64) -> Vec<f32> {
    let mut chance = Chance::new(seed);
    let bits: Vec<bool> = (0..count).map(|_| chance.next() < 0.5).collect();
    let mut phase = 0.0;
    (0..count)
        .map(|i| {
            let tone = if bits[(i as f64 * 1200.0 / rate) as usize] {
                1200.0
            } else {
                2200.0
            };
            phase += TAU * tone / rate;
            phase.sin() as f32
        })
        .collect()
}

/// A picture as sound, somewhere after its beginning.
pub fn picture_sound(rate: f64, count: usize) -> Vec<f32> {
    let mode = sstv::Mode::ALL[0];
    let sound = sstv::test_signal::sound(mode, &sstv::test_signal::picture(mode), 1.0, 0.0);
    let step = AUDIO_RATE as f64 / rate;
    (0..count)
        .map(|i| {
            let at = (i as f64 * step + 96_000.0) % (sound.len() - 1) as f64;
            let (n, part) = (at as usize, at.fract() as f32);
            sound[n] + (sound[n + 1] - sound[n]) * part
        })
        .collect()
}

/// Music and the 19 kHz tone of a station in stereo.
pub fn station(rate: f64, count: usize, seed: u64) -> Vec<Complex32> {
    let voices = [voice(rate, count, seed), voice(rate, count, seed + 1)];
    let sound: Vec<f32> = (0..count)
        .map(|i| {
            let t = i as f64 / rate;
            let side = (TAU * 38_000.0 * t).sin() as f32 * voices[1][i] * 0.3;
            let bass = (TAU * 90.0 * t).sin() as f32 * 0.3;
            voices[0][i] * 0.4 + bass + side + 0.09 * (TAU * 19_000.0 * t).sin() as f32
        })
        .collect();
    fm(rate, &sound, 75e3)
}

/// Many carriers side by side, each with data of its own.
pub fn carriers(rate: f64, count: usize, width: f64, seed: u64) -> Vec<Complex32> {
    let wide = hiss(count, 1.0, seed);
    let mut kept = Vec::new();
    let taps = crate::lowpass_taps(rate as f32, width as f32 / 2.0, width as f32 / 12.0);
    crate::DecimatingFir::new(taps, 1).process(&wide, &mut kept);
    kept
}

/// Noise with this average power.
pub fn hiss(count: usize, power: f32, seed: u64) -> Vec<Complex32> {
    let level = (power / 2.0).sqrt();
    let skip = seed as usize % 97 * 2;
    let values: Vec<f32> = noise(count * 2 + skip, level).skip(skip).collect();
    values
        .chunks_exact(2)
        .map(|v| Complex32::new(v[0], v[1]))
        .collect()
}

/// Puts the signal `offset` Hz beside the middle, with this strength compared with the noise in `width` Hz. The noise has
/// a power of 1 per hertz.
pub fn receive(
    signal: &[Complex32],
    rate: f64,
    offset: f64,
    snr_db: f32,
    width: f32,
    seed: u64,
) -> Vec<Complex32> {
    let power = signal.iter().map(|x| x.norm_sqr()).sum::<f32>() / signal.len() as f32;
    let gain = (10f32.powf(snr_db / 10.0) * width / power).sqrt();
    let noise = hiss(signal.len(), rate as f32, seed);
    let moved = signal.iter().enumerate().map(|(i, x)| {
        x * Complex32::from_polar(gain, (TAU * offset * i as f64 / rate % TAU) as f32)
    });
    moved.zip(noise).map(|(x, n)| x + n).collect()
}
