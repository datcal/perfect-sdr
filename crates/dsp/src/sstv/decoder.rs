// SPDX-License-Identifier: MPL-2.0

use std::f64::consts::TAU;
use std::sync::Arc;

use num_complex::Complex32;

use super::header::{REACH, Search};
use super::line::{Course, MIDDLE, Pulse, RATE, frequency, power, pulse, samples, slip};
use super::{BLACK, Colors, Mode, SYNC, Scan, Timing, WHITE};
use crate::{AUDIO_RATE, DecimatingFir, lowpass_taps};

const DECIMATION: usize = (AUDIO_RATE as f64 / RATE) as usize;
/// This much is kept while no picture is received, to go back to its beginning, in samples.
const MEMORY: usize = 30 * RATE as usize;
/// A pulse this strong is one, see [`power`].
const CLEAR: f32 = 0.2;
/// Without any pulse for so long the picture is over, in ms.
const PATIENCE: f64 = 20_000.0;

/// A picture that is being received or complete.
#[derive(Clone, Debug)]
pub struct Picture {
    pub mode: Mode,
    pub width: usize,
    pub height: usize,
    /// Three bytes per point, red first. Rows that have not been received are black.
    pub pixels: Arc<Vec<u8>>,
    /// Rows received so far.
    pub rows: usize,
    pub finished: bool,
    /// Whether it was received from its beginning. Else the first row is the first one that was received.
    pub from_start: bool,
    /// By how many Hz the tones are too high, for example because the receiver is not quite on the frequency.
    pub offset: f32,
    /// The slant that was corrected, in parts per million of the time of a line.
    pub slant: f32,
    /// Strength of the signal compared to noise in dB, as far as the pulses tell.
    pub quality: f32,
}

/// Receives pictures out of sound at [`AUDIO_RATE`], one after the other.
pub struct Decoder {
    mixer: (Complex32, Complex32),
    filter: DecimatingFir<Complex32>,
    mixed: Vec<Complex32>,
    /// The signal around [`MIDDLE`] at [`RATE`], from position `first` on.
    signal: Vec<Complex32>,
    first: usize,
    headers: Search,
    pulses: PulseSearch,
    wanted: Option<Mode>,
    reception: Option<Reception>,
    last: Option<Picture>,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    pub fn new() -> Self {
        let step = -TAU * MIDDLE / AUDIO_RATE as f64;
        Self {
            mixer: (
                Complex32::new(1.0, 0.0),
                Complex32::new(step.cos() as f32, step.sin() as f32),
            ),
            filter: DecimatingFir::new(lowpass_taps(AUDIO_RATE as f32, 1_150.0, 500.0), DECIMATION),
            mixed: Vec::new(),
            signal: Vec::new(),
            first: 0,
            headers: Search::default(),
            pulses: PulseSearch::default(),
            wanted: None,
            reception: None,
            last: None,
        }
    }

    /// The mode of pictures whose header was missed; `None` finds it out. A header that is heard always counts more.
    /// If another picture is being received, it is read again in this mode.
    pub fn set_mode(&mut self, mode: Option<Mode>) {
        self.wanted = mode;
        if let (Some(mode), Some(old)) = (mode, &self.reception)
            && mode != old.mode
        {
            let first = old.course.start(0) - samples(old.mode.timing().before);
            let new = Reception::new(mode, first + samples(mode.timing().before), old.offset);
            let there = (self.first + self.signal.len()) as f64 - first;
            self.reception = Some(Reception {
                from_start: old.from_start,
                chosen: (there / new.course.period()) as usize,
                ..new
            });
            self.advance();
        }
    }

    /// The picture being received, or the last one.
    pub fn picture(&self) -> Option<&Picture> {
        self.reception
            .as_ref()
            .and_then(|r| r.picture.as_ref())
            .or(self.last.as_ref())
    }

    pub fn is_receiving(&self) -> bool {
        self.reception.is_some()
    }

    /// Ends the picture that is being received, for example because the radio now hears something else.
    pub fn stop(&mut self) -> Option<Picture> {
        // The last line is on its way through the filters.
        let last = self.process(&[0.0; AUDIO_RATE as usize / 10]).pop();
        last.or_else(|| self.finish(self.first + self.signal.len()))
    }

    /// Takes sound of any length and strength. Returns the pictures that were finished in it.
    pub fn process(&mut self, sound: &[f32]) -> Vec<Picture> {
        self.mixed.clear();
        let (turn, step) = &mut self.mixer;
        for x in sound {
            self.mixed.push(*turn * *x);
            *turn *= *step;
        }
        *turn /= turn.norm();
        self.filter.process(&self.mixed, &mut self.signal);

        let mut finished = Vec::new();
        while let Some(header) = self.headers.run(&self.signal, self.first) {
            // Its own beginning ends the picture before.
            finished.extend(self.finish(header.end));
            let first = header.end as f64 + samples(header.mode.timing().before);
            let mut reception = Reception::new(header.mode, first, header.offset);
            reception.from_start = true;
            self.reception = Some(reception);
        }
        if self.reception.is_none()
            && let Some(found) = self.pulses.run(&self.signal, self.first, self.wanted)
        {
            self.reception = Some(found);
        }
        finished.extend(self.advance());
        self.forget();
        finished
    }

