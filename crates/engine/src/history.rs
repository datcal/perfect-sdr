// SPDX-License-Identifier: MPL-2.0

//! The last minutes of everything a radio received, to listen to it once more or to begin a recording earlier.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use perfect_sdr_dsp::{AUDIO_RATE, Complex32, Demodulator, OffsetFilter};

use crate::{Settings, demodulator};

/// Filters and gain control need a moment to settle, so the sound is made from this much earlier on and only then heard.
const RUN_UP: Duration = Duration::from_millis(300);
/// Kept beyond what was asked for, so that the oldest part is not thrown away while it is listened to.
const SPARE: Duration = Duration::from_secs(2);
/// Closer to the present than this is the present.
const NOW: Duration = Duration::from_millis(300);

/// Samples that arrived together, all from the same band.
pub(crate) struct Block {
    /// When they had arrived.
    time: Instant,
    center: f64,
    rate: u32,
    /// I and Q as they came from the radio. All supported receivers have 8 bits, so nothing is lost.
    samples: Vec<[u8; 2]>,
}

impl Block {
    pub fn new(time: Instant, center: f64, rate: u32, samples: &[Complex32]) -> Self {
        let byte = |x: f32| (x * 127.5 + 127.5).round() as u8;
        Self {
            time,
            center,
            rate,
            samples: samples.iter().map(|x| [byte(x.re), byte(x.im)]).collect(),
        }
    }

    fn samples(&self) -> Vec<Complex32> {
        let value = |byte: u8| (byte as f32 - 127.5) / 127.5;
        let pairs = self.samples.iter();
        pairs
            .map(|[i, q]| Complex32::new(value(*i), value(*q)))
            .collect()
    }

    fn length(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / self.rate as f64)
    }
}

#[derive(Default)]
pub(crate) struct History {
    blocks: VecDeque<Arc<Block>>,
    /// Number of the first of them, counted from the start.
    first: u64,
    keep: Duration,
}

impl History {
    /// Zero keeps nothing.
    pub fn set_length(&mut self, keep: Duration) {
        self.keep = keep;
        self.forget();
    }

    pub fn is_on(&self) -> bool {
        !self.keep.is_zero()
    }

    pub fn push(&mut self, block: Block) {
        self.blocks.push_back(Arc::new(block));
        self.forget();
    }

    fn forget(&mut self) {
        if self.keep.is_zero() {
            self.first += self.blocks.len() as u64;
            self.blocks = VecDeque::new();
        }
        let Some(newest) = self.blocks.back().map(|b| b.time) else {
            return;
        };
        while newest - self.blocks[0].time > self.keep + SPARE {
            self.blocks.pop_front();
            self.first += 1;
        }
    }

    /// The oldest moment that can be listened to, and the newest.
    pub fn range(&self) -> Option<(Instant, Instant)> {
        let (oldest, newest) = (self.blocks.front()?.time, self.blocks.back()?.time);
        let limit = newest.checked_sub(self.keep);
        Some((limit.map_or(oldest, |l| l.max(oldest)), newest))
    }

    /// Number of the first block that arrived at this time or later.
    fn find(&self, time: Instant) -> u64 {
        self.first + self.blocks.partition_point(|b| b.time < time) as u64
    }

    fn get(&self, number: u64) -> Option<&Arc<Block>> {
        self.blocks.get(number.checked_sub(self.first)? as usize)
    }

    /// Everything since this moment, to be demodulated, with the time before that the filters need.
    pub fn since(&self, time: Instant) -> Past {
        let from = time.max(self.range().map_or(time, |r| r.0));
        let start = self.find(from.checked_sub(RUN_UP).unwrap_or(from));
        Past {
            blocks: (start..).map_while(|n| self.get(n).cloned()).collect(),
            from,
        }
    }

    /// The same, but only as far back as the radio stayed on the present band without a gap, and without the time before.
    pub fn since_on_this_band(&self, time: Instant, center: f64, rate: u32) -> Past {
        let from = time.max(self.range().map_or(time, |r| r.0));
        let mut blocks: Vec<Arc<Block>> = Vec::new();
        for block in self.blocks.iter().rev() {
            // A block that arrives late is no gap, but one that is missing for this long is.
            let gap = blocks
                .last()
                .is_some_and(|b| b.time - block.time > b.length() + Duration::from_secs(1));
            if block.time < from || (block.center, block.rate) != (center, rate) || gap {
                break;
            }
            blocks.push(block.clone());
        }
        blocks.reverse();
        Past { blocks, from }
    }
}

