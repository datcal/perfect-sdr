// SPDX-License-Identifier: MPL-2.0

//! Makes up what a dish receives from the transponder, to test without one. The app does not use it, and nothing here
//! transmits.

use std::f64::consts::TAU;

use crate::Complex32;

/// The same random values in every run.
pub struct Noise(u64);

impl Noise {
    pub fn new(seed: u64) -> Self {
        Self(0x1234_5678_9abc_def1 ^ seed.wrapping_mul(0x9e37_79b9_7f4a_7c15))
    }

    /// Between 0 and 1.
    pub fn uniform(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Noise with a power of 1.
    pub fn sample(&mut self) -> Complex32 {
        // Four even numbers are close enough to a normal distribution; their variance is a third.
        let mut part = || (0..4).map(|_| self.uniform()).sum::<f32>() - 2.0;
        Complex32::new(part(), part()) * 1.5f32.sqrt()
    }
}

fn turn(phase: f64) -> Complex32 {
    let (sin, cos) = (phase.fract() * TAU).sin_cos();
    Complex32::new(cos as f32, sin as f32)
}

/// Something like a voice in USB: a changing pitch with its harmonics, syllables and short breaks. The loudest
/// moments have a power of about 1.
pub struct Voice {
    random: Noise,
    phase: f64,
    pitch: f32,
    wanted: f32,
    /// Loudness, and where it is going.
    level: f32,
    goal: f32,
    formants: [f32; 3],
    until: f32,
}

impl Voice {
    pub fn new(seed: u64) -> Self {
        Self {
            random: Noise::new(seed + 100),
            phase: 0.0,
            pitch: 120.0,
            wanted: 120.0,
            level: 0.0,
            goal: 0.0,
            formants: [500.0, 1500.0, 2500.0],
            until: 0.0,
        }
    }