    /// Reads the lines that have arrived.
    fn advance(&mut self) -> Option<Picture> {
        let reception = self.reception.as_mut()?;
        let end = reception.advance(&self.signal, self.first)?;
        self.finish(end)
    }

    fn finish(&mut self, end: usize) -> Option<Picture> {
        let mut reception = self.reception.take()?;
        self.pulses.start(end);
        let picture = reception.finish(&self.signal, self.first)?;
        self.last = Some(picture.clone());
        Some(picture)
    }

    /// Drops what is not needed any more.
    fn forget(&mut self) {
        let end = self.first + self.signal.len();
        let keep = match &self.reception {
            Some(r) => (r.course.start(0) as usize).saturating_sub(RATE as usize),
            None => end.saturating_sub(MEMORY),
        };
        // Not every time, because the rest has to be moved.
        if keep > self.first + MEMORY / 4 {
            self.signal.drain(..keep - self.first);
            self.signal.shrink_to(2 * MEMORY);
            self.first = keep;
        }
    }
}

/// Finds a picture whose header was missed by the regular distance of its pulses.
#[derive(Default)]
struct PulseSearch {
    /// Strength of the pulse at each place, for all lengths and offsets.
    strengths: Vec<[f32; LENGTHS.len() * OFFSETS.len()]>,
    /// Position of the first of them.
    first: usize,
    /// When to look again.
    next: usize,
}

/// In ms.
const LENGTHS: [f64; 3] = [5.0, 9.0, 20.0];
/// In Hz. A pulse is found up to half a step beside them.
const OFFSETS: [f64; 7] = [-150.0, -100.0, -50.0, 0.0, 50.0, 100.0, 150.0];
/// Samples between two places, 1 ms.
const HOP: usize = RATE as usize / 1000;
/// Lines that have to be there, and the time they have to take at least, in ms.
const LINES: usize = 8;
const TIME: f64 = 4_000.0;

impl PulseSearch {
    /// Only looks at what comes after `position`.
    fn start(&mut self, position: usize) {
        self.strengths.clear();
        self.first = position;
        self.next = position;
    }

    fn run(
        &mut self,
        signal: &[Complex32],
        first: usize,
        wanted: Option<Mode>,
    ) -> Option<Reception> {
        let end = first + signal.len();
        let longest = samples(LENGTHS[2]) as usize;
        if self.first < first {
            let gone = (first - self.first).div_ceil(HOP);
            self.strengths.drain(..gone.min(self.strengths.len()));
            self.first += gone * HOP;
        }
        loop {
            let at = self.first + self.strengths.len() * HOP;
            if at + longest > end {
                break;
            }
            let part = &signal[at - first..];
            self.strengths.push(std::array::from_fn(|i| {
                let length = samples(LENGTHS[i / OFFSETS.len()]) as usize;
                power(&part[..length], SYNC + OFFSETS[i % OFFSETS.len()])
            }));
        }
        if end < self.next {
            return None;
        }
        self.next = end + RATE as usize / 2;

        let mut best: Option<(f32, Reception)> = None;
        let mut modes: Vec<Mode> = wanted.map_or(Mode::ALL.into(), |m| vec![m]);
        // A longer distance could be a multiple of the right one, so it has to be clearly better.
        modes.sort_by(|a, b| a.timing().line.total_cmp(&b.timing().line));
        for mode in modes {
            if let Some((score, at, offset)) = self.fold(mode, wanted.is_some())
                && best.as_ref().is_none_or(|b| score > 1.1 * b.0)
            {
                best = Some((score, self.trace_back(mode, at, offset)));
            }
        }
        best.map(|b| b.1)
    }

