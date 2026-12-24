// SPDX-License-Identifier: MPL-2.0

//! What can be measured in a signal without knowing what it is.

use std::f32::consts::TAU;

use num_complex::Complex32;
use rustfft::FftPlanner;

use crate::{DecimatingFir, lowpass_taps, power_db};

/// Narrower signals are examined with this width in Hz, or keying would be smeared.
const NARROWEST: f32 = 120.0;
/// How far from the middle the samples are good, as a part of their rate. Beyond, there are echoes of other signals.
pub const SEEN: f32 = 0.33;
/// Samples per hertz of width that the signal is examined with.
const SAMPLES: f32 = 4.0;

/// Something that happens in regular intervals.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Per second.
    pub rate: f32,
    /// How far it stands out; noise alone reaches about 20.
    pub strength: f32,
}

/// The frequencies a signal jumps between.
#[derive(Clone, Copy, Debug)]
pub struct Levels {
    pub count: u8,
    /// From the lowest to the highest, in Hz.
    pub shift: f32,
    pub fit: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Phases {
    pub count: u8,
    pub strength: f32,
}

/// What is heard in FM, and how well it fits.
#[derive(Clone, Copy, Debug)]
pub enum Sound {
    Packet(f32),
    Picture(f32),
}

#[derive(Debug)]
pub struct Features {
    pub offset: f32,
    pub width: f32,
    /// The signal goes on where nothing can be seen any more.
    pub cut: bool,
    pub snr_db: f32,
    /// Part of the power that is in one steady line, and where that is in Hz.
    pub line: f32,
    pub line_at: f32,
    /// How much the strength changes while there is a signal: 0 for FM, about 1 for noise.
    pub variation: f32,
    /// The same, but with short dips.
    pub dips: f32,
    /// How clearly the signal is switched on and off, and for how many seconds it is on at once.
    pub keyed: f32,
    /// How well the signal keeps its phase while it is on.
    pub coherence: f32,
    pub pulse: f32,
    /// How much the loudness changes from one syllable to the next.
    pub syllables: f32,
    /// Power of the weaker side beside the line, as part of the stronger side.
    pub balance: f32,
    /// Above 0 if most of the power is in the lower half.
    pub lean: f32,
    /// Changes of the frequency, and of the strength.
    pub shifts: Option<Clock>,
    pub pulses: Option<Clock>,
    pub levels: Option<Levels>,
    pub phases: Option<Phases>,
    pub sound: Option<Sound>,
    /// The tone at 19 kHz of FM stations in stereo.
    pub pilot: bool,
}

/// Power per hertz, lowest frequency first.
pub fn density(samples: &[Complex32], rate: f32, size: usize) -> Vec<f32> {
    let fft = FftPlanner::new().plan_fft_forward(size);
    let window: Vec<f32> = (0..size)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / size as f32).cos())
        .collect();
    let mut sums = vec![0.0f32; size];
    let mut blocks = 0;
    for start in (0..samples.len().saturating_sub(size - 1)).step_by(size / 2) {
        let mut work: Vec<_> = samples[start..start + size]
            .iter()
            .zip(&window)
            .map(|(x, w)| x * w)
            .collect();
        fft.process(&mut work);
        for (i, sum) in sums.iter_mut().enumerate() {
            *sum += work[(i + size / 2) % size].norm_sqr();
        }
        blocks += 1;
    }
    let scale = rate * window.iter().map(|w| w * w).sum::<f32>() * blocks.max(1) as f32;
    sums.iter_mut().for_each(|s| *s /= scale);
    sums
}

/// Mean of the values around each one.
fn smooth(values: &[f32], reach: usize) -> Vec<f32> {
    let mut sums = Vec::with_capacity(values.len() + 1);
    let mut sum = 0.0f64;
    sums.push(sum);
    for v in values {
        sum += *v as f64;
        sums.push(sum);
    }
    (0..values.len())
        .map(|i| {
            let (from, to) = (i.saturating_sub(reach), (i + reach + 1).min(values.len()));
            ((sums[to] - sums[from]) / (to - from) as f64) as f32
        })
        .collect()
}

pub fn quantile(values: &[f32], part: f32) -> f32 {
    let mut sorted = values.to_vec();
    let at = ((sorted.len() - 1) as f32 * part) as usize;
    *sorted.select_nth_unstable_by(at, f32::total_cmp).1
}

