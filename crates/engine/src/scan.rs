// SPDX-License-Identifier: MPL-2.0

//! Looks for signals on more frequencies than a radio receives at once.
//!
//! A [`Scanner`] only thinks: it takes the spectra of an [`Engine`](crate::Engine) and says where the radio should go
//! next. Because every spectrum holds hundreds of channels, it looks at all of them at the same time and moves the radio
//! only from one part of the band to the next.

use std::time::{Duration, Instant};

use crate::{DIRECT_BELOW, SpectrumFrame, possible_center};

/// Part of the received band that is used. The filters of the radio weaken what lies further out.
const USABLE: f64 = 0.84;
/// Values in a [`Panorama`].
const PANORAMA: usize = 8192;
/// Values beside the middle of the received band that may show a line made by the radio itself.
const SPIKE: usize = 4;
/// Some tuners, such as the FC0012, also raise the noise around the middle, less and less further out. How much is
/// measured between these distances, in Hz.
const HUMP: (f64, f64) = (15e3, 40e3);
/// What is higher there is a station, as a factor of the noise.
const HIGHEST_HUMP: f32 = 7.0;
/// Without a spectrum for so long the radio is asked again to go there.
const PATIENCE: Duration = Duration::from_secs(1);
/// A signal is only over when it is clearly weaker than it had to be at first.
const HYSTERESIS: f32 = 3.0;
/// So long a signal may be missing before it counts as silent.
const SILENCE: Duration = Duration::from_millis(250);

/// Where to look, in Hz.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Every channel from one frequency to another. The channels are counted from `from`.
    Range {
        from: f64,
        to: f64,
        step: f64,
        /// Width of the signals.
        width: f64,
    },
    /// Single channels: frequency and width.
    Channels(Vec<(f64, f64)>),
}

/// What to do with a signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Only note it.
    Never,
    WhileHeard,
    /// While it is heard, but not longer than this.
    AtMost(Duration),
    /// Until [`Scanner::go_on`].
    Stay,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// How far above the noise a signal has to be, in dB.
    pub threshold: f32,
    pub stop: Stop,
    /// How long to wait for more after a signal has ended.
    pub wait: Duration,
    /// Spectra to leave out after every move, for radios that take long to get there, and to average then.
    pub ignore: usize,
    pub average: usize,
    /// Frequencies that count as empty.
    pub skipped: Vec<f64>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            threshold: 10.0,
            stop: Stop::WhileHeard,
            wait: Duration::from_secs(2),
            ignore: 0,
            average: 3,
            skipped: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub frequency: f64,
    /// In dB, and above the noise.
    pub level: f32,
    pub above: f32,
}

/// What an interface has to do for the scanner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// Move the middle of the received band there, without sound.
    Center(f64),
    /// Receive this signal with sound.
    Listen(Hit),
}

/// What came out of an update.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub order: Option<Order>,
    /// Signals that are there now.
    pub hits: Vec<Hit>,
    /// Another part of the panorama is new.
    pub moved: bool,
    /// Everything was looked at once more.
    pub round: bool,
}

/// The latest spectrum of a whole range, put together from its parts.
#[derive(Clone, Debug)]
pub struct Panorama {
    pub from: f64,
    pub to: f64,
    /// Lowest frequency first.
    pub levels: Vec<f32>,
}

impl Panorama {
    /// Takes over what the radio received between two frequencies.
    fn update(&mut self, spectrum: &Spectrum, low: f64, high: f64) {
        let step = (self.to - self.from) / self.levels.len() as f64;
        let place = |hz: f64| (((hz - self.from) / step).max(0.0) as usize).min(self.levels.len());
        let (first, last) = (place(low), place(high + step));
        for (i, level) in self.levels[first..last].iter_mut().enumerate() {
            let hz = self.from + (first + i) as f64 * step;
            if let Some(new) = spectrum.strongest(hz, hz + step) {
                *level = new;
            }
        }
    }
}

/// An averaged spectrum.
struct Spectrum {
    center: f64,
    rate: f64,
    levels: Vec<f32>,
}

impl Spectrum {
    /// Removes the line in the middle, and the noise of the radio around it.
    fn new(frame: &SpectrumFrame, sum: &[f32], count: usize) -> Self {
        let mut levels: Vec<f32> = sum.iter().map(|l| l / count.max(1) as f32).collect();
        let middle = levels.len() / 2;
        if middle > SPIKE * 4 {
            let (first, last) = (middle - SPIKE - 1, middle + SPIKE + 1);
            let (low, high) = (levels[first], levels[last]);
            for (i, level) in levels[first..=last].iter_mut().enumerate() {
                *level = low + (high - low) * i as f32 / (last - first) as f32;
            }
        }
        let mut spectrum = Self {
            center: frame.center,
            rate: frame.sample_rate as f64,
            levels,
        };
        spectrum.flatten();
        spectrum
    }