    /// Adds up the last lines of a mode at every place in the line. Returns how clear the pulses are, the place of the
    /// first one and which offset fits.
    fn fold(&self, mode: Mode, wanted: bool) -> Option<(f32, usize, usize)> {
        let timing = mode.timing();
        let lines = ((TIME / timing.line).ceil() as usize).max(LINES);
        let window = (lines as f64 * timing.line).ceil() as usize;
        let from = self.strengths.len().checked_sub(window)?;
        // Chosen by hand, a weak signal is enough.
        let (clear, needed) = if wanted { (0.22, 0.6) } else { (0.4, 0.75) };
        let length = LENGTHS
            .iter()
            .position(|l| timing.sync.length < l * 1.5)
            .unwrap_or(LENGTHS.len() - 1);
        let mut best: Option<(f32, usize, usize)> = None;
        for offset in 0..OFFSETS.len() {
            let column = length * OFFSETS.len() + offset;
            let at = |place: usize, line: usize| {
                from + place + (line as f64 * timing.line).round() as usize
            };
            let places = timing.line as usize;
            let mut sums = vec![0.0f32; places];
            for (place, sum) in sums.iter_mut().enumerate() {
                *sum = (0..lines)
                    .filter_map(|line| self.strengths.get(at(place, line)))
                    .map(|s| s[column])
                    .sum::<f32>()
                    / lines as f32;
            }
            let usual = sums.iter().sum::<f32>() / places as f32;
            let place = (0..places).max_by(|a, b| sums[*a].total_cmp(&sums[*b]))?;
            let score = sums[place] - usual;
            // Longer tones, such as those of Morse code, are still there beside the place of the pulse.
            let away = 2 * LENGTHS[length] as usize;
            let beside = sums[(place + away) % places].max(sums[(place + places - away) % places]);
            let there = (0..lines)
                .filter_map(|line| self.strengths.get(at(place, line)))
                .filter(|s| s[column] > 0.6 * sums[place])
                .count();
            if score > clear
                && beside < 0.5 * sums[place]
                && there as f32 >= needed * lines as f32
                && best.is_none_or(|b| score > b.0)
            {
                best = Some((score, from + place, column));
            }
        }
        best
    }

    /// Goes back to the first line that is there.
    fn trace_back(&self, mode: Mode, place: usize, column: usize) -> Reception {
        let timing = mode.timing();
        let (mut first, mut at, mut missing) = (place as f64, place as f64, 0);
        while missing < 3 && at > timing.line {
            at -= timing.line;
            let near = (at as usize).saturating_sub(2)..(at as usize + 3).min(self.strengths.len());
            let strongest = self.strengths[near]
                .iter()
                .map(|s| s[column])
                .fold(0.0, f32::max);
            if strongest > CLEAR {
                (first, missing) = (at, 0);
            } else {
                missing += 1;
            }
        }
        let pulse = self.first as f64 + first * HOP as f64;
        let offset = OFFSETS[column % OFFSETS.len()];
        // Of Scottie the part of the line before the pulse is there too, if it was kept.
        Reception::new(mode, pulse - samples(timing.sync.start), offset)
    }
}

/// A picture that is being received.
struct Reception {
    mode: Mode,
    timing: Timing,
    course: Course,
    offset: f64,
    from_start: bool,
    /// Lines that were there already when the mode was chosen by hand.
    chosen: usize,
    /// The pulse of each line that has arrived, moved to the start of the line.
    pulses: Vec<Option<Pulse>>,
    /// Where each line was when it was drawn.
    drawn: Vec<f64>,
    picture: Option<Picture>,
}

impl Reception {
    fn new(mode: Mode, first: f64, offset: f64) -> Self {
        let timing = mode.timing();
        Self {
            mode,
            course: Course::new(first, samples(timing.line), true),
            timing,
            offset,
            from_start: false,
            chosen: 0,
            pulses: Vec::new(),
            drawn: Vec::new(),
            picture: None,
        }
    }

    fn sync(&self) -> Scan {
        self.timing.sync
    }

    /// Reads the lines that have arrived. Returns the position after the picture once it is over.
    fn advance(&mut self, signal: &[Complex32], first: usize) -> Option<usize> {
        if !self.from_start && self.pulses.is_empty() {
            // Its place is only known to a millisecond, and nothing is known about the speed.
            self.course = Course::new(self.course.start(0), samples(self.timing.line), false);
        }
        let end = (first + signal.len()) as f64;
        let before = self.pulses.len();
        while self.pulses.len() < self.timing.lines() {
            let line = self.pulses.len();
            // The search for the pulse and the filters look a little further.
            if self.course.start(line + 1).max(
                self.course.start(line) + samples(self.sync().start + 2.0 * self.sync().length),
            ) + samples(15.0)
                > end
            {
                break;
            }
            self.pulses.push(self.find(signal, first, line, 0.0));
            self.follow_jump(signal, first);
            if self.pulses.len() <= 40 || self.pulses.len().is_multiple_of(8) {
                self.settle(signal, first);
            }
        }
        if self.pulses.len() > before {
            self.settle(signal, first);
            self.draw(signal, first);
        }
        let position = self.course.start(self.pulses.len()) as usize;
        if self.pulses.len() == self.timing.lines() {
            return Some(position);
        }
        let silent = self.pulses.len() - self.heard().max(self.chosen);
        (silent as f64 * self.timing.line > PATIENCE).then_some(position)
    }

    /// Lines up to the last clear pulse.
    fn heard(&self) -> usize {
        // Noise alone looks like a weak pulse now and then.
        let limit = CLEAR.max(0.5 * self.usual_strength());
        let clear = |p: &Option<Pulse>| p.is_some_and(|p| p.strength > limit);
        (0..self.pulses.len())
            .rev()
            .find(|i| {
                let near = &self.pulses[i.saturating_sub(3)..=*i];
                clear(&self.pulses[*i]) && near.iter().filter(|p| clear(p)).count() >= 2
            })
            .map_or(0, |i| i + 1)
    }

