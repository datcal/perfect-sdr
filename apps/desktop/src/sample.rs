// SPDX-License-Identifier: MPL-2.0

//! A made-up radio that shows what the screens look like without a receiver.

use std::f64::consts::TAU;

use perfect_sdr_engine::SpectrumFrame;

pub const RATE: u32 = 2_400_000;
const BINS: usize = perfect_sdr_engine::SPECTRUM_BINS;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Fm,
    Talk,
    Burst,
    Morse,
    Carrier,
    Data,
    Ssb,
    Drift,
    Pulse,
}

/// Frequency and width in kHz, level in dBm, kind, name.
const SIGNALS: &[(f64, f64, f32, Kind, &str)] = &[
    (145_800.0, 6.0, -58.0, Kind::Fm, "ISS voice"),
    (145_825.0, 5.0, -64.0, Kind::Burst, "APRS"),
    (145_650.0, 5.0, -71.0, Kind::Talk, "Repeater"),
    (145_712.5, 4.0, -86.0, Kind::Talk, ""),
    (145_912.0, 0.5, -82.0, Kind::Morse, "Beacon"),
    (145_593.0, 0.25, -79.0, Kind::Carrier, ""),
    (145_990.0, 8.0, -97.0, Kind::Data, ""),
    (145_950.0, 2.4, -88.0, Kind::Ssb, ""),
    (145_862.0, 0.7, -101.0, Kind::Drift, ""),
    (437_800.0, 6.0, -63.0, Kind::Fm, "ISS repeater"),
    (437_550.0, 5.0, -83.0, Kind::Burst, ""),
    (437_700.0, 0.4, -86.0, Kind::Morse, "CW beacon"),
    (437_910.0, 9.0, -90.0, Kind::Data, "Telemetry"),
    (437_645.0, 1.2, -97.0, Kind::Drift, ""),
    (437_995.0, 0.25, -92.0, Kind::Carrier, ""),
    (436_795.0, 6.0, -74.0, Kind::Talk, "SO-50"),
    (1_090_000.0, 900.0, -86.0, Kind::Pulse, "ADS-B"),
    (103_400.0, 75.0, -48.0, Kind::Fm, "Local FM"),
    (103_100.0, 75.0, -66.0, Kind::Fm, ""),
    (103_800.0, 75.0, -72.0, Kind::Fm, ""),
];

/// Frequencies (Hz) and names of the signals that have one.
pub fn names() -> Vec<(f64, &'static str)> {
    SIGNALS
        .iter()
        .filter(|s| !s.4.is_empty())
        .map(|s| (s.0 * 1e3, s.4))
        .collect()
}

/// Always the same number between 0 and 1 for the same input.
fn random(n: f64) -> f64 {
    ((n * 127.1 + 11.7).sin() * 43_758.545_3).rem_euclid(1.0)
}

/// Changes smoothly with `t`.
fn wander(t: f64, seed: f64) -> f64 {
    let (i, f) = (t.floor(), t.fract());
    let u = f * f * (3.0 - 2.0 * f);
    random(i + seed * 57.0) * (1.0 - u) + random(i + 1.0 + seed * 57.0) * u
}

/// The spectrum around `center` at step `step`; there are about 14 steps per second.
pub fn frame(center: f64, step: u64) -> SpectrumFrame {
    let t = step as f64;
    let bin = RATE as f64 / 1e3 / BINS as f64; // kHz
    let mut power = vec![0.0f64; BINS];
    for (i, &(freq, width, level, kind, _)) in SIGNALS.iter().enumerate() {
        let seed = i as f64;
        let (fast, slow) = (wander(t * 0.55, seed), wander(t * 0.23, seed + 9.0));
        let (mut f, mut w, mut on) = (freq, width, 1.0);
        match kind {
            Kind::Fm => w *= 0.4 + 0.6 * fast,
            Kind::Talk => {
                on = f64::from(wander(t * 0.028, seed + 3.0) > 0.42);
                w *= 0.4 + 0.6 * fast;
            }
            Kind::Burst => on = f64::from(wander(t * 0.17, seed + 3.0) > 0.66),
            Kind::Morse => on = f64::from(!(step / 2 % 7).is_multiple_of(3)),
            Kind::Ssb => {
                on = f64::from(fast > 0.25);
                w *= 0.5 + 0.5 * slow;
            }
            Kind::Drift => f += 30.0 * ((t * 0.006 + 1.0).sin() * 2.4).tanh(),
            Kind::Pulse => on = if fast > 0.5 { 1.0 } else { 0.2 },
            Kind::Carrier | Kind::Data => {}
        }
        let half = (w / 2.0).max(bin * 0.75);
        let middle = (f - center / 1e3) / bin + BINS as f64 / 2.0;
        let reach = half / bin * 3.2 + 3.0;
        if on == 0.0 || middle + reach < 0.0 || middle - reach > BINS as f64 {
            continue;
        }
        let narrower = if matches!(kind, Kind::Fm | Kind::Talk) {
            (1.0 - w / width) * 5.0
        } else {
            0.0
        };
        let amplitude = 10f64.powf((level as f64 + narrower) / 10.0) * on;
        let from = (middle - reach).max(0.0) as usize;
        let to = ((middle + reach).max(0.0) as usize).min(BINS);
        for (x, p) in power.iter_mut().enumerate().take(to).skip(from) {
            let d = (x as f64 - middle).abs() * bin / half;
            let shape = if kind == Kind::Data {
                1.0 / (1.0 + d.powi(14))
            } else {
                1.0 / (1.0 + (d * 0.95).powf(5.5))
            };
            *p += amplitude * shape;
        }
    }
    let levels = power
        .iter()
        .enumerate()
        .map(|(x, p)| {
            let noise =
                random((x as f64 + t * 0.37) * 1.7) + random((x as f64 - t * 0.61) * 2.3) - 1.0;
            let floor = -111.0 + 1.2 * (x as f64 / BINS as f64 * TAU / 2.0).sin();
            (10.0 * (p + 10f64.powf(floor / 10.0)).log10() + noise * 3.0) as f32
        })
        .collect();
    SpectrumFrame {
        center,
        sample_rate: RATE,
        levels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_a_signal_where_it_belongs() {
        let frame = frame(145_900_000.0, 100);
        let bin =
            |hz: f64| ((hz - 145_900_000.0) / RATE as f64 * BINS as f64) as i64 + BINS as i64 / 2;
        assert!(frame.levels[bin(145_800_000.0) as usize] > -70.0);
        assert!(frame.levels[bin(146_500_000.0) as usize] < -100.0);
    }
}