    /// Takes away the noise that a radio adds around the middle, or it would be found as a signal in every part.
    fn flatten(&mut self) {
        let noise = self.noise();
        let above = |low: f64, high: f64| {
            let mut part = self.part(self.center + low, self.center + high).to_vec();
            let place = part.len() / 2;
            if part.is_empty() {
                return 0.0;
            }
            let middle = *part.select_nth_unstable_by(place, f32::total_cmp).1;
            10f32.powf((middle - noise) / 10.0) - 1.0
        };
        // A signal is mostly on one side only, the noise of the radio is on both.
        let measured = above(HUMP.0, HUMP.1).min(above(-HUMP.1, -HUMP.0));
        if !(0.3..HIGHEST_HUMP).contains(&measured) {
            return;
        }
        // It halves with every doubling of the distance.
        let strength = measured * ((HUMP.0 + HUMP.1) / 2.0) as f32;
        let bin = (self.rate / self.levels.len() as f64) as f32;
        let middle = self.levels.len() / 2;
        for (i, level) in self.levels.iter_mut().enumerate() {
            let hump = strength / (i.abs_diff(middle).max(SPIKE) as f32 * bin);
            let power = 10f32.powf((*level - noise) / 10.0);
            // What is only noise comes down to the rest of it, and strong signals keep their level.
            let left = (power / (1.0 + hump)).max(power - 4.0 * hump);
            *level = noise + 10.0 * left.log10();
        }
    }

    fn position(&self, hz: f64) -> f64 {
        ((hz - self.center) / self.rate + 0.5) * self.levels.len() as f64
    }

    /// The values between two frequencies, at least one; none outside of the band.
    fn part(&self, low: f64, high: f64) -> &[f32] {
        let count = self.levels.len();
        // A value belongs to what lies around its frequency.
        let (from, to) = (self.position(low) + 0.5, self.position(high) + 0.5);
        if to < 0.0 || from >= count as f64 {
            return &[];
        }
        let from = from.max(0.0) as usize;
        let to = (to as usize).clamp(from + 1, count.max(from + 1));
        &self.levels[from..to]
    }

    fn strongest(&self, low: f64, high: f64) -> Option<f32> {
        self.part(low, high).iter().copied().reduce(f32::max)
    }

    fn power(&self, low: f64, high: f64) -> f32 {
        let part = self.part(low, high);
        part.iter().map(|l| 10f32.powf(l / 10.0)).sum()
    }

    /// The level of the empty places. Stations can fill more than half of a band.
    fn noise(&self) -> f32 {
        let reach = self.rate * USABLE / 2.0;
        let part = self.part(self.center - reach, self.center + reach);
        let mut some: Vec<f32> = part.iter().step_by(4).copied().collect();
        if some.is_empty() {
            return 0.0;
        }
        let place = some.len() * 3 / 10;
        *some.select_nth_unstable_by(place, f32::total_cmp).1
    }
}

/// The part of the band the radio is asked for: its middle, and up to where it is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Block {
    center: f64,
    low: f64,
    high: f64,
}

struct Listening {
    hit: Hit,
    width: f64,
    since: Instant,
    heard: Instant,
}

pub struct Scanner {
    plan: Plan,
    rules: Rules,
    rate: f64,
    /// Everything below was looked at in this round.
    position: f64,
    asked: Option<(Block, Instant)>,
    /// Spectra still to leave out, the sum of the others and their number.
    ignore: usize,
    sum: Vec<f32>,
    count: usize,
    listening: Option<Listening>,
    leave: bool,
    panorama: Option<Panorama>,
    rounds: u64,
    round_start: Option<Instant>,
    round_time: Option<Duration>,
}