fn mean(values: &[f32]) -> f32 {
    (values.iter().map(|v| *v as f64).sum::<f64>() / values.len().max(1) as f64) as f32
}

/// Moves `by` Hz to the middle, keeps what is within `cutoff` of it, and lowers the rate by a whole number.
fn channel(
    samples: &[Complex32],
    rate: f32,
    by: f32,
    cutoff: f32,
    transition: f32,
    decimation: usize,
) -> Vec<Complex32> {
    let step = -std::f64::consts::TAU * by as f64 / rate as f64;
    let turned: Vec<_> = samples
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x * Complex32::from_polar(1.0, (step * i as f64 % std::f64::consts::TAU) as f32)
        })
        .collect();
    let taps = lowpass_taps(rate, cutoff, transition.min(rate / 4.0));
    let delay = taps.len() / 2 / decimation;
    let mut filtered = Vec::new();
    DecimatingFir::new(taps, decimation.max(1)).process(&turned, &mut filtered);
    // What comes before is only the filter filling up.
    filtered.split_off(delay.min(filtered.len()))
}

/// The most regular thing between two rates, compared with what is around it.
fn regular(values: &[Complex32], rate: f32, low: f32, high: f32) -> Option<Clock> {
    let size = values.len().next_power_of_two().min(1 << 20);
    let mut work: Vec<_> = values.iter().take(size).copied().collect();
    let count = work.len();
    for (i, x) in work.iter_mut().enumerate() {
        *x *= 0.5 - 0.5 * (TAU * i as f32 / count as f32).cos();
    }
    work.resize(size, Complex32::default());
    FftPlanner::new().plan_fft_forward(size).process(&mut work);
    let powers: Vec<f32> = (0..size)
        .map(|i| work[(i + size / 2) % size].norm_sqr())
        .collect();
    // Wide enough that a line, which is a few values wide, does not hide itself.
    let around = smooth(&powers, (size / 512).clamp(32, 400));
    let place = |hz: f32| ((hz / rate + 0.5) * size as f32).clamp(1.0, size as f32 - 2.0) as usize;
    let best = (place(low)..=place(high)).max_by(|a, b| {
        let ratio = |i: usize| powers[i] / around[i].max(f32::MIN_POSITIVE);
        ratio(*a).total_cmp(&ratio(*b))
    })?;
    let reach = (size / 512).clamp(32, 400);
    let others = around[best] * (2 * reach + 1) as f32
        - powers[best.saturating_sub(4)..(best + 5).min(size)]
            .iter()
            .sum::<f32>();
    let others = (others / (2 * reach - 8) as f32).max(f32::MIN_POSITIVE);
    // Between two values.
    let (a, b, c) = (
        powers[best - 1].max(1e-30).ln(),
        powers[best].max(1e-30).ln(),
        powers[best + 1].max(1e-30).ln(),
    );
    let bend = a - 2.0 * b + c;
    let part = if bend < 0.0 {
        0.5 * (a - c) / bend
    } else {
        0.0
    };
    Some(Clock {
        rate: ((best as f32 + part.clamp(-0.5, 0.5)) / size as f32 - 0.5) * rate,
        strength: powers[best] / others,
    })
}

fn real(values: &[f32]) -> Vec<Complex32> {
    let middle = mean(values);
    values
        .iter()
        .map(|v| Complex32::new(v - middle, 0.0))
        .collect()
}

/// Frequency from one sample to the next, in Hz.
fn turning(samples: &[Complex32], rate: f32) -> Vec<f32> {
    let pairs = samples.windows(2);
    pairs
        .map(|w| (w[1] * w[0].conj()).arg() / TAU * rate)
        .collect()
}

