// SPDX-License-Identifier: MPL-2.0

//! Finds out what kind of signal is received somewhere, in a thread of its own so that the sound goes on meanwhile.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};

use perfect_sdr_dsp::Complex32;
use perfect_sdr_dsp::identify::{Collector, Finding};

use crate::{Settings, lock};

/// Blocks of samples that may wait, about a second.
const WAITING: usize = 128;
/// Many signals come and go, so it looks this many times, about three seconds each.
const TRIES: u32 = 5;

/// A signal that was found, with its place in the radio spectrum.
#[derive(Clone, Debug, PartialEq)]
pub struct Examined {
    /// Middle of the signal in Hz.
    pub frequency: f64,
    /// The frequency to tune to for the most likely kind, in Hz.
    pub carrier: f64,
    pub finding: Finding,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// Collecting samples; true if there was no signal so far.
    Listening(bool),
    Found(Examined),
    /// No signal came.
    Nothing,
    /// The radio was tuned to another band, or stopped.
    Interrupted,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Examination {
    /// The examined part of the band in Hz.
    pub low: f64,
    pub high: f64,
    pub progress: Progress,
}

#[derive(Default)]
pub(crate) struct Shared {
    /// Counts what was asked for, so that an old answer is not written over a new one.
    number: AtomicU64,
    state: Mutex<Option<Examination>>,
}

impl Shared {
    pub fn get(&self) -> Option<Examination> {
        lock(&self.state).clone()
    }

    pub fn clear(&self) {
        let mut state = lock(&self.state);
        self.number.fetch_add(1, Relaxed);
        *state = None;
    }
}

/// Where one examination writes what it knows.
struct Report {
    shared: Arc<Shared>,
    number: u64,
    part: (f64, f64),
}

impl Report {
    fn write(&self, progress: Progress) {
        let mut state = lock(&self.shared.state);
        if self.shared.number.load(Relaxed) == self.number {
            let (low, high) = self.part;
            *state = Some(Examination {
                low,
                high,
                progress,
            });
        }
    }
}

/// Runs until it knows something or is dropped.
pub(crate) struct Examiner {
    samples: SyncSender<Vec<Complex32>>,
}

impl Examiner {
    /// `None` if the radio does not receive this part of the band, which is reported too.
    pub fn start(shared: Arc<Shared>, settings: &Settings, part: (f64, f64)) -> Option<Self> {
        let report = Report {
            number: shared.number.fetch_add(1, Relaxed) + 1,
            shared,
            part,
        };
        let (middle, reach) = ((part.0 + part.1) / 2.0, (part.1 - part.0) / 2.0);
        let (rate, offset) = (settings.sample_rate, middle - settings.center);
        if reach.is_nan() || reach <= 0.0 || offset.abs() + reach > rate as f64 / 2.0 {
            report.write(Progress::Interrupted);
            return None;
        }
        report.write(Progress::Listening(false));
        let (samples, inbox) = sync_channel(WAITING);
        let collector = Collector::new(rate, offset, reach);
        std::thread::Builder::new()
            .name("sdr-examine".into())
            .spawn(move || run(&inbox, collector, middle, &report))
            .expect("thread");
        Some(Self { samples })
    }

    /// False when no more samples are needed.
    pub fn give(&mut self, samples: &[Complex32]) -> bool {
        !matches!(
            self.samples.try_send(samples.to_vec()),
            Err(TrySendError::Disconnected(_))
        )
    }
}

fn run(inbox: &Receiver<Vec<Complex32>>, mut collector: Collector, middle: f64, report: &Report) {
    for _ in 0..TRIES {
        // What came while the last samples were examined can have gaps.
        while inbox.try_recv().is_ok() {}
        loop {
            match inbox.recv() {
                Ok(samples) if collector.push(&samples) => break,
                Ok(_) => {}
                Err(_) => return report.write(Progress::Interrupted),
            }
        }
        if let Some(finding) = collector.identify(middle) {
            return report.write(Progress::Found(Examined {
                frequency: middle + finding.offset as f64,
                carrier: middle + finding.carrier as f64,
                finding,
            }));
        }
        report.write(Progress::Listening(true));
    }
    report.write(Progress::Nothing);
}