    /// Looks for the pulse of a line, `later` samples after the place where it should be.
    fn find(&self, signal: &[Complex32], first: usize, line: usize, later: f64) -> Option<Pulse> {
        let start = samples(self.sync().start);
        let near = self.course.start(line) + later + start - first as f64;
        if near < 0.0 {
            return None;
        }
        let length = samples(self.sync().length) as usize;
        let found = pulse(
            signal,
            near,
            samples(4.0) as usize,
            length,
            SYNC + self.offset,
        )?;
        (found.strength > 0.5 * CLEAR).then_some(Pulse {
            at: found.at + first as f64 - start,
            ..found
        })
    }

    fn settle(&mut self, signal: &[Complex32], first: usize) {
        self.course.fit(&self.pulses);
        if self.from_start {
            return;
        }
        // Without a header the pulses are the only known tone.
        let mut sums = [Complex32::default(); 2];
        const LAGS: [usize; 2] = [5, 15];
        let sync = self.sync();
        for (line, _) in self
            .pulses
            .iter()
            .enumerate()
            .filter(|(_, p)| p.is_some_and(|p| p.strength > CLEAR))
        {
            let start = self.course.start(line) + samples(sync.start) - first as f64;
            let edge = samples(sync.length * 0.15);
            let (from, to) = (start + edge, start + samples(sync.length) - edge);
            if from < 0.0 || to as usize > signal.len() {
                continue;
            }
            for (sum, lag) in sums.iter_mut().zip(LAGS) {
                *sum += slip(&signal[from as usize..to as usize], lag);
            }
        }
        if sums[1].norm() > 0.0 {
            let [coarse, fine] = [0, 1].map(|i| frequency(sums[i], LAGS[i]));
            let turn = RATE / LAGS[1] as f64;
            let tone = fine + ((coarse - fine) / turn).round() * turn;
            self.offset = (tone - SYNC).clamp(-REACH, REACH);
        }
    }