/// How often the frequency changes.
fn changes(
    frequency: &[f32],
    active: &[bool],
    rate: f32,
    low: f32,
    high: f32,
) -> (Vec<f32>, Option<Clock>) {
    let smoothed = smooth(frequency, 1);
    let mut jumps: Vec<f32> = (0..smoothed.len())
        .map(
            |i| match i >= 2 && i + 2 < smoothed.len() && active[i - 2] && active[i + 2] {
                true => (smoothed[i + 2] - smoothed[i - 2]).powi(2),
                false => 0.0,
            },
        )
        .collect();
    // A click must not count more than many changes.
    let most = mean(&jumps) * 6.0;
    jumps.iter_mut().for_each(|j| *j = j.min(most));
    let jumps_only = real(&jumps);
    let mut clock = regular(&jumps_only, rate, low, high);
    // Sharp jumps are also regular in multiples of their clock, sometimes more clearly.
    if let Some(found) = clock.filter(|c| c.strength > 25.0) {
        let slower = (2..=8)
            .rev()
            .map(|n| found.rate / n as f32)
            .filter(|r| *r > low);
        let is_real = |c: &Clock| c.strength > (found.strength * 0.02).max(30.0);
        let mut slower = slower.filter_map(|r| regular(&jumps_only, rate, r * 0.998, r * 1.002));
        clock = slower.find(is_real).or(clock);
    }
    (jumps, clock)
}

/// The frequencies in the middle between two changes, or `late` by this part of the time between them.
fn symbols(
    frequency: &[f32],
    jumps: &[f32],
    active: &[bool],
    rate: f32,
    clock: f32,
    late: f32,
) -> Vec<f32> {
    let length = rate / clock;
    let block = ((length * 100.0) as usize).max(1);
    let mut found = Vec::new();
    for start in (0..frequency.len()).step_by(block) {
        let end = (start + block).min(frequency.len());
        // The clock is measured again for every block, so that a small error does not add up.
        let sum: Complex32 = (start..end)
            .map(|i| Complex32::from_polar(jumps[i], -TAU * ((i as f32 / length).fract())))
            .sum();
        let first = (-sum.arg() / TAU).rem_euclid(1.0) + 0.5 + late;
        let mut at = ((start as f32 / length).floor() + first) * length;
        while at < end as f32 {
            let (from, to) = (at - length * 0.12, at + length * 0.12);
            let (from, to) = (from.round().max(0.0) as usize, to.round() as usize);
            if from >= start && to < end && (from..=to).all(|i| active[i]) {
                found.push(mean(&frequency[from..=to]));
            }
            at += length;
        }
    }
    found
}

/// Whether the values gather around two or four even steps.
fn levels(values: &[f32]) -> Option<Levels> {
    if values.len() < 40 {
        return None;
    }
    // Clicks are not frequencies.
    let (low, high) = (quantile(values, 0.02), quantile(values, 0.98));
    let values: Vec<f32> = values
        .iter()
        .copied()
        .filter(|v| (low..=high).contains(v))
        .collect();
    let middle = mean(&values);
    let spread = mean(
        &values
            .iter()
            .map(|v| (v - middle).powi(2))
            .collect::<Vec<_>>(),
    )
    .sqrt();
    let gather = |starts: &[f32]| {
        let mut centers = starts.to_vec();
        let mut groups = Vec::new();
        for _ in 0..12 {
            groups = vec![Vec::new(); centers.len()];
            for v in &values {
                let nearest = (0..centers.len())
                    .min_by(|a, b| (v - centers[*a]).abs().total_cmp(&(v - centers[*b]).abs()));
                groups[nearest.unwrap_or(0)].push(*v);
            }
            for (center, group) in centers.iter_mut().zip(&groups) {
                if !group.is_empty() {
                    *center = mean(group);
                }
            }
        }
        let errors = centers.iter().zip(&groups);
        let error: f32 = errors
            .flat_map(|(c, g)| g.iter().map(move |v| (v - c).powi(2)))
            .sum();
        let smallest = groups.iter().map(Vec::len).min().unwrap_or(0);
        (
            centers,
            (error / values.len() as f32).sqrt(),
            smallest as f32 / values.len() as f32,
        )
    };
    let fit = |error: f32, half: f32, most: f32, least: f32| {
        ((most - error / half.max(1e-9)) / (most - least)).clamp(0.0, 1.0)
    };
    let (two, error, smallest) = gather(&[middle - spread, middle + spread]);
    let shift = two[1] - two[0];
    let as_two = fit(error, shift / 2.0, 0.42, 0.3) * f32::from(smallest > 0.1);
    let step = spread / 5f32.sqrt();
    let (four, error, smallest) = gather(&[-3.0, -1.0, 1.0, 3.0].map(|n| middle + n * step));
    let gaps = [four[1] - four[0], four[2] - four[1], four[3] - four[2]];
    let (widest, closest) = (
        gaps.iter().copied().fold(0.0, f32::max),
        gaps.iter().copied().fold(f32::MAX, f32::min),
    );
    let even = widest < closest * 1.5 && smallest > 0.06;
    let as_four = fit(error, (four[3] - four[0]) / 6.0, 0.6, 0.45) * f32::from(even);
    let best = if as_two >= as_four {
        Levels {
            count: 2,
            shift,
            fit: as_two,
        }
    } else {
        Levels {
            count: 4,
            shift: four[3] - four[0],
            fit: as_four,
        }
    };
    (best.fit > 0.0).then_some(best)
}

