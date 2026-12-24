// SPDX-License-Identifier: MPL-2.0

//! Makes the sound of a picture, to test the decoder without a radio. The app does not use it, and nothing here
//! transmits.

use std::f64::consts::TAU;

use super::{BLACK, Colors, LEADER, Mode, SYNC, Scan, WHITE};
use crate::AUDIO_RATE;

/// A colorful picture with sharp edges in the size of this mode: three bytes per point, red first.
pub fn picture(mode: Mode) -> Vec<u8> {
    let (width, height) = mode.size();
    let mut pixels = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
            let color = if (u - 0.5).powi(2) + (v - 0.5).powi(2) < 0.04 {
                [230, 60, 40]
            } else if (0.1..0.14).contains(&u) || (0.1..0.14).contains(&v) {
                [250, 250, 250]
            } else {
                [
                    (40.0 + 180.0 * u) as u8,
                    (40.0 + 180.0 * v) as u8,
                    (220.0 - 180.0 * u) as u8,
                ]
            };
            pixels.extend(color);
        }
    }
    pixels
}

/// Tones one after the other, in Hz, each with the time in ms at which it ends.
struct Tones(Vec<(f64, f64)>);

impl Tones {
    fn end(&self) -> f64 {
        self.0.last().map_or(0.0, |t| t.1)
    }

    fn add(&mut self, tone: f64, length: f64) {
        self.0.push((tone, self.end() + length));
    }
}

fn tone(value: f64) -> f64 {
    BLACK + value.clamp(0.0, 255.0) / 255.0 * (WHITE - BLACK)
}

/// Brightness, red difference and blue difference.
fn differences([r, g, b]: [f64; 3]) -> [f64; 3] {
    [
        16.0 + (65.738 * r + 129.057 * g + 25.064 * b) / 256.0,
        128.0 + (112.439 * r - 94.154 * g - 18.285 * b) / 256.0,
        128.0 + (-37.945 * r - 74.494 * g + 112.439 * b) / 256.0,
    ]
}

/// The header and the picture as sound at [`AUDIO_RATE`]. `clock` is how much faster than it should the sender runs,
/// `offset` by how many Hz all tones are wrong.
pub fn sound(mode: Mode, pixels: &[u8], clock: f64, offset: f64) -> Vec<f32> {
    let timing = mode.timing();
    let mut tones = Tones(Vec::new());
    for (tone, length) in [(LEADER, 300.0), (SYNC, 10.0), (LEADER, 300.0), (SYNC, 30.0)] {
        tones.add(tone, length);
    }
    let parity = (timing.code.count_ones() as u8 & 1) << 7;
    for bit in 0..8 {
        let one = (timing.code | parity) >> bit & 1 == 1;
        tones.add(if one { 1100.0 } else { 1300.0 }, 30.0);
    }
    tones.add(SYNC, 30.0);
    if timing.before > 0.0 {
        tones.add(SYNC, timing.before);
    }
    let rgb = |x: usize, y: usize| {
        let at = (y * timing.width + x) * 3;
        [0, 1, 2].map(|c| pixels[at + c] as f64)
    };
    for line in 0..timing.lines() {
        let start = tones.end();
        let row = line * timing.rows();
        // What is sent in this line, in the order of time.
        type Value<'a> = Box<dyn Fn(usize) -> f64 + 'a>;
        let part = |channel: usize, row: usize| -> Value {
            Box::new(move |x| tone(differences(rgb(x, row))[channel]))
        };
        let mut parts: Vec<(Scan, Value)> = match timing.colors {
            Colors::Rgb(scans) => (0..3)
                .map(|c| (scans[c], Box::new(move |x| tone(rgb(x, row)[c])) as Value))
                .collect(),
            Colors::Differences(scans) => (0..3).map(|c| (scans[c], part(c, row))).collect(),
            Colors::Alternating {
                bright,
                difference,
                kind,
            } => vec![
                (bright, part(0, row)),
                (difference, part(1 + row % 2, row)),
                (kind, Box::new(move |_| [BLACK, WHITE][row % 2])),
            ],
            Colors::Pair(scans) => {
                let shared = |c: usize| -> Value {
                    Box::new(move |x| {
                        let [a, b] = [row, row + 1].map(|y| differences(rgb(x, y))[c]);
                        tone((a + b) / 2.0)
                    })
                };
                vec![
                    (scans[0], part(0, row)),
                    (scans[1], shared(1)),
                    (scans[2], shared(2)),
                    (scans[3], part(0, row + 1)),
                ]
            }
        };
        parts.push((timing.sync, Box::new(|_| SYNC)));
        parts.sort_by(|a, b| a.0.start.total_cmp(&b.0.start));
        for (scan, value) in parts {
            let gap = start + scan.start - tones.end();
            if gap > 1e-9 {
                tones.add(BLACK, gap);
            }
            for x in 0..timing.width {
                tones.add(value(x), scan.length / timing.width as f64);
            }
        }
        let rest = start + timing.line - tones.end();
        if rest > 1e-9 {
            tones.add(BLACK, rest);
        }
    }

    let step = 1000.0 * (1.0 + clock) / AUDIO_RATE as f64;
    let (mut sound, mut phase, mut time) = (Vec::new(), 0.0f64, 0.0);
    for (tone, end) in tones.0 {
        while time < end {
            sound.push(0.5 * phase.sin() as f32);
            // The part of the next step that belongs to this tone is good enough as a whole.
            phase = (phase + TAU * (tone + offset) / AUDIO_RATE as f64) % TAU;
            time += step;
        }
    }
    sound
}

/// The same noise in every run, with this effective value.
pub fn noise(count: usize, level: f32) -> impl Iterator<Item = f32> {
    let mut state = 0x1234_5678_9abc_def1u64;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32
    };
    (0..count).map(move |_| {
        // Twelve even numbers between 0 and 1 are close to a normal distribution.
        let sum: f32 = (0..12).map(|_| random()).sum();
        (sum - 6.0) * level
    })
}