    /// When samples were lost on the way, all later pulses are at another place.
    fn follow_jump(&mut self, signal: &[Complex32], first: usize) {
        const LOOK: usize = 5;
        let lines = self.pulses.len();
        let clear = |p: &Option<Pulse>| p.is_some_and(|p| p.strength > 1.5 * CLEAR);
        // Only if there was a good signal that is missing now.
        let good = self.pulses.iter().filter(|p| clear(p)).count();
        if lines < 2 * LOOK
            || good * 2 < lines - LOOK
            || self.pulses[lines - LOOK..].iter().any(clear)
        {
            return;
        }
        let sync = self.sync();
        let length = samples(sync.length) as usize;
        let tone = SYNC + self.offset;
        let period = samples(self.timing.line);
        let hop = samples(1.0);
        let strength = |line: usize, later: f64| {
            let at = self.course.start(line) + samples(sync.start) + later - first as f64;
            let part = signal.get(at.max(0.0) as usize..)?.get(..length)?;
            Some(power(part, tone))
        };
        // Later is not there yet for the last line.
        let recent = lines - LOOK..lines - 1;
        let places = (period / hop) as i64;
        let best = (-places / 2..places / 2)
            .map(|place| {
                let later = place as f64 * hop;
                let all = recent.clone().filter_map(|line| strength(line, later));
                (all.sum::<f32>() / recent.len() as f32, later)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((mean, later)) = best
            && mean > 2.0 * CLEAR
        {
            let from = recent
                .clone()
                .find(|line| strength(*line, later).is_some_and(|s| s > 0.6 * mean))
                .unwrap_or(recent.start);
            self.course.jump(from, later);
            for line in from..lines {
                self.pulses[line] = self.find(signal, first, line, 0.0);
            }
        }
    }

    /// The median of the pulses.
    fn usual_strength(&self) -> f32 {
        let mut all: Vec<f32> = self.pulses.iter().flatten().map(|p| p.strength).collect();
        all.sort_by(f32::total_cmp);
        all.get(all.len() / 2).copied().unwrap_or(0.0)
    }

    /// Strength of the signal compared to all noise in the filter.
    fn quality(&self) -> f32 {
        // Even a perfect pulse does not reach 1, because of its edges.
        let middle = (self.usual_strength() / 0.985).clamp(0.01, 0.999);
        middle / (1.0 - middle)
    }

    /// Draws the lines that are new, and those that turned out to be somewhere else.
    fn draw(&mut self, signal: &[Complex32], first: usize) {
        let (width, height) = (self.timing.width, self.timing.height);
        let ratio = self.quality();
        let picture = self.picture.get_or_insert_with(|| Picture {
            mode: self.mode,
            width,
            height,
            pixels: Arc::new(vec![0; width * height * 3]),
            rows: 0,
            finished: false,
            from_start: self.from_start,
            offset: 0.0,
            slant: 0.0,
            quality: 0.0,
        });
        // All points move if the tones were measured better.
        if (picture.offset as f64 - self.offset).abs() > 2.0 {
            picture.offset = self.offset as f32;
            self.drawn.clear();
        }
        picture.slant = (self.course.drift() * 1e6) as f32;
        picture.quality = 10.0 * ratio.log10();
        picture.rows = self.pulses.len() * self.timing.rows();

        let reader = Reader {
            signal,
            first: first as f64,
            timing: &self.timing,
            offset: self.offset,
            ratio,
            // Chosen by trying it with pictures in noise: a little blur looks better than speckles.
            window: (0.3 + (28.0 - 10.0 * ratio.log10() as f64) * 0.08).clamp(0.3, 2.2),
        };
        let odd = match self.timing.colors {
            Colors::Alternating { kind, .. } if !self.from_start => {
                reader.starts_odd(kind, &self.course, self.pulses.len())
            }
            _ => false,
        };
        let pixels = Arc::make_mut(&mut picture.pixels);
        let limit = samples(self.timing.point()) * 0.3;
        for line in 0..self.pulses.len() {
            let start = self.course.start(line);
            // Colors of alternating lines come from the next line too, which was not there before.
            let fresh = matches!(self.timing.colors, Colors::Alternating { .. })
                && line + 2 > self.drawn.len();
            if !fresh
                && self
                    .drawn
                    .get(line)
                    .is_some_and(|d| (d - start).abs() < limit)
            {
                continue;
            }
            let from = line * self.timing.rows() * width * 3;
            let rows = &mut pixels[from..from + self.timing.rows() * width * 3];
            reader.read(line, &self.course, self.pulses.len(), odd, rows);
            if line < self.drawn.len() {
                self.drawn[line] = start;
            } else {
                self.drawn.push(start);
            }
        }
    }

    /// The picture, if anything of it was received.
    fn finish(&mut self, signal: &[Complex32], first: usize) -> Option<Picture> {
        let complete = self.pulses.len() == self.timing.lines();
        let heard = self.heard();
        if heard < 2 {
            return None;
        }
        // After the last pulse there is only noise.
        let silence = (self.pulses.len() - heard) as f64 * self.timing.line;
        if !complete || !self.from_start || silence > PATIENCE / 2.0 {
            self.pulses.truncate(heard);
        }
        self.settle(signal, first);
        self.drawn.clear();
        self.draw(signal, first);
        let mut picture = self.picture.take()?;
        let received = picture.rows * picture.width * 3;
        Arc::make_mut(&mut picture.pixels)[received..].fill(0);
        picture.finished = true;
        Some(picture)
    }
}

/// Turns tones into points.
struct Reader<'a> {
    signal: &'a [Complex32],
    /// Position of the signal.
    first: f64,
    timing: &'a Timing,
    offset: f64,
    /// Strength of the signal compared to noise.
    ratio: f32,
    /// Time in ms that a tone has to be measured at least in this noise.
    window: f64,
}

impl Reader<'_> {
    /// Values from 0 to 255 of so many points in a part of a line. In noise more samples are needed for a tone than one
    /// point has; `blur` times as many are taken.
    fn scan(&self, start: f64, scan: Scan, points: usize, blur: f64) -> Vec<f32> {
        let start = start - self.first + samples(scan.start);
        let step = samples(scan.length) / points as f64;
        let half = (step * 0.8).max(samples(self.window * blur) / 2.0).max(1.2);
        // Noise pulls every tone to the middle of the filter. Its usual part is taken out again.
        let noise = 0.75 / (1.0 + self.ratio);
        (0..points)
            .map(|i| {
                let middle = start + (i as f64 + 0.5) * step;
                let from = (middle - half).ceil().max(1.0) as usize;
                let to = ((middle + half) as usize + 1).min(self.signal.len());
                let (mut turn, mut energy) = (Complex32::default(), 0.0);
                for n in from..to {
                    // The turn from one sample to the next belongs to the time between them.
                    let away = (n as f64 - 0.5 - middle).abs() / half;
                    let weight = (1.0 - away).max(0.0) as f32;
                    let (x, previous) = (self.signal[n], self.signal[n - 1]);
                    turn += x * previous.conj() * weight;
                    energy += (x.norm_sqr() + previous.norm_sqr()) / 2.0 * weight;
                }
                let tone = frequency(turn - energy * noise, 1) - self.offset;
                (((tone - BLACK) / (WHITE - BLACK)) * 255.0) as f32
            })
            .collect()
    }