/// Recognizes tones that are sent through FM.
fn sound(audio: &[f32], rate: f32) -> Option<Sound> {
    if audio.len() < 1000 {
        return None;
    }
    let middle = mean(audio);
    let most = quantile(
        &audio.iter().map(|a| (a - middle).abs()).collect::<Vec<_>>(),
        0.98,
    );
    let audio: Vec<_> = audio
        .iter()
        .map(|a| Complex32::new((a - middle).clamp(-most, most), 0.0))
        .collect();
    let total = mean(&audio.iter().map(|a| a.norm_sqr()).collect::<Vec<_>>());
    let decimation = ((rate / 9_600.0) as usize).max(1);
    let tones = channel(&audio, rate, 1_700.0, 1_000.0, 500.0, decimation);
    let rate = rate / decimation as f32;
    if tones.len() < 1000 {
        return None;
    }
    let powers: Vec<f32> = tones.iter().map(|t| t.norm_sqr()).collect();
    let power = mean(&powers);
    // Half of a tone is at the negative frequency, which was taken away.
    let inside = 2.0 * power / total.max(f32::MIN_POSITIVE);
    let loud: Vec<bool> = smooth(&powers, 2)
        .iter()
        .map(|p| *p > power * 0.25)
        .collect();
    let steady = loud.iter().filter(|l| **l).count() as f32 / loud.len() as f32;
    if inside < 0.55 || steady < 0.5 {
        return None;
    }
    let pitch = turning(&tones, rate);
    let (jumps, clock) = changes(&pitch, &loud, rate, 1_100.0, 1_300.0);
    let packet = clock.map_or(0.0, |c| ((c.strength - 25.0) / 35.0).clamp(0.0, 1.0));
    if packet > 0.0 {
        let clock = clock.map_or(1_200.0, |c| c.rate);
        let found = levels(&symbols(&pitch, &jumps, &loud, rate, clock, 0.0));
        if found.is_some_and(|l| l.count == 2 && (500.0..1_300.0).contains(&l.shift)) {
            return Some(Sound::Packet(packet));
        }
    }
    let heard: Vec<f32> = smooth(&pitch, 2)
        .into_iter()
        .zip(&loud)
        .filter(|p| *p.1)
        .map(|p| p.0 + 1_700.0)
        .collect();
    let part = |low: f32, high: f32| {
        heard.iter().filter(|p| (low..high).contains(*p)).count() as f32 / heard.len().max(1) as f32
    };
    // Brightness from 1500 to 2300 Hz, and pulses of 1200 Hz between the lines.
    let (picture, pulses) = (part(1_450.0, 2_350.0), part(1_100.0, 1_300.0));
    let fits =
        steady > 0.93 && picture > 0.75 && picture + pulses > 0.88 && (0.01..0.2).contains(&pulses);
    fits.then_some(Sound::Picture(0.9))
}

/// How much the power changes besides what `noise` adds to it.
fn variation(powers: &[f32], noise: f32) -> f32 {
    if powers.len() < 64 {
        return 0.0;
    }
    let power = mean(powers);
    let signal = (power - noise).max(power * 0.05);
    let square = mean(&powers.iter().map(|p| p * p).collect::<Vec<_>>());
    ((square - 4.0 * signal * noise - 2.0 * noise * noise) / (signal * signal) - 1.0).max(0.0)
}

