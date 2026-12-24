// SPDX-License-Identifier: MPL-2.0

use crate::Complex32;

/// Removes the constant part that a receiver adds to its samples.
///
/// It would show as a steady line in the middle of the band, wherever that is. The RTL2832U adds about one step of
/// its 8-bit samples.
///
/// A station there is not lost: its carrier is never exact to a fraction of a hertz, so it turns and has no constant
/// part, and what is taken away is limited to a few steps.
pub struct OffsetFilter {
    mean: Complex32,
    /// How many samples the mean stands for.
    seen: f32,
    /// The mean follows changes within this many samples.
    memory: f32,
}

/// Four steps of an 8-bit sample.
const LIMIT: f32 = 4.0 / 127.5;
/// Short, because the offset can change a while after tuning, when the samples of the old band have all arrived.
const SECONDS: f32 = 0.5;

impl OffsetFilter {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            mean: Complex32::default(),
            seen: 0.0,
            memory: sample_rate as f32 * SECONDS,
        }
    }

    /// Starts anew, for example after tuning.
    pub fn reset(&mut self) {
        self.seen = 0.0;
    }

    pub fn process(&mut self, samples: &mut [Complex32]) {
        if samples.is_empty() {
            return;
        }
        let count = samples.len() as f32;
        let mean = samples.iter().sum::<Complex32>() / count;
        self.seen = (self.seen + count).min(self.memory.max(count));
        self.mean += (mean - self.mean) * (count / self.seen);
        let offset = Complex32::new(
            self.mean.re.clamp(-LIMIT, LIMIT),
            self.mean.im.clamp(-LIMIT, LIMIT),
        );
        for sample in samples {
            *sample -= offset;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 960_000;

    /// Three seconds of a constant part and a carrier, and what is left of them at the end: the constant and the power.
    fn left(offset: f32, carrier: f32, hz: f64) -> (f32, f32) {
        let mut filter = OffsetFilter::new(RATE);
        let mut last = Vec::new();
        for block in 0..3 * RATE as usize / 8192 {
            last = (0..8192)
                .map(|i| {
                    let time = (block * 8192 + i) as f64 / RATE as f64;
                    let angle = (std::f64::consts::TAU * hz * time) as f32;
                    Complex32::from_polar(carrier, angle) + Complex32::new(offset, -offset)
                })
                .collect::<Vec<_>>();
            filter.process(&mut last);
        }
        let count = last.len() as f32;
        (
            (last.iter().sum::<Complex32>() / count).norm(),
            last.iter().map(|x| x.norm_sqr()).sum::<f32>() / count,
        )
    }

    #[test]
    fn follows_a_change_soon() {
        let mut filter = OffsetFilter::new(RATE);
        let step = 1.0 / 127.5;
        let mut run = |offset: f32, seconds: f32| {
            let mut block = Vec::new();
            for _ in 0..(seconds * RATE as f32) as usize / 8192 {
                block = vec![Complex32::new(offset, offset); 8192];
                filter.process(&mut block);
            }
            block[0].re.abs()
        };
        run(0.0, 3.0);
        let left = run(step, 1.5);
        assert!(left < step / 15.0, "{left}");
    }

    #[test]
    fn removes_the_offset_and_keeps_stations() {
        let half_a_step = 0.5 / 127.5;
        assert!(left(half_a_step, 0.0, 0.0).0 < half_a_step / 1000.0);
        // Beside the middle nothing changes.
        let (constant, power) = left(half_a_step, 0.1, 100_000.0);
        assert!(constant < half_a_step / 30.0, "{constant}");
        assert!((power / 0.01 - 1.0).abs() < 0.01, "{power}");
        // A weak station 5 Hz beside the middle keeps its carrier.
        let (_, power) = left(half_a_step, 0.01, 5.0);
        assert!((power / 1e-4 - 1.0).abs() < 0.1, "{power}");
        // A strong one keeps most of it even without any error.
        let (_, power) = left(0.0, 0.3, 0.0);
        assert!(power > 0.06, "{power}");
    }
}