    /// Reads the rows of a line. `lines` have been received.
    fn read(&self, line: usize, course: &Course, lines: usize, odd: bool, rows: &mut [u8]) {
        let width = self.timing.width;
        let start = course.start(line);
        // Eyes do not notice that colors are less sharp than the brightness.
        const SOFT: f64 = 2.0;
        let color = |scan: Scan| self.scan(start, scan, width, SOFT);
        let all = |scans: &[Scan]| -> Vec<Vec<f32>> {
            scans
                .iter()
                .map(|s| self.scan(start, *s, width, 1.0))
                .collect()
        };
        match self.timing.colors {
            Colors::Rgb(scans) => {
                let parts = all(&scans);
                for (x, point) in rows.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    for (value, part) in point.iter_mut().zip(&parts) {
                        *value = byte(part[x]);
                    }
                }
            }
            Colors::Differences(scans) => {
                let bright = self.scan(start, scans[0], width, 1.0);
                paint(rows, &bright, &color(scans[1]), &color(scans[2]));
            }
            Colors::Pair(scans) => {
                let (red, blue) = (color(scans[1]), color(scans[2]));
                let (upper, lower) = rows.split_at_mut(width * 3);
                for (row, scan) in [(upper, scans[0]), (lower, scans[3])] {
                    paint(row, &self.scan(start, scan, width, 1.0), &red, &blue);
                }
            }
            Colors::Alternating {
                bright, difference, ..
            } => {
                let bright = self.scan(start, bright, width, 1.0);
                // The other color is in the next line, or in the one before while that has not arrived.
                let is_blue = |line: usize| line.is_multiple_of(2) == odd;
                let other = match line {
                    0 => 1,
                    _ if is_blue(line) => line - 1,
                    _ if line + 1 < lines => line + 1,
                    _ => line - 1,
                };
                let color = |line: usize| {
                    if line < lines {
                        self.scan(course.start(line), difference, width, SOFT)
                    } else {
                        vec![128.0; width]
                    }
                };
                let (own, other) = (color(line), color(other));
                if is_blue(line) {
                    paint(rows, &bright, &other, &own);
                } else {
                    paint(rows, &bright, &own, &other);
                }
            }
        }
    }

    /// Whether the first line has the color difference that usually comes second.
    fn starts_odd(&self, kind: Scan, course: &Course, lines: usize) -> bool {
        // Without the edges.
        let middle = Scan {
            start: kind.start + kind.length * 0.2,
            length: kind.length * 0.6,
        };
        let votes = (0..lines).map(|line| {
            let high = self.scan(course.start(line), middle, 1, 1.0)[0] - 127.5;
            let high = high.clamp(-127.5, 127.5);
            if line.is_multiple_of(2) { high } else { -high }
        });
        votes.sum::<f32>() > 0.0
    }
}

fn byte(x: f32) -> u8 {
    // Turns values that are not numbers into 0.
    x.round() as u8
}