impl Features {
    pub fn measure(samples: &[Complex32], rate: f32, reach: f32, noise: f32) -> Option<Self> {
        let size = ((rate / reach * 200.0) as usize)
            .next_power_of_two()
            .clamp(256, 16_384)
            .min((samples.len() / 8 + 1).next_power_of_two() / 2);
        if size < 128 {
            return None;
        }
        let bin = rate / size as f32;
        let hz = |i: usize| (i as f32 - size as f32 / 2.0) * bin;
        let powers = density(samples, rate, size);
        let inside: Vec<usize> = (0..size).filter(|i| hz(*i).abs() <= reach).collect();
        let (first, last) = (*inside.first()?, *inside.last()?);

        // The noise beside the signal is the better measure, unless the signal fills everything.
        let own = quantile(&powers[first..=last], 0.15) * 1.1;
        let noise = if own < noise * 4.0 { own } else { noise };
        let smoothed = smooth(&powers, 3);
        let strong = |i: usize| smoothed[i] > noise * 1.8;
        let gap = ((reach * 0.25 / bin) as usize).max(3);
        let mut groups: Vec<(usize, usize, f32)> = Vec::new();
        for i in (first..=last).filter(|i| strong(*i)) {
            let power = powers[i] - noise;
            match groups.last_mut() {
                Some(g) if i - g.1 <= gap => (g.1, g.2) = (i, g.2 + power),
                _ => groups.push((i, i, power)),
            }
        }
        let (from, to, _) = groups.into_iter().max_by(|a, b| a.2.total_cmp(&b.2))?;
        // It can go on beside the marked part, until it is lost in the noise or something else begins.
        let beyond = |edge: usize, outwards: &mut dyn Iterator<Item = usize>| {
            let (mut end, mut least) = (edge, smoothed[edge]);
            for i in outwards.take_while(|i| hz(*i).abs() <= rate * SEEN) {
                if !strong(i) || smoothed[i] > least * 5.0 {
                    return (end, false);
                }
                (end, least) = (i, least.min(smoothed[i]));
            }
            (end, true)
        };
        let (from, cut_low) = match from <= first + 2 {
            true => beyond(from, &mut (0..from).rev()),
            false => (from, false),
        };
        let (to, cut_high) = match to + 2 >= last {
            true => beyond(to, &mut (to + 1..size)),
            false => (to, false),
        };
        let above = |i: usize| (powers[i] - noise).max(0.0);
        let most = smoothed[from..=to].iter().copied().fold(0.0, f32::max);
        let cut = cut_low && smoothed[from] > most * 0.01 || cut_high && smoothed[to] > most * 0.01;

        // A strong line would hide how wide the rest is.
        let peak = (from..=to).max_by(|a, b| powers[*a].total_cmp(&powers[*b]))?;
        let near = |i: usize| i.abs_diff(peak) <= 3;
        let line: f32 = (from..=to).filter(|i| near(*i)).map(above).sum();
        let rest: f32 = (from..=to).filter(|i| !near(*i)).map(above).sum();
        let total = line + rest;
        let has_line = line > total * 0.3;
        let counted = |i: usize| match has_line && near(i) {
            true => 0.0,
            false => above(i) * f32::from(strong(i)),
        };
        let sum: f32 = (from..=to).map(counted).sum();
        let (mut low, mut high) = (peak, peak);
        if sum > total * 0.001 {
            let (mut before, mut seen) = (from, 0.0);
            for i in from..=to {
                seen += counted(i);
                if seen < sum * 0.005 {
                    before = i;
                }
                if seen <= sum * 0.995 {
                    high = i + 1;
                }
            }
            low = before;
            if has_line {
                (low, high) = (low.min(peak), high.max(peak));
            }
        }
        let width = (high - low + 1) as f32 * bin;
        let offset = (hz(low) + hz(high)) / 2.0;
        let signal = (from..=to).map(above).sum::<f32>() * bin;
        let snr_db = power_db(signal / (noise * width));
        // A few values above the noise can be chance.
        if smoothed[from..=to].iter().copied().fold(0.0, f32::max) < noise * 2.5 {
            return None;
        }
        let side = |a: usize, b: usize| (a..b).filter(|i| !near(*i)).map(above).sum::<f32>();
        let (left, right) = (side(from, peak), side(peak, to + 1));
        let balance = left.min(right) / left.max(right).max(f32::MIN_POSITIVE);
        let weight: f32 = (low..=high.min(size - 1)).map(|i| above(i) * hz(i)).sum();
        let weights: f32 = (low..=high.min(size - 1)).map(above).sum();
        let lean = (offset - weight / weights.max(f32::MIN_POSITIVE)) / width;

        // From here on only the signal itself.
        let kept = width.max(NARROWEST);
        let decimation = ((rate / (kept * SAMPLES)) as usize).max(1);
        let x = channel(samples, rate, offset, kept * 0.62, kept * 0.4, decimation);
        let rate = rate / decimation as f32;
        if x.len() < 256 {
            return None;
        }
        let noise = noise * kept.min(rate) * 1.24;
        let powers: Vec<f32> = x.iter().map(|x| x.norm_sqr()).collect();
        let power = mean(&powers);
        let signal = (power - noise).max(power * 0.05);

        let envelope = smooth(&powers, 2);
        let (top, bottom) = (quantile(&envelope, 0.98), quantile(&envelope, 0.05));
        let on: Vec<bool> = envelope
            .iter()
            .map(|e| *e > (top * 0.25).max(noise * 2.0))
            .collect();
        let part = |f: &dyn Fn(f32) -> bool| {
            envelope.iter().filter(|e| f(**e)).count() as f32 / envelope.len() as f32
        };
        let duty = part(&|e| e > (top * 0.25).max(noise * 2.0)).max(0.001);
        let between = part(&|e| e > (top * 0.08).max(noise * 3.0) && e < top * 0.4) / duty;
        let mut runs = Vec::new();
        let mut run = 0;
        for is_on in on.iter().chain([&false]) {
            match is_on {
                true => run += 1,
                false if run > 0 => runs.push(std::mem::take(&mut run) as f32 / rate),
                false => {}
            }
        }
        let pulse = if runs.is_empty() {
            0.0
        } else {
            quantile(&runs, 0.5)
        };
        let ramp = super::ramp;
        let keyed = ramp(runs.len() as f32, 3.0, 6.0)
            * ramp(top / bottom.max(f32::MIN_POSITIVE), 5.0, 12.0)
            * ramp(between, 0.6, 0.35)
            * ramp(duty, 0.97, 0.85);

        // Where something is sent, without the edges.
        let active: Vec<bool> = match duty > 0.93 {
            true => vec![true; x.len()],
            false => (0..x.len())
                .map(|i| {
                    on[i.saturating_sub(4)..(i + 5).min(on.len())]
                        .iter()
                        .all(|o| *o)
                })
                .collect(),
        };
        let kept_powers: Vec<f32> = powers
            .iter()
            .zip(&active)
            .filter(|p| *p.1)
            .map(|p| *p.0)
            .collect();
        let variation = variation(&kept_powers, noise);
        // Short dips belong to the signal, pauses between two transmissions do not.
        let reach = ((3.0 * rate / kept) as usize).max(4);
        let mut lasting = Vec::with_capacity(powers.len());
        let steadier = smooth(&powers, reach);
        for i in 0..powers.len() {
            let (from, to) = (i.saturating_sub(reach), (i + reach).min(powers.len() - 1));
            if [from, i, to].iter().all(|n| steadier[*n] > top * 0.2) {
                lasting.push(powers[i]);
            }
        }
        let dips = self::variation(&lasting, noise);

        let blocks = powers.chunks_exact(((rate * 0.04) as usize).max(4));
        let loudness: Vec<f32> = blocks.map(|b| (mean(b) - noise).max(0.0).sqrt()).collect();
        let usual = mean(&loudness);
        let changes_of = mean(
            &loudness
                .iter()
                .map(|l| (l - usual).powi(2))
                .collect::<Vec<_>>(),
        );
        let syllables = changes_of.sqrt() / usual.max(f32::MIN_POSITIVE);

        // A steady line, seen much finer than above.
        let size = x.len().next_power_of_two() / 2;
        let fine = density(&x, rate, size.min(1 << 17));
        let bin = rate / fine.len() as f32;
        let peak = (0..fine.len()).max_by(|a, b| fine[*a].total_cmp(&fine[*b]))?;
        let reach = ((3f32.min(width / 20.0) / bin) as usize).max(3);
        let line_power: f32 = fine[peak.saturating_sub(reach)..(peak + reach + 1).min(fine.len())]
            .iter()
            .sum::<f32>()
            * bin;
        let line = (line_power / signal).min(1.0);
        let line_at = offset + (peak as f32 - fine.len() as f32 / 2.0) * bin;

        // One wave that is switched on and off keeps its phase during half a second; phase jumps do not.
        let units: Vec<_> = x
            .iter()
            .zip(&active)
            .map(|(x, on)| Complex32::from_polar(f32::from(*on), x.arg()))
            .collect();
        let mut parts = Vec::new();
        for block in units.chunks_exact(((rate * 0.5) as usize).clamp(64, x.len())) {
            let sent = block.iter().map(|u| u.norm_sqr()).sum::<f32>();
            if sent < block.len() as f32 * 0.1 {
                continue;
            }
            let mut work = block.to_vec();
            work.resize(block.len().next_power_of_two() * 2, Complex32::default());
            FftPlanner::new()
                .plan_fft_forward(work.len())
                .process(&mut work);
            parts.push(work.iter().map(|w| w.norm()).fold(0.0, f32::max) / sent);
        }
        let coherence = mean(&parts);

        let frequency = turning(&x, rate);
        let (jumps, shifts) = changes(&frequency, &active, rate, kept / 40.0, kept * 1.2);
        // A steady tone in FM swings as regularly as data, but does so itself, not only its changes.
        let tone = |c: &Clock| {
            regular(&real(&frequency), rate, c.rate * 0.499, c.rate * 0.501)
                .is_some_and(|half| half.strength > 200.0)
        };
        let shifts = shifts.filter(|c| c.strength > 25.0 && !tone(c));
        let smoothed = smooth(&frequency, 1);
        let levels = shifts.and_then(|c| {
            let at = |late| levels(&symbols(&smoothed, &jumps, &active, rate, c.rate, late));
            // Strongly rounded data changes nearly all the time, which can hide where its middle is.
            // Between the middles there seem to be more frequencies than there are.
            let two = [0.0, 0.25, 0.5, 0.75].map(at).into_iter().flatten();
            two.filter(|l| l.count == 2 && l.fit > 0.4)
                .max_by(|a, b| a.fit.total_cmp(&b.fit).then(a.shift.total_cmp(&b.shift)))
                .or_else(|| at(0.0).filter(|l| l.fit > 0.4))
        });
        let pulses = regular(&real(&powers), rate, kept / 12.0, kept * 1.1);
        let turned = |times: i32| {
            let of = |(x, on): (&Complex32, &bool)| match on {
                true => Complex32::from_polar(1.0, x.arg() * times as f32),
                false => Complex32::default(),
            };
            let values: Vec<_> = x.iter().zip(&active).map(of).collect();
            regular(&values, rate, -rate * 0.49, rate * 0.49).map_or(0.0, |c| c.strength)
        };
        let phases = match (turned(2), turned(4)) {
            (two, _) if two > 40.0 => Some(Phases {
                count: 2,
                strength: two,
            }),
            (_, four) if four > 25.0 => Some(Phases {
                count: 4,
                strength: four,
            }),
            _ => None,
        };
        let pilot = (60e3..400e3).contains(&width)
            && regular(&real(&frequency), rate, 18_990.0, 19_010.0)
                .is_some_and(|c| c.strength > 60.0);
        // In a sideband the tones themselves are sent.
        let spread = quantile(&frequency, 0.97) - quantile(&frequency, 0.03);
        let sound = if (3e3..40e3).contains(&width) {
            // Of several transmissions the longest, because the clock does not go on in the pauses.
            let mut start = 0;
            let mut longest = 0..0;
            for (i, on) in active[..frequency.len()].iter().chain([&false]).enumerate() {
                if !on {
                    if i - start > longest.len() {
                        longest = start..i;
                    }
                    start = i + 1;
                }
            }
            sound(&frequency[longest], rate)
        } else if (700.0..3e3).contains(&width) && (600.0..1_400.0).contains(&spread) && line < 0.3
        {
            Some(Sound::Picture(0.7))
        } else {
            None
        };
        Some(Self {
            offset,
            width,
            cut,
            snr_db,
            line,
            line_at,
            variation,
            dips,
            keyed,
            coherence,
            pulse,
            syllables,
            balance,
            lean,
            shifts,
            pulses,
            levels,
            phases,
            sound,
            pilot,
        })
    }
}