    pub fn next(&mut self, time: f32, rate: f32) -> Complex32 {
        if time >= self.until {
            let pause = self.random.uniform() < 0.2;
            self.goal = match pause {
                true => 0.0,
                false => 0.4 + 0.6 * self.random.uniform(),
            };
            self.wanted = 95.0 + 70.0 * self.random.uniform();
            self.formants = [
                300.0 + 500.0 * self.random.uniform(),
                900.0 + 1200.0 * self.random.uniform(),
                2300.0 + 500.0 * self.random.uniform(),
            ];
            self.until = time + 0.07 + 0.25 * self.random.uniform();
        }
        let near = 1.0 / (0.02 * rate);
        self.level += (self.goal - self.level) * near;
        self.pitch += (self.wanted - self.pitch) * near;
        self.phase = (self.phase + (self.pitch / rate) as f64).fract();
        let mut sum = Complex32::default();
        for harmonic in 3..28 {
            let hz = harmonic as f32 * self.pitch;
            if hz > 2800.0 {
                break;
            }
            let strength: f32 = self
                .formants
                .iter()
                .zip([0.6, 0.45, 0.3])
                .map(|(f, s)| s / (1.0 + ((hz - f) / 120.0).powi(2)))
                .sum();
            sum += turn(self.phase * harmonic as f64) * strength;
        }
        sum * self.level
    }
}

/// Two tones in Hz with a power of 1 that take turns every `length` seconds.
pub fn siren(time: f32, low: f32, high: f32, length: f32) -> Complex32 {
    let tone = match (time / length) as usize % 2 {
        0 => low,
        _ => high,
    };
    turn(time as f64 * tone as f64)
}

/// A voice in USB on the transponder.
#[derive(Clone, Copy, Debug)]
pub struct Station {
    /// In Hz from the beacon.
    pub offset: f64,
    /// Its loudest moments compared with the beacon.
    pub over_beacon_db: f32,
    /// The tones in Hz and the length of each in seconds of a siren as strong as the beacon.
    pub siren: Option<(f32, f32, f32)>,
}

/// What a radio behind the converter receives.
pub struct Transponder {
    rate: f64,
    /// Where the beacon arrives in Hz from the middle of the band.
    pub offset: f64,
    /// Change of `offset` in Hz per second.
    pub creep: f64,
    pub beacon: bool,
    pub station: Option<Station>,
    others: Vec<(Station, Voice, Complex32, Complex32)>,
    crowded: bool,
    voice: Voice,
    /// The voice now and a little later, between which it is interpolated.
    now: Complex32,
    next: Complex32,
    noise: Noise,
    noise_level: f32,
    random: Noise,
    bit: f32,
    samples: u64,
    phase: f64,
}

/// Amplitude of the beacon.
const BEACON: f32 = 0.01;
/// Voices are made for every so many samples.
const COARSE: u64 = 100;

impl Transponder {
    /// `strength` is that of the beacon in dB above the noise in 1 Hz. A dish of 60 cm has about 45.
    pub fn new(sample_rate: u32, offset: f64, strength: f32) -> Self {
        let density = BEACON * BEACON / 10f32.powf(strength / 10.0);
        Self {
            rate: sample_rate as f64,
            offset,
            creep: 0.0,
            beacon: true,
            station: None,
            others: Vec::new(),
            crowded: false,
            voice: Voice::new(1),
            now: Complex32::default(),
            next: Complex32::default(),
            noise: Noise::new(1),
            noise_level: (density * sample_rate as f32).sqrt(),
            random: Noise::new(2),
            bit: 1.0,
            samples: 0,
            phase: 0.0,
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn seconds(&self) -> f64 {
        self.samples as f64 / self.rate
    }

    /// Adds what else is there: voices, a steady carrier, the beacon at the lower edge and data.
    pub fn crowd(&mut self) {
        self.crowded = true;
        for (i, (offset, over_beacon_db)) in [
            (-90_000.0, 0.0),
            (-40_000.0, -6.0),
            (15_000.0, 3.0),
            (72_000.0, -3.0),
        ]
        .into_iter()
        .enumerate()
        {
            let station = Station {
                offset,
                over_beacon_db,
                siren: None,
            };
            let voice = Voice::new(20 + i as u64);
            self.others
                .push((station, voice, Complex32::default(), Complex32::default()));
        }
    }

    /// The next samples.
    pub fn block(&mut self, count: usize) -> Vec<Complex32> {
        (0..count).map(|_| self.sample()).collect()
    }

    fn sample(&mut self) -> Complex32 {
        let time = self.samples as f64 / self.rate;
        let (step, part) = (self.samples / COARSE, self.samples % COARSE);
        if part == 0 {
            let rate = (self.rate / COARSE as f64) as f32;
            if self.station.is_some() {
                self.now = self.next;
                self.next = self.voice.next(step as f32 / rate, rate);
            }
            for (_, voice, now, next) in &mut self.others {
                *now = *next;
                *next = voice.next(step as f32 / rate, rate);
            }
        }
        let part = part as f32 / COARSE as f32;
        let level = |db: f32| 10f32.powf(db / 20.0);

        // Relative to where the beacon is.
        let mut sum = Complex32::default();
        let half = (time * 800.0) as u64;
        let before = ((self.samples.max(1) - 1) as f64 / self.rate * 400.0) as u64;
        if half / 2 != before {
            self.bit = if self.random.uniform() < 0.5 {
                1.0
            } else {
                -1.0
            };
        }
        if self.beacon {
            sum.re += if half.is_multiple_of(2) {
                self.bit
            } else {
                -self.bit
            };
        }
        if let Some(station) = &self.station {
            let voice = self.now + (self.next - self.now) * part;
            let mut sound = voice * level(station.over_beacon_db);
            if let Some((low, high, length)) = station.siren {
                sound += siren(time as f32, low, high, length);
            }
            sum += sound * turn(station.offset * time);
        }
        for (station, _, now, next) in &self.others {
            let voice = now + (next - now) * part;
            sum += voice * level(station.over_beacon_db) * turn(station.offset * time);
        }
        if self.crowded {
            sum += turn(-120_000.0 * time) * 0.7;
            let dash = !((time * 5.0) as u64).is_multiple_of(3);
            sum += turn((-250_000.0 + if dash { 200.0 } else { -200.0 }) * time);
            // Half a circle of phase as well, but without the code of the beacon.
            for (offset, speed) in [
                (-170_000.0, 31.25),
                (-175_000.0, 1200.0),
                (150_000.0, 400.0),
            ] {
                let bit = ((time * speed) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
                let sign = if bit.is_multiple_of(2) { 0.8 } else { -0.8 };
                sum += turn(offset * time) * sign;
            }
        }

        // Tuned to something else, the radio receives nothing of all that.
        if self.offset.abs() > self.rate / 2.0 + 300e3 {
            sum = Complex32::default();
        }
        self.phase = (self.phase + (self.offset + self.creep * time) / self.rate).fract();
        self.samples += 1;
        sum * BEACON * turn(self.phase) + self.noise.sample() * self.noise_level
    }
}