/// Mixes brightness and color differences.
fn paint(row: &mut [u8], bright: &[f32], red: &[f32], blue: &[f32]) {
    for (x, point) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let y = 1.164 * (bright[x].clamp(0.0, 255.0) - 16.0);
        let r = red[x].clamp(0.0, 255.0) - 128.0;
        let b = blue[x].clamp(0.0, 255.0) - 128.0;
        point[0] = byte(y + 1.596 * r);
        point[1] = byte(y - 0.813 * r - 0.392 * b);
        point[2] = byte(y + 2.017 * b);
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_signal::{noise, picture, sound};
    use super::*;

    /// Tries all of them at the same time, because decoding whole pictures takes long.
    fn for_each<T: Send>(all: impl IntoIterator<Item = T>, test: impl Fn(T) + Sync) {
        std::thread::scope(|scope| {
            for one in all {
                let test = &test;
                scope.spawn(move || test(one));
            }
        });
    }

    /// Decodes in blocks as they come from a radio.
    fn receive(decoder: &mut Decoder, sound: &[f32]) -> Vec<Picture> {
        let mut all = Vec::new();
        for block in sound.chunks(1_600) {
            all.extend(decoder.process(block));
        }
        all
    }

    /// Average difference of all values in these rows.
    fn difference(received: &Picture, sent: &[u8], rows: std::ops::Range<usize>) -> f32 {
        let row = received.width * 3;
        let part = rows.start * row..rows.end * row;
        let pairs = received.pixels[part.clone()].iter().zip(&sent[part]);
        let count = pairs.len() as f32;
        pairs.map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / count
    }

    /// Effective value of the noise in the whole sound for this ratio within the 2300 Hz of the filter.
    fn level(ratio_db: f32) -> f32 {
        let signal = 0.5 * 0.5 / 2.0;
        let density = signal / 10f32.powf(ratio_db / 10.0) / 2_300.0;
        (density * AUDIO_RATE as f32 / 2.0).sqrt()
    }

    fn add_noise(sound: &mut [f32], ratio_db: f32) {
        let count = sound.len();
        for (x, n) in sound.iter_mut().zip(noise(count, level(ratio_db))) {
            *x += n;
        }
    }

    fn surrounded(sound: Vec<f32>) -> Vec<f32> {
        [vec![0.0; 30_000], sound, vec![0.0; 48_000]].concat()
    }

    #[test]
    fn recognizes_and_reads_every_mode() {
        for_each(Mode::ALL, |mode| {
            let sent = picture(mode);
            let sound = surrounded(sound(mode, &sent, 0.0, 0.0));
            let mut decoder = Decoder::new();
            let all = receive(&mut decoder, &sound);
            assert_eq!(all.len(), 1, "{mode:?}");
            let got = &all[0];
            assert_eq!(got.mode, mode);
            assert_eq!(got.rows, got.height, "{mode:?}");
            assert!(got.finished && got.from_start, "{mode:?}");
            let difference = difference(got, &sent, 0..got.height);
            assert!(difference < 3.5, "{mode:?}: {difference}");
            assert!(got.slant.abs() < 20.0, "{mode:?}: {}", got.slant);
            assert!(!decoder.is_receiving());
        });
    }

    #[test]
    fn corrects_slant_and_a_wrong_frequency() {
        for (mode, clock, offset) in [
            (Mode::Pd120, 3e-3, 80.0),
            (Mode::Martin1, -3e-3, -120.0),
            (Mode::Scottie2, 1e-3, 180.0),
            (Mode::Robot36, -1e-3, -50.0),
        ] {
            let sent = picture(mode);
            let sound = surrounded(sound(mode, &sent, clock, offset));
            let got = receive(&mut Decoder::new(), &sound).remove(0);
            let slant = got.slant as f64 + clock * 1e6;
            assert!(slant.abs() < 30.0, "{mode:?}: {}", got.slant);
            assert!((got.offset as f64 - offset).abs() < 3.0, "{}", got.offset);
            let difference = difference(&got, &sent, 0..got.height);
            assert!(difference < 6.0, "{mode:?}: {difference}");
        }
    }

    #[test]
    fn reads_through_noise() {
        for (mode, ratio, most) in [
            (Mode::Pd120, 15.0, 16.0),
            (Mode::Martin1, 15.0, 12.0),
            (Mode::Scottie1, 6.0, 26.0),
            // Hardly to be seen, but recognized and in its place.
            (Mode::Martin1, 0.0, 60.0),
        ] {
            let sent = picture(mode);
            let mut sound = surrounded(sound(mode, &sent, 3e-4, 40.0));
            add_noise(&mut sound, ratio);
            let all = receive(&mut Decoder::new(), &sound);
            assert_eq!(all.len(), 1, "{mode:?} {ratio}");
            let got = &all[0];
            assert_eq!((got.mode, got.rows), (mode, got.height));
            assert!((got.slant + 300.0).abs() < 60.0, "{mode:?}: {}", got.slant);
            let difference = difference(got, &sent, 0..got.height);
            assert!(difference < most, "{mode:?} {ratio}: {difference}");
        }
    }

    #[test]
    fn finds_a_picture_without_its_beginning() {
        for_each(Mode::ALL, |mode| {
            let sent = picture(mode);
            let whole = sound(mode, &sent, 1e-4, 60.0);
            // The header takes 0.91 s. A few lines are missing too.
            let timing = mode.timing();
            let missing = 0.91 + timing.line * 6.4 / 1e3;
            let mut sound = whole[(missing * AUDIO_RATE as f64) as usize..].to_vec();
            sound.extend(vec![0.0; 48_000 * 22]);
            add_noise(&mut sound, 20.0);
            let all = receive(&mut Decoder::new(), &sound);
            assert_eq!(all.len(), 1, "{mode:?}");
            let got = &all[0];
            assert_eq!(got.mode, mode);
            assert!(!got.from_start);
            assert!((got.offset - 60.0).abs() < 12.0, "{mode:?}: {}", got.offset);
            let lines = got.rows / timing.rows();
            // The part of the line before the first pulse is lost.
            assert!(
                (timing.lines() - 8..=timing.lines() - 6).contains(&lines),
                "{mode:?}: {lines}"
            );
            // The rows are too high up by those that are missing.
            let row = got.width * 3;
            let missing = got.height - got.rows;
            let count = got.rows * row;
            let sum: u64 = got.pixels[..count]
                .iter()
                .zip(&sent[missing * row..])
                .map(|(a, b)| a.abs_diff(*b) as u64)
                .sum();
            let difference = sum as f32 / count as f32;
            assert!(difference < 20.0, "{mode:?}: {difference}");
        });
    }

    #[test]
    fn a_mode_chosen_by_hand_finds_weaker_signals() {
        let mode = Mode::Martin1;
        let sent = picture(mode);
        let mut sound = sound(mode, &sent, 0.0, 0.0)[48_000 * 5..].to_vec();
        add_noise(&mut sound, -3.0);
        let mut decoder = Decoder::new();
        receive(&mut decoder, &sound[..48_000 * 20]);
        assert!(!decoder.is_receiving(), "too weak to be sure");
        decoder.set_mode(Some(mode));
        receive(&mut decoder, &sound[48_000 * 20..48_000 * 40]);
        assert_eq!(decoder.picture().map(|p| p.mode), Some(mode));
    }

    #[test]
    fn a_picture_can_be_read_again_in_another_mode() {
        let sent = picture(Mode::Scottie1);
        let sound = surrounded(sound(Mode::Scottie1, &sent, 0.0, 0.0));
        let mut decoder = Decoder::new();
        receive(&mut decoder, &sound[..48_000 * 30]);
        decoder.set_mode(Some(Mode::Martin2));
        assert_eq!(decoder.picture().unwrap().mode, Mode::Martin2);
        decoder.set_mode(Some(Mode::Scottie1));
        let got = receive(&mut decoder, &sound[48_000 * 30..]).remove(0);
        let difference = difference(&got, &sent, 0..got.height);
        assert!(difference < 1.0, "{difference}");
    }

    #[test]
    fn lost_samples_do_not_break_the_rest() {
        for (mode, lost) in [(Mode::Pd120, 9_000), (Mode::Martin1, 4_000)] {
            let sent = picture(mode);
            let mut sound = surrounded(sound(mode, &sent, 0.0, 0.0));
            sound.drain(48_000 * 40..48_000 * 40 + lost);
            let got = receive(&mut Decoder::new(), &sound).remove(0);
            let start = 48_000 * 40 / (mode.timing().line * 48.0) as usize * mode.timing().rows();
            let before = difference(&got, &sent, 0..start - 8);
            let after = difference(&got, &sent, start + 4..got.height - 8);
            assert!(before < 2.0, "{mode:?}: {before}");
            assert!(after < 4.0, "{mode:?}: {after}");
        }
    }

    #[test]
    fn a_new_picture_ends_the_old_one() {
        let first = sound(Mode::Scottie2, &picture(Mode::Scottie2), 0.0, 0.0);
        let second = sound(Mode::Robot36, &picture(Mode::Robot36), 0.0, 0.0);
        let sound = [&first[..48_000 * 30], &second, &vec![0.0; 48_000]].concat();
        let all = receive(&mut Decoder::new(), &surrounded(sound));
        let modes: Vec<_> = all.iter().map(|p| p.mode).collect();
        assert_eq!(modes, [Mode::Scottie2, Mode::Robot36]);
        assert!((95..110).contains(&all[0].rows), "{}", all[0].rows);
        assert!(
            all[0].pixels[all[0].rows * 320 * 3..]
                .iter()
                .all(|x| *x == 0)
        );
    }

    #[test]
    fn a_signal_that_goes_away_ends_the_picture() {
        let mode = Mode::Pd120;
        let mut sound = sound(mode, &picture(mode), 0.0, 0.0);
        sound.truncate(48_000 * 40);
        sound.extend(vec![0.0; 48_000 * 25]);
        add_noise(&mut sound, 20.0);
        let all = receive(&mut Decoder::new(), &sound);
        assert_eq!(all.len(), 1);
        assert!((148..=156).contains(&all[0].rows), "{}", all[0].rows);
    }

    /// Noise, steady tones, Morse code and something like a voice.
    #[test]
    fn sees_no_pictures_where_there_are_none() {
        let seconds = 180;
        let time = |i: usize| i as f64 / AUDIO_RATE as f64;
        let sounds: [(&str, Box<dyn Fn(usize) -> f64 + Send>); 4] = [
            ("noise", Box::new(|_| 0.0)),
            ("tone", Box::new(|i| (TAU * 1200.0 * time(i)).sin())),
            (
                "morse code",
                Box::new(|i| {
                    let on = (time(i) / 0.06) as u64 * 7919 % 13 < 6;
                    if on {
                        (TAU * 1210.0 * time(i)).sin()
                    } else {
                        0.0
                    }
                }),
            ),
            (
                "voice",
                Box::new(|i| {
                    let t = time(i);
                    let pitch = 140.0 + 25.0 * (TAU * 0.4 * t).sin();
                    let loud = (TAU * 2.1 * t).sin().max(0.0);
                    (1..20)
                        .map(|n| (n as f64 * TAU * pitch * t).sin() / n as f64)
                        .sum::<f64>()
                        * loud
                }),
            ),
        ];
        for_each(sounds, |(name, make)| {
            let mut sound: Vec<f32> = (0..48_000 * seconds)
                .map(|i| 0.3 * make(i) as f32)
                .collect();
            add_noise(&mut sound, 15.0);
            let mut decoder = Decoder::new();
            let all = receive(&mut decoder, &sound);
            assert!(all.is_empty() && !decoder.is_receiving(), "{name}");
        });
    }
}