impl Scanner {
    /// `rate` is the width of the band that the radio receives at once. Fails if there is nothing to look at.
    pub fn new(mut plan: Plan, rules: Rules, rate: f64) -> Result<Self, String> {
        let panorama = match &mut plan {
            Plan::Range {
                from,
                to,
                step,
                width,
            } => {
                let fine = [*from, *to, *step, *width].iter().all(|x| x.is_finite());
                if !fine || *step <= 0.0 || *width <= 0.0 || *from <= 0.0 {
                    return Err("The band to scan is not complete".into());
                }
                if *to - *from < *step {
                    return Err("The end of the band has to be above its beginning".into());
                }
                // Half a channel more on both sides, so that the first and the last one can be seen whole.
                Some(Panorama {
                    from: *from - *step / 2.0,
                    to: *to + *step / 2.0,
                    levels: vec![0.0; PANORAMA],
                })
            }
            Plan::Channels(channels) => {
                channels.retain(|c| c.0.is_finite() && c.0 > 0.0 && c.1 > 0.0);
                channels.sort_by(|a, b| a.0.total_cmp(&b.0));
                channels.dedup_by(|a, b| a.0 == b.0);
                if channels.is_empty() {
                    return Err("There are no frequencies to scan".into());
                }
                None
            }
        };
        let mut scanner = Self {
            plan,
            rules,
            rate,
            position: 0.0,
            asked: None,
            ignore: 0,
            sum: Vec::new(),
            count: 0,
            listening: None,
            leave: false,
            panorama,
            rounds: 0,
            round_start: None,
            round_time: None,
        };
        scanner.position = scanner.start();
        Ok(scanner)
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    pub fn set_rules(&mut self, rules: Rules) {
        self.rules = rules;
        // A signal that is to be skipped now is left at once.
        if let Some(l) = &self.listening
            && self.is_skipped(l.hit.frequency, l.width)
        {
            self.go_on();
        }
    }

    /// Leaves the signal that is listened to.
    pub fn go_on(&mut self) {
        self.leave = self.listening.is_some();
    }

    /// The signal that is listened to, and since when.
    pub fn listening(&self) -> Option<(Hit, Instant)> {
        self.listening.as_ref().map(|l| (l.hit, l.since))
    }

    /// Whether the signal that is listened to is missing at the moment.
    pub fn is_silent(&self, now: Instant) -> bool {
        let last = self.listening.as_ref().map(|l| l.heard);
        last.is_some_and(|l| now.saturating_duration_since(l) > SILENCE)
    }

    /// Only for a [`Plan::Range`]. It is complete after the first round.
    pub fn panorama(&self) -> Option<&Panorama> {
        self.panorama.as_ref()
    }

    /// Up to which frequency this round has come.
    pub fn position(&self) -> f64 {
        self.position
    }

    /// Rounds that are complete, and how long the last one took without listening.
    pub fn rounds(&self) -> (u64, Option<Duration>) {
        (self.rounds, self.round_time)
    }

    /// How many times the radio has to move in a round.
    pub fn moves(&self) -> usize {
        let (mut position, mut count) = (self.start(), 0);
        while let Some(block) = self.block(position) {
            count += 1;
            position = after(block.high);
        }
        count
    }

    fn start(&self) -> f64 {
        match &self.plan {
            Plan::Range { from, .. } => *from,
            Plan::Channels(channels) => channels[0].0,
        }
    }

    /// The part of the band to look at next, from this frequency on. `None` at the end.
    fn block(&self, position: f64) -> Option<Block> {
        let usable = self.rate * USABLE;
        // The radio receives shortwave another way, so nothing may lie on both sides of the limit.
        let limit = DIRECT_BELOW as f64;
        match &self.plan {
            Plan::Range { from, to, step, .. } => {
                if position > *to {
                    return None;
                }
                let mut center = if to - from <= usable {
                    (from + to) / 2.0
                } else {
                    // Always the same places, whatever was listened to in between.
                    let number = ((position - from) / usable).floor();
                    (from + (number + 0.5) * usable).min(to - usable / 2.0)
                };
                if position < limit && center + usable / 2.0 > limit && *to > limit {
                    center = limit - usable / 2.0;
                } else if position >= limit && center - usable / 2.0 < limit {
                    center = center.max(limit + usable / 2.0);
                }
                // Between two channels, because there may be a line in the middle.
                let mut raster = *step;
                while raster > self.rate * 0.05 {
                    raster /= 2.0;
                }
                let center = from + (((center - from) / raster).floor() + 0.5) * raster;
                let center = possible_center(center, self.rate);
                let more = step.min(self.rate * 0.03);
                let mut high = (center + usable / 2.0 + more).min(*to);
                if position < limit && *to > limit {
                    high = high.min(limit - 1.0);
                }
                Some(Block {
                    center,
                    low: position,
                    // Never stands still, whatever the numbers are.
                    high: high.max(position),
                })
            }
            Plan::Channels(channels) => {
                let first = channels.iter().position(|c| c.0 >= position)?;
                let low = channels[first].0;
                let near = |c: &&(f64, f64)| c.0 - low <= usable && (c.0 < limit) == (low < limit);
                let block: Vec<&(f64, f64)> = channels[first..].iter().take_while(near).collect();
                let high = block[block.len() - 1].0;
                let middle = (low + high) / 2.0;
                let line = 2.0 * SPIKE as f64 * self.rate / 4096.0;
                let free = |center: &f64| {
                    let clear = |c: &&(f64, f64)| (c.0 - center).abs() > c.1 / 2.0 + line;
                    (*center < limit) == (low < limit) && block.iter().all(clear)
                };
                let center = (0..80)
                    .flat_map(|n| [middle + n as f64 * 5e3, middle - n as f64 * 5e3])
                    .find(free)
                    .unwrap_or(middle);
                Some(Block {
                    center: possible_center(center, self.rate),
                    low,
                    high,
                })
            }
        }
    }

    fn is_skipped(&self, frequency: f64, width: f64) -> bool {
        let reach = match &self.plan {
            Plan::Range { step, .. } => step.max(width) * 0.6,
            Plan::Channels(_) => 1.0,
        };
        let near = |s: &f64| (s - frequency).abs() < reach;
        self.rules.skipped.iter().any(near)
    }

    /// Takes the spectra that arrived since the last call. Call it many times a second.
    pub fn update(&mut self, now: Instant, frames: &[SpectrumFrame]) -> Progress {
        let mut progress = Progress::default();
        if self.listening.is_some() {
            if !self.listen(now, frames) {
                return progress;
            }
            return self.ask(now, progress);
        }
        self.round_start.get_or_insert(now);
        let Some((block, since)) = self.asked else {
            return self.ask(now, progress);
        };
        for frame in frames.iter().filter(|f| f.center == block.center) {
            if frame.sample_rate as f64 != self.rate {
                // The network carries more or less than before, so the parts are others.
                self.rate = frame.sample_rate as f64;
                return self.ask(now, progress);
            }
            if self.ignore > 0 {
                self.ignore -= 1;
                continue;
            }
            if self.sum.len() != frame.levels.len() {
                self.sum = vec![0.0; frame.levels.len()];
                self.count = 0;
            }
            self.sum
                .iter_mut()
                .zip(&frame.levels)
                .for_each(|(s, l)| *s += l);
            self.count += 1;
            if self.count >= self.rules.average.max(1) {
                let spectrum = Spectrum::new(frame, &self.sum, self.count);
                self.look(now, &spectrum, block, &mut progress);
                return match progress.order {
                    Some(_) => progress,
                    None => self.ask(now, progress),
                };
            }
        }
        if self.count == 0 && now.saturating_duration_since(since) > PATIENCE {
            return self.ask(now, progress);
        }
        progress
    }

    /// Sends the radio to the next part, which can be the same as before.
    fn ask(&mut self, now: Instant, mut progress: Progress) -> Progress {
        let block = match self.block(self.position) {
            Some(block) => Some(block),
            None => {
                self.position = self.start();
                self.rounds += 1;
                self.round_time = self
                    .round_start
                    .replace(now)
                    .map(|s| now.saturating_duration_since(s));
                progress.round = true;
                self.block(self.position)
            }
        };
        if let Some(block) = block {
            let same = self.asked.is_some_and(|a| a.0.center == block.center);
            // Nothing old is on its way if the radio stays.
            self.ignore = if same { 0 } else { self.rules.ignore };
            self.asked = Some((block, now));
            self.sum.clear();
            self.count = 0;
            progress.order = Some(Order::Center(block.center));
        }
        progress
    }

    /// Looks for signals in a finished spectrum.
    fn look(&mut self, now: Instant, spectrum: &Spectrum, block: Block, progress: &mut Progress) {
        let noise = spectrum.noise();
        if let (Plan::Range { step, .. }, Some(panorama)) = (&self.plan, &mut self.panorama) {
            // From the beginning of the part, also if the look at it goes on behind a signal.
            let low = (block.center - self.rate * USABLE / 2.0).min(block.low - step);
            panorama.update(spectrum, low, block.high + step);
        }
        progress.moved = true;
        let mut hits = self.signals(spectrum, block, noise);
        hits.retain(|(hit, width)| !self.is_skipped(hit.frequency, *width));
        progress.hits = hits.iter().map(|h| h.0).collect();
        // A band is looked at as a whole before the first stop, so that all of it is known.
        let first = self.rounds == 0 && matches!(self.plan, Plan::Range { .. });
        match hits.first() {
            Some(&(hit, width)) if self.rules.stop != Stop::Never && !first => {
                self.position = after(match self.plan {
                    Plan::Range { step, .. } => hit.frequency + step / 2.0,
                    Plan::Channels(_) => hit.frequency,
                });
                self.listening = Some(Listening {
                    hit,
                    width,
                    since: now,
                    heard: now,
                });
                progress.order = Some(Order::Listen(hit));
            }
            _ => self.position = after(block.high),
        }
    }

    /// The signals of a part with their width, lowest frequency first.
    fn signals(&self, spectrum: &Spectrum, block: Block, noise: f32) -> Vec<(Hit, f64)> {
        let hit = |frequency: f64, half: f64| {
            let level = spectrum.strongest(frequency - half, frequency + half)?;
            let above = level - noise;
            (above >= self.rules.threshold).then_some(Hit {
                frequency,
                level,
                above,
            })
        };
        let (from, to, step, width) = match &self.plan {
            Plan::Channels(channels) => {
                let inside = |c: &&(f64, f64)| (block.low..=block.high).contains(&c.0);
                let found = channels
                    .iter()
                    .filter(inside)
                    .filter_map(|c| Some((hit(c.0, c.1 / 2.0)?, c.1)));
                return found.collect();
            }
            Plan::Range {
                from,
                to,
                step,
                width,
            } => (*from, *to, *step, *width),
        };
        // A wide signal is on several channels; the one with the most of it counts. Channels beside this part take
        // part in that, or a signal at the edge would be found twice.
        let first = ((block.low - width - from) / step).ceil().max(0.0) as u64;
        let last = ((block.high + width).min(to + step * 0.01) - from) / step;
        let mut found: Vec<(Hit, f32)> = (first..=last.max(0.0) as u64)
            .filter_map(|n| hit(from + n as f64 * step, step / 2.0))
            .map(|h| {
                let half = width.max(step) / 2.0;
                let power = spectrum.power(h.frequency - half, h.frequency + half);
                (h, power)
            })
            .collect();
        found.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut chosen: Vec<Hit> = Vec::new();
        for (hit, _) in found {
            let beside = |c: &Hit| (c.frequency - hit.frequency).abs() < width;
            if !chosen.iter().any(beside) {
                chosen.push(hit);
            }
        }
        chosen.retain(|h| (block.low..=block.high).contains(&h.frequency));
        chosen.sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
        chosen.into_iter().map(|h| (h, width)).collect()
    }

    /// Follows the signal that is listened to. Returns whether it is time to leave it.
    fn listen(&mut self, now: Instant, frames: &[SpectrumFrame]) -> bool {
        let Some(l) = &mut self.listening else {
            return false;
        };
        for frame in frames {
            let reach = frame.sample_rate as f64 / 2.0;
            if (frame.center - l.hit.frequency).abs() > reach {
                continue;
            }
            let spectrum = Spectrum::new(frame, &frame.levels, 1);
            let half = l.width / 2.0;
            let channel = (l.hit.frequency - half, l.hit.frequency + half);
            if let Some(level) = spectrum.strongest(channel.0, channel.1) {
                let above = level - spectrum.noise();
                if above >= self.rules.threshold - HYSTERESIS {
                    l.heard = now;
                    l.hit = Hit {
                        level,
                        above,
                        ..l.hit
                    };
                }
            }
        }
        let over = now.saturating_duration_since(l.heard) > self.rules.wait.max(SILENCE);
        let long = now.saturating_duration_since(l.since);
        let done = match self.rules.stop {
            Stop::Never => true,
            Stop::WhileHeard => over,
            Stop::AtMost(most) => over || long >= most,
            Stop::Stay => false,
        };
        if !done && !self.leave {
            return false;
        }
        // The time of a round is that of the search.
        self.round_start = self.round_start.map(|s| s + long);
        self.listening = None;
        self.leave = false;
        // The radio may have moved a little to receive it.
        self.asked = None;
        true
    }
}

/// The smallest step up that all frequencies survive.
fn after(hz: f64) -> f64 {
    hz + 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 2.4e6;
    const BINS: usize = 8192;

    /// A radio with signals: frequency, width and height above the noise.
    struct Radio {
        signals: Vec<(f64, f64, f32)>,
        center: f64,
        now: Instant,
        heard: Vec<f64>,
        centers: Vec<f64>,
        rate: f64,
        /// Noise around the middle, as a factor of the rest of it at a distance of 10 kHz.
        hump: f64,
    }

    impl Radio {
        fn new(signals: &[(f64, f64, f32)]) -> Self {
            Self {
                signals: signals.to_vec(),
                center: 1e8,
                now: Instant::now(),
                heard: Vec::new(),
                centers: Vec::new(),
                rate: RATE,
                hump: 0.0,
            }
        }

        fn frame(&self) -> SpectrumFrame {
            let bin = self.rate / BINS as f64;
            let levels = (0..BINS)
                .map(|i| {
                    let hz = self.center + (i as f64 - BINS as f64 / 2.0) * bin;
                    // The line of the radio itself.
                    if i.abs_diff(BINS / 2) < 3 {
                        return -30.0;
                    }
                    let hump = self.hump * 10e3 / (hz - self.center).abs();
                    let noise = -80.0 + (i * 7919 % 13) as f32 / 6.0 - 1.0;
                    let noise = noise + 10.0 * (1.0 + hump as f32).log10();
                    self.signals
                        .iter()
                        .filter(|s| (s.0 - hz).abs() <= (s.1 / 2.0).max(bin / 2.0))
                        // Highest in the middle.
                        .map(|s| -80.0 + s.2 - 4.0 * ((s.0 - hz).abs() / s.1.max(bin)) as f32)
                        .fold(noise, f32::max)
                })
                .collect();
            SpectrumFrame {
                center: self.center,
                sample_rate: self.rate as u32,
                levels,
            }
        }

        /// Runs a while in steps of a spectrum and returns all signals that were noted.
        fn run(&mut self, scanner: &mut Scanner, seconds: f64) -> Vec<f64> {
            let mut found: Vec<f64> = Vec::new();
            for _ in 0..(seconds * 25.0) as usize {
                self.now += Duration::from_millis(40);
                let progress = scanner.update(self.now, &[self.frame()]);
                found.extend(progress.hits.iter().map(|h| h.frequency));
                match progress.order {
                    Some(Order::Center(hz)) => {
                        self.center = hz;
                        self.centers.push(hz);
                    }
                    Some(Order::Listen(hit)) => self.heard.push(hit.frequency),
                    None => {}
                }
            }
            found.sort_by(f64::total_cmp);
            found.dedup();
            found
        }
    }

    fn range(from: f64, to: f64, step: f64, width: f64) -> Plan {
        Plan::Range {
            from,
            to,
            step,
            width,
        }
    }

    fn never() -> Rules {
        Rules {
            stop: Stop::Never,
            ..Default::default()
        }
    }

    #[test]
    fn finds_every_signal_of_a_wide_band_once() {
        // 430 to 440 MHz needs five parts. One signal is near every seam.
        let signals: Vec<(f64, f64, f32)> = (0..90)
            .map(|n| (430.0125e6 + n as f64 * 112.5e3, 8e3, 25.0))
            .collect();
        let mut radio = Radio::new(&signals);
        let plan = range(430e6, 440e6, 12.5e3, 15e3);
        let mut scanner = Scanner::new(plan, never(), RATE).unwrap();
        assert_eq!(scanner.moves(), 5);
        // Five parts of three spectra each.
        let found = radio.run(&mut scanner, 1.5);
        let expected: Vec<f64> = signals
            .iter()
            .map(|s| s.0)
            .filter(|f| *f <= 440e6)
            .collect();
        assert_eq!(found, expected);
        assert!(scanner.rounds().0 >= 1);
        assert!(radio.heard.is_empty());
    }

    #[test]
    fn the_noise_of_the_radio_around_the_middle_is_no_signal() {
        // As an FC0012 has it in the 70 cm band, and at 860 MHz.
        for hump in [4.0, 10.0] {
            let mut radio = Radio::new(&[]);
            radio.hump = hump;
            let plan = range(430e6, 440e6, 12.5e3, 15e3);
            let mut scanner = Scanner::new(plan.clone(), never(), RATE).unwrap();
            assert_eq!(radio.run(&mut scanner, 1.5), []);

            // Signals next to the middles are still found.
            let mut centers = radio.centers.clone();
            centers.sort_by(f64::total_cmp);
            centers.dedup();
            let channel = |c: &f64| 430e6 + ((c - 430e6) / 12.5e3).round() * 12.5e3;
            let expected: Vec<f64> = centers.iter().map(channel).collect();
            radio.signals = expected.iter().map(|f| (*f, 8e3, 25.0)).collect();
            let mut scanner = Scanner::new(plan, never(), RATE).unwrap();
            assert_eq!(radio.run(&mut scanner, 1.5), expected);
        }
    }

    #[test]
    fn a_broadcast_station_is_one_signal_in_its_middle() {
        // Also at the seams between the parts.
        let signals: Vec<(f64, f64, f32)> = (0..50)
            .map(|n| (87.9e6 + n as f64 * 400e3, 180e3, 40.0))
            .collect();
        let mut radio = Radio::new(&signals);
        let plan = range(87.5e6, 108e6, 100e3, 180e3);
        let mut scanner = Scanner::new(plan, never(), RATE).unwrap();
        let found: Vec<f64> = radio.run(&mut scanner, 4.0);
        let expected: Vec<f64> = signals.iter().map(|s| s.0).collect();
        let far: Vec<_> = found
            .iter()
            .filter(|f| expected.iter().all(|e| (*e - **f).abs() > 1.0))
            .collect();
        assert!(far.is_empty(), "{far:?}");
        assert_eq!(found.len(), expected.len());
    }

    #[test]
    fn panorama_shows_signals_where_they_are() {
        let mut radio = Radio::new(&[(431e6, 10e3, 40.0), (439.9e6, 10e3, 30.0)]);
        let plan = range(430e6, 440e6, 25e3, 15e3);
        let mut scanner = Scanner::new(plan, never(), RATE).unwrap();
        radio.run(&mut scanner, 2.0);
        let p = scanner.panorama().unwrap();
        let at = |hz: f64| {
            let place = (hz - p.from) / (p.to - p.from) * p.levels.len() as f64;
            p.levels[place as usize]
        };
        assert!(at(431e6) > -45.0 && at(439.9e6) > -55.0);
        // Neither the lines in the middle of the parts nor holes are left.
        let odd = p.levels.iter().filter(|l| !(-82.0..=-77.0).contains(*l));
        assert!(odd.count() < 25);
    }

    #[test]
    fn a_band_is_seen_as_a_whole_before_the_first_stop() {
        let mut radio = Radio::new(&[(430.1e6, 8e3, 30.0), (439.4e6, 8e3, 30.0)]);
        let plan = range(430e6, 440e6, 12.5e3, 15e3);
        let mut scanner = Scanner::new(plan, Rules::default(), RATE).unwrap();
        let found = radio.run(&mut scanner, 5.0);
        assert_eq!(found, [430.1e6, 439.4e6]);
        assert_eq!(scanner.rounds().0, 1);
        assert_eq!(radio.heard, [430.1e6]);
    }

    #[test]
    fn listens_waits_and_goes_on() {
        let mut radio = Radio::new(&[(145.5e6, 8e3, 30.0), (145.65e6, 8e3, 30.0)]);
        let plan = range(144e6, 146e6, 12.5e3, 15e3);
        let mut scanner = Scanner::new(plan, Rules::default(), RATE).unwrap();
        assert_eq!(scanner.moves(), 1);
        radio.run(&mut scanner, 5.0);
        assert_eq!(radio.heard, [145.5e6]);
        assert!(!scanner.is_silent(radio.now));
        // It ends: first silence, then the next one.
        radio.signals.remove(0);
        radio.run(&mut scanner, 1.0);
        assert!(scanner.is_silent(radio.now) && scanner.listening().is_some());
        radio.run(&mut scanner, 2.0);
        assert_eq!(radio.heard, [145.5e6, 145.65e6]);
        // An answer in time keeps it.
        let answer = radio.signals.remove(0);
        radio.run(&mut scanner, 1.5);
        radio.signals.push(answer);
        radio.run(&mut scanner, 5.0);
        assert_eq!(radio.heard.len(), 2);
        // By hand it goes on, and comes back because there is nothing else.
        scanner.go_on();
        radio.run(&mut scanner, 1.0);
        assert_eq!(radio.heard.len(), 3);
        // The radio never had to move.
        radio.centers.dedup();
        assert_eq!(radio.centers.len(), 1);
    }

    #[test]
    fn a_signal_that_never_ends_does_not_hold_it() {
        let mut radio = Radio::new(&[(145.5e6, 0.0, 30.0), (145.65e6, 8e3, 30.0)]);
        let plan = range(144e6, 146e6, 12.5e3, 15e3);
        let rules = Rules {
            stop: Stop::AtMost(Duration::from_secs(5)),
            ..Default::default()
        };
        let mut scanner = Scanner::new(plan, rules.clone(), RATE).unwrap();
        radio.run(&mut scanner, 12.0);
        assert_eq!(radio.heard, [145.5e6, 145.65e6, 145.5e6]);
        // Skipped, it is left at once and not heard again.
        scanner.set_rules(Rules {
            skipped: vec![145.5e6],
            ..rules
        });
        let found = radio.run(&mut scanner, 12.0);
        assert_eq!(found, [145.65e6]);
        assert!(radio.heard[3..].iter().all(|f| *f == 145.65e6));
    }

    #[test]
    fn scans_single_channels_in_few_moves() {
        let mut radio = Radio::new(&[(145.8e6, 8e3, 30.0), (437.8e6, 8e3, 5.0)]);
        // Unsorted, one twice, two far away.
        let channels = [437.8e6, 145.8e6, 145.5e6, 145.8e6, 14.2e6, 100.0e6];
        let plan = Plan::Channels(channels.map(|f| (f, 15e3)).to_vec());
        let mut scanner = Scanner::new(plan, never(), RATE).unwrap();
        assert_eq!(scanner.moves(), 4);
        // The line in the middle of the band is on none of them, and 5 dB are too weak.
        assert_eq!(radio.run(&mut scanner, 3.0), [145.8e6]);
        assert!(scanner.panorama().is_none());
    }

    #[test]
    fn stays_on_one_side_of_the_shortwave_limit() {
        let mut radio = Radio::new(&[(23.9e6, 8e3, 30.0), (24.1e6, 8e3, 30.0)]);
        let plan = range(20e6, 28e6, 10e3, 10e3);
        let mut scanner = Scanner::new(plan, never(), RATE).unwrap();
        assert_eq!(radio.run(&mut scanner, 3.0), [23.9e6, 24.1e6]);
        let limit = DIRECT_BELOW as f64;
        let reach = RATE * USABLE / 2.0 - 20e3;
        let across = |c: &&f64| (**c - limit).abs() < reach;
        assert_eq!(radio.centers.iter().find(across), None);
    }

    #[test]
    fn follows_another_sample_rate() {
        let mut radio = Radio::new(&[(144.05e6, 8e3, 30.0), (145.95e6, 8e3, 30.0)]);
        let plan = range(144e6, 146e6, 12.5e3, 15e3);
        let mut scanner = Scanner::new(plan, never(), RATE).unwrap();
        radio.rate = 960e3;
        assert_eq!(radio.run(&mut scanner, 2.0), [144.05e6, 145.95e6]);
        assert_eq!(scanner.moves(), 3);
    }

    #[test]
    fn asks_again_when_nothing_arrives() {
        let plan = range(144e6, 146e6, 12.5e3, 15e3);
        let mut scanner = Scanner::new(plan, never(), RATE).unwrap();
        let start = Instant::now();
        let first = scanner.update(start, &[]).order;
        assert!(matches!(first, Some(Order::Center(_))));
        let soon = start + Duration::from_millis(500);
        assert_eq!(scanner.update(soon, &[]).order, None);
        let later = start + Duration::from_millis(1100);
        assert_eq!(scanner.update(later, &[]).order, first);
    }

    #[test]
    fn refuses_what_makes_no_sense() {
        let bad = [
            range(146e6, 144e6, 12.5e3, 15e3),
            range(144e6, 146e6, 0.0, 15e3),
            range(f64::NAN, 146e6, 12.5e3, 15e3),
            Plan::Channels(Vec::new()),
        ];
        for plan in bad {
            assert!(
                Scanner::new(plan.clone(), never(), RATE).is_err(),
                "{plan:?}"
            );
        }
    }

    #[test]
    fn every_range_comes_to_its_end() {
        for (from, to, step) in [
            (0.5e6, 1766e6, 1e6),
            (0.5e6, 0.6e6, 1e3),
            (23.99e6, 24.01e6, 5e3),
            (1764e6, 1766e6, 25e3),
        ] {
            for rate in [960e3, 1.92e6, 2.4e6] {
                let scanner = Scanner::new(range(from, to, step, step), never(), rate).unwrap();
                let (mut position, mut count) = (from, 0);
                while let Some(block) = scanner.block(position) {
                    // Every channel of a part is received.
                    assert!(block.center - rate / 2.0 <= block.low + 1.0, "{block:?}");
                    assert!(block.center + rate / 2.0 >= block.high, "{block:?}");
                    position = after(block.high);
                    count += 1;
                    assert!(count < 3000, "{from} {to}");
                }
            }
        }
    }
}