/// A part of the history that a recording begins with. It is worked on in the thread of the recording.
pub(crate) struct Past {
    blocks: Vec<Arc<Block>>,
    from: Instant,
}

impl Past {
    pub fn length(&self) -> Duration {
        let ends = self.blocks.first().zip(self.blocks.last());
        ends.map_or(Duration::ZERO, |(first, last)| {
            last.time - first.time.max(self.from)
        })
    }

    /// The sound with these settings, part by part.
    pub fn sound(self, settings: Settings) -> impl Iterator<Item = Vec<i16>> {
        let mut listener = Listener::new(0, self.from);
        self.blocks.into_iter().map(move |block| {
            let sound = listener.hear(&block, &settings);
            sound.iter().map(|x| value(*x)).collect()
        })
    }

    /// I and Q, part by part.
    pub fn signal(self) -> impl Iterator<Item = Vec<i16>> {
        let mut offset = None;
        self.blocks.into_iter().map(move |block| {
            let mut samples = block.samples();
            offset
                .get_or_insert_with(|| OffsetFilter::new(block.rate))
                .process(&mut samples);
            let pairs = samples.iter();
            pairs.flat_map(|x| [value(x.re), value(x.im)]).collect()
        })
    }
}

/// As it is written into files.
pub(crate) fn value(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// Demodulates old blocks one after the other.
struct Listener {
    /// Number of the next block.
    next: u64,
    /// What is before this only prepares the filters.
    from: Instant,
    demod: Option<(Demodulator, OffsetFilter, Settings)>,
    sound: Vec<f32>,
}

impl Listener {
    fn new(next: u64, from: Instant) -> Self {
        Self {
            next,
            from,
            demod: None,
            sound: Vec::new(),
        }
    }

    /// The sound of a block; nothing before the wanted time, and silence if its band did not have the frequency.
    fn hear(&mut self, block: &Block, settings: &Settings) -> &[f32] {
        self.next += 1;
        self.sound.clear();
        let settings = Settings {
            center: block.center,
            sample_rate: block.rate,
            ..settings.clone()
        };
        let reach = block.rate as f64 * 0.46 - settings.mode.bandwidth() / 2.0;
        if (settings.frequency - block.center).abs() > reach {
            self.demod = None;
            let count = block.samples.len() as u64 * AUDIO_RATE as u64 / block.rate as u64;
            self.sound.resize(count as usize, 0.0);
        } else {
            let old = self.demod.take().filter(|(_, _, old)| {
                (old.mode, old.sample_rate) == (settings.mode, settings.sample_rate)
            });
            let (mut demod, mut offset, old) = old.unwrap_or_else(|| {
                (
                    demodulator(&settings),
                    OffsetFilter::new(block.rate),
                    settings.clone(),
                )
            });
            if old != settings {
                demod.set_offset(settings.frequency - settings.center);
                demod.set_squelch(settings.squelch_db);
                demod.set_processing(settings.processing);
            }
            if old.center != settings.center {
                offset.reset();
            }
            let mut samples = block.samples();
            offset.process(&mut samples);
            demod.process(&samples, &mut self.sound);
            self.demod = Some((demod, offset, settings));
        }
        if block.time < self.from {
            self.sound.clear();
        }
        &self.sound
    }
}

/// Plays the history at the speed at which it was received.
pub(crate) struct Replay {
    listener: Listener,
    position: Instant,
    started: Instant,
    /// Sound made since then, in samples.
    made: u64,
}

impl Replay {
    /// `None` if the history has nothing from then, or it is as good as the present.
    pub fn start(history: &History, time: Instant) -> Option<Self> {
        let (oldest, newest) = history.range()?;
        let from = time.max(oldest);
        if newest.saturating_duration_since(from) < NOW {
            return None;
        }
        let start = history.find(from.checked_sub(RUN_UP).unwrap_or(from));
        Some(Self {
            listener: Listener::new(start, from),
            position: from,
            started: Instant::now(),
            made: 0,
        })
    }

    /// When what is heard now was received.
    pub fn position(&self) -> Instant {
        self.position
    }

    /// Gives the sound that is due by now to `play`. Returns false at the end of the history.
    pub fn play(
        &mut self,
        history: &History,
        settings: &Settings,
        mut play: impl FnMut(&[f32]),
    ) -> bool {
        let due = (self.started.elapsed().as_secs_f64() * AUDIO_RATE as f64) as u64;
        // What was forgotten in the meantime is skipped.
        self.listener.next = self.listener.next.max(history.first);
        while self.made < due {
            let Some(block) = history.get(self.listener.next) else {
                return false;
            };
            let sound = self.listener.hear(block, settings);
            play(sound);
            self.made += sound.len() as u64;
            self.position = self.position.max(block.time);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 960_000;
    const BLOCK: usize = 9_600;

    /// Blocks of 10 ms, `count` on each of the bands, with a carrier 100 kHz above the middle.
    fn history(keep: f32, count: u64, bands: &[f64]) -> (History, Instant) {
        let start = Instant::now();
        let mut history = History::default();
        history.set_length(Duration::from_secs_f32(keep));
        let samples: Vec<Complex32> = (0..BLOCK)
            .map(|i| {
                let turns = 100_000.0 * i as f64 / RATE as f64;
                Complex32::from_polar(0.5, (std::f64::consts::TAU * turns.fract()) as f32)
            })
            .collect();
        for (number, center) in bands
            .iter()
            .flat_map(|b| (0..count).map(move |_| b))
            .enumerate()
        {
            let time = start + Duration::from_millis(10) * number as u32;
            history.push(Block::new(time, *center, RATE, &samples));
        }
        (history, start)
    }

    #[test]
    fn keeps_samples_exactly_and_forgets_in_time() {
        let samples: Vec<Complex32> = (0..=255u8)
            .map(|b| {
                let x = (b as f32 - 127.5) / 127.5;
                Complex32::new(x, -x)
            })
            .collect();
        let block = Block::new(Instant::now(), 1e8, RATE, &samples);
        assert_eq!(block.samples(), samples);

        let (mut history, start) = history(1.0, 500, &[1e8]);
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(history.range(), Some((at(3990), at(4990))));
        assert_eq!(history.blocks.len(), 301);
        assert_eq!(history.find(at(4000)), 400);
        assert!(history.get(100).is_none() && history.get(400).unwrap().time == at(4000));
        history.set_length(Duration::ZERO);
        assert_eq!((history.range(), history.find(at(0))), (None, 500));
    }

    #[test]
    fn recordings_begin_at_the_wanted_time() {
        let (history, start) = history(10.0, 200, &[1e8, 1.02e8]);
        let settings = Settings {
            frequency: 1.021e8,
            ..Default::default()
        };
        let from = start + Duration::from_millis(1500);
        let past = history.since(from);
        assert_eq!(past.length(), Duration::from_millis(2490));
        let sound: Vec<i16> = past.sound(settings).flatten().collect();
        assert_eq!(sound.len(), 250 * 480);
        // On the band before, the frequency was not received.
        assert!(sound[..50 * 480].iter().all(|x| *x == 0));
        // The raw signal only goes back to where the band began.
        let past = history.since_on_this_band(from, 1.02e8, RATE);
        let signal: Vec<i16> = past.signal().flatten().collect();
        assert_eq!(signal.len(), 200 * BLOCK * 2);
        assert!((signal[0] - 16_384).abs() < 400, "{}", signal[0]);
        assert_eq!(
            history.since_on_this_band(from, 1e8, RATE).signal().count(),
            0
        );
    }

    #[test]
    fn a_gap_ends_the_raw_signal() {
        let (mut history, start) = history(60.0, 10, &[1e8]);
        let time = start + Duration::from_secs(5);
        history.push(Block::new(time, 1e8, RATE, &[Complex32::default(); 9600]));
        let past = history.since_on_this_band(start, 1e8, RATE);
        assert_eq!(past.signal().count(), 1);
    }

    #[test]
    fn replays_until_the_end() {
        let (history, start) = history(10.0, 100, &[1e8]);
        assert!(Replay::start(&history, start + Duration::from_millis(900)).is_none());
        assert!(Replay::start(&History::default(), start).is_none());
        let from = start + Duration::from_millis(600);
        let mut replay = Replay::start(&history, from).unwrap();
        assert_eq!(replay.position(), from);
        replay.started = Instant::now() - Duration::from_millis(100);
        let mut heard = 0;
        assert!(replay.play(&history, &Settings::default(), |s| heard += s.len()));
        assert!((4_800..9_600).contains(&heard), "{heard}");
        assert!(replay.position() > from);
        replay.started = Instant::now() - Duration::from_secs(5);
        assert!(!replay.play(&history, &Settings::default(), |s| heard += s.len()));
        assert_eq!(heard, 40 * 480);
    }
}
