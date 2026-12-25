// SPDX-License-Identifier: MPL-2.0

//! The Scan screen: goes through a band or the memories, shows all of the band in one waterfall, lists what is on the
//! air, and stops to listen if that is wanted.
//!
//! What to look at next is decided by [`Scanner`] in the engine. This file moves the radio for it and draws. The scan
//! uses the receiver of its radio that has sound, and goes on while another screen is open.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Bounds, Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollEvent, ScrollSource, SharedString, Stateful, TouchPhase, canvas, div,
    fill, point, prelude::*, px, rgb, size,
};
use perfect_sdr_engine::scan::{Hit, Order, Plan, Rules, Scanner, Stop};
use perfect_sdr_engine::{Connection, SpectrumFrame};
use serde_json::{Value, json};

use crate::borders::{Border, Part};
use crate::panels::GROUPS;
use crate::ribbon::{Action::*, Entry};
use crate::sample;
use crate::scope::{Aim, GUTTER, LEVELS, Look, Scope};
use crate::screen::mhz;
use crate::search::Kind;
use crate::station::*;
use crate::stay::Stay;
use crate::theme::*;
use crate::windows::Module;

pub const FROM: &str = "Scan from, MHz";
pub const TO: &str = "Scan to, MHz";
pub const SKIPPED: &str = "Scan leaves out, MHz";
pub const WHERE: &str = "Scan";
pub const GROUP: &str = "Memories to scan";
pub const STEP: &str = "Scan step";
pub const MODE: &str = "Scan mode";
pub const HEARD: &str = "When something is heard";
pub const WAIT: &str = "Wait for an answer";
pub const CARE: &str = "Scan speed";

const PLACES: [&str; 2] = ["Band", "Memories"];
const STEPS: [(&str, f64); 12] = [
    ("0.5 kHz", 500.0),
    ("1 kHz", 1e3),
    ("5 kHz", 5e3),
    ("6.25 kHz", 6.25e3),
    // Channels of aircraft are a third of 25 kHz apart.
    ("8.33 kHz", 25e3 / 3.0),
    ("9 kHz", 9e3),
    ("10 kHz", 10e3),
    ("12.5 kHz", 12.5e3),
    ("25 kHz", 25e3),
    ("50 kHz", 50e3),
    ("100 kHz", 100e3),
    ("200 kHz", 200e3),
];
const WAITS: [(&str, u64); 4] = [("1 s", 1), ("2 s", 2), ("5 s", 5), ("10 s", 10)];
/// Spectra to leave out and to average after every move.
const CARES: [(&str, usize, usize); 3] = [("Fast", 0, 1), ("Normal", 0, 3), ("Thorough", 5, 8)];
const STOPS: [(&str, Stop); 5] = [
    ("Only list it", Stop::Never),
    ("Listen", Stop::WhileHeard),
    ("Listen 5 s", Stop::AtMost(Duration::from_secs(5))),
    ("Listen 15 s", Stop::AtMost(Duration::from_secs(15))),
    ("Stay there", Stop::Stay),
];

/// A band with the usual distance and mode of its channels. From and to in MHz.
pub struct Preset {
    pub name: &'static str,
    pub from: f64,
    pub to: f64,
    pub step: &'static str,
    pub mode: Mode,
}

const fn preset(name: &'static str, from: f64, to: f64, step: &'static str, mode: Mode) -> Preset {
    Preset {
        name,
        from,
        to,
        step,
        mode,
    }
}

pub const PRESETS: [Preset; 12] = [
    preset("2 m", 144.0, 146.0, "12.5 kHz", Mode::Nfm),
    preset("70 cm", 430.0, 440.0, "12.5 kHz", Mode::Nfm),
    preset("23 cm", 1240.0, 1300.0, "25 kHz", Mode::Nfm),
    preset("10 m", 28.0, 29.7, "1 kHz", Mode::Usb),
    preset("20 m", 14.0, 14.35, "1 kHz", Mode::Usb),
    preset("40 m", 7.0, 7.2, "1 kHz", Mode::Lsb),
    preset("FM", 87.5, 108.0, "100 kHz", Mode::Wfm),
    preset("Air", 118.0, 137.0, "8.33 kHz", Mode::Am),
    preset("Marine", 156.0, 162.05, "25 kHz", Mode::Nfm),
    preset("Weather", 137.0, 138.0, "5 kHz", Mode::Nfm),
    preset("PMR446", 446.00625, 446.19375, "12.5 kHz", Mode::Nfm),
    preset("CB", 26.965, 27.405, "10 kHz", Mode::Nfm),
];

/// Rows of the waterfall for each time the band was gone through, and how many of them fit into the memory of the scope.
const ROWS: usize = 3;
const KEPT: usize = 512;
/// Signals in the list.
const MOST: usize = 500;
/// A signal that was missing for so many seconds counts as a new one.
const GAP: f64 = 4.0;

pub const HELP: &[(&str, &str)] = &[
    (
        "Scan tab",
        "Goes through more frequencies than the radio receives at once, by itself. It lists what is on the air and stops to listen if you want.",
    ),
    (
        "Scan",
        "Band goes through every channel between two frequencies. Memories only looks at your saved frequencies.",
    ),
    (
        "Bands to scan",
        "Fills in the edges, the distance of the channels and the mode of a band.",
    ),
    (
        "Start scan",
        "Moves the radio through the band. It has no sound while it searches. Tuning by hand ends the scan. If you stop it on a signal the receiver stays there, else it goes back to where it was.",
    ),
    (
        "Go on",
        "Leaves the signal you hear and searches on. It can be found again in the next round.",
    ),
    (
        "Skip",
        "Leaves the signal you hear and never stops there again. Skipped frequencies stay skipped until you take them back in the list.",
    ),
    (
        "Clear list",
        "Empties the list. Skipped frequencies stay skipped.",
    ),
    (
        "Scan step",
        "The distance between two channels, counted from the first frequency. 12.5 suits most FM channels, 8.33 aircraft in Europe, 100 broadcast.",
    ),
    (
        "Scan mode",
        "How the signals of this band are turned into sound.",
    ),
    (
        "Threshold",
        "How far a signal has to stand out from the noise. Lower finds weaker signals, but also disturbances.",
    ),
    (
        "When something is heard",
        "A new band is first gone through once without a stop. Then Listen stays as long as the signal is there. With a time limit a signal that never ends does not hold the scan. Only list it never stops.",
    ),
    (
        "Wait for an answer",
        "How long to stay on the frequency after a signal has ended, so that you hear the answer.",
    ),
    (
        "Scan speed",
        "Fast looks only for a moment at each part of the band. Thorough finds weaker signals and is right for a radio on a slow network, which would otherwise show signals in the wrong place.",
    ),
    (
        "Whole band",
        "All of the band in one picture, put together from many moves of the radio. One line of the waterfall is one round. Click to listen there, turn the wheel to zoom, drag to move.",
    ),
    (
        "Found signals",
        "Everything that was heard, with the time and how often. Press a line to listen to it, which ends the scan.",
    ),
];

/// What can be chosen for an option of this screen.
pub fn entries(name: &str) -> Vec<&'static str> {
    match name {
        WHERE => PLACES.to_vec(),
        GROUP => GROUPS.to_vec(),
        STEP => STEPS.map(|s| s.0).to_vec(),
        MODE => Mode::ALL.map(Mode::label).to_vec(),
        HEARD => STOPS.map(|s| s.0).to_vec(),
        WAIT => WAITS.map(|w| w.0).to_vec(),
        CARE => CARES.map(|c| c.0).to_vec(),
        _ => Vec::new(),
    }
}

/// A signal in the list.
pub struct Found {
    pub frequency: f64,
    pub mode: Mode,
    /// Highest level above the noise, and the latest one, in dB.
    pub highest: f32,
    pub above: f32,
    /// Seconds since 1970.
    pub first: f64,
    pub last: f64,
    pub times: u32,
}

/// The scan that is running.
struct Run {
    /// As it was asked for, to notice changes. The scanner sorts its channels.
    plan: Plan,
    scanner: Scanner,
    device: usize,
    /// Where a made-up radio was sent.
    place: f64,
    mode: Mode,
    /// The receiver as it was, and how many there were.
    before: Stay,
    receivers: usize,
}

pub struct Scan {
    run: Option<Run>,
    /// Spectra for the scanner that were not looked at yet.
    frames: Vec<SpectrumFrame>,
    pub found: Vec<Found>,
    scope: Rc<RefCell<Scope>>,
    /// The band in the panorama, and the part of it that is shown: middle and width.
    band: Option<(f64, f64)>,
    view: (f64, f64),
    /// When the lines of the waterfall were made, the newest first.
    times: VecDeque<f64>,
    /// Where the picture was taken with the mouse, and its middle at that time.
    grabbed: Option<(Point<Pixels>, f64)>,
}

impl Scan {
    pub fn new() -> Self {
        Self {
            run: None,
            frames: Vec::new(),
            found: Vec::new(),
            scope: Rc::new(RefCell::new(Scope::new())),
            band: None,
            view: (0.0, 1.0),
            times: VecDeque::new(),
            grabbed: None,
        }
    }

    /// Takes the spectra the scanner needs, and returns those that are to be shown for the radio.
    pub fn share(
        &mut self,
        device: usize,
        searching: bool,
        frames: Vec<SpectrumFrame>,
    ) -> Vec<SpectrumFrame> {
        match &self.run {
            Some(run) if run.device == device => {
                if searching {
                    self.frames.extend(frames);
                    return Vec::new();
                }
                self.frames.extend(frames.iter().cloned());
                frames
            }
            _ => frames,
        }
    }

    /// How this receiver was before the scan that has it now.
    pub fn borrowed(&self, rx: &Receiver) -> Option<&Stay> {
        let before = &self.run.as_ref()?.before;
        (before.receiver == rx.id).then_some(before)
    }

    /// Whether the radio is on a signal that is missing at the moment, where only noise could be heard.
    pub fn is_quiet(&self, device: usize) -> bool {
        self.run.as_ref().is_some_and(|run| {
            // Voices on a narrow band have breaks of their own.
            run.device == device
                && !matches!(run.mode, Mode::Usb | Mode::Lsb | Mode::Cw)
                && run.scanner.is_silent(Instant::now())
        })
    }

    fn note(&mut self, hit: Hit, mode: Mode, time: f64) {
        let near = mode.width() * 400.0;
        let place = self
            .found
            .iter()
            .position(|f| (f.frequency - hit.frequency).abs() < near.max(1.0));
        match place.map(|i| &mut self.found[i]) {
            Some(old) => {
                old.times += u32::from(time - old.last > GAP);
                // A wide station can look a little different every time.
                if hit.above > old.highest {
                    (old.highest, old.frequency) = (hit.above, hit.frequency);
                }
                (old.above, old.last, old.mode) = (hit.above, time, mode);
            }
            None => {
                if self.found.len() >= MOST {
                    let oldest =
                        |a: &usize, b: &usize| self.found[*a].last.total_cmp(&self.found[*b].last);
                    if let Some(oldest) = (0..self.found.len()).min_by(oldest) {
                        self.found.remove(oldest);
                    }
                }
                self.found.push(Found {
                    frequency: hit.frequency,
                    mode,
                    highest: hit.above,
                    above: hit.above,
                    first: time,
                    last: time,
                    times: 1,
                });
            }
        }
        self.found
            .sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
    }

    /// Brings the picture of the whole band up to date.
    fn draw_panorama(&mut self, round: bool, time: f64) {
        let Some(run) = &self.run else { return };
        let Some(p) = run.scanner.panorama() else {
            return;
        };
        let (center, span) = ((p.from + p.to) / 2.0, p.to - p.from);
        if self.band != Some((center, span)) {
            self.band = Some((center, span));
            self.view = (center, span);
            self.scope = Rc::new(RefCell::new(Scope::new()));
            self.times.clear();
        }
        // What was not received yet has no level.
        if run.scanner.rounds().0 == 0 {
            return;
        }
        let frame = SpectrumFrame {
            center,
            sample_rate: span as u32,
            levels: p.levels.clone(),
        };
        let rows = if round { ROWS } else { 0 };
        self.scope.borrow_mut().push_rows(frame, rows);
        if round {
            self.times.push_front(time);
            self.times.truncate(KEPT);
        }
    }

    /// Changes the shown part of the band, which stays inside of it.
    fn look_at(&mut self, center: f64, span: f64) {
        let Some((middle, whole)) = self.band else {
            return;
        };
        let span = span.clamp((whole / 200.0).max(20e3).min(whole), whole);
        let room = (whole - span) / 2.0;
        self.view = (center.clamp(middle - room, middle + room), span);
    }

    /// Makes the part around a frequency wider or narrower.
    /// Two fingers on the panorama. What is between them stays there.
    pub fn pinch(&mut self, place: Point<Pixels>, factor: f64) {
        let (center, span) = self.view;
        let at = self.scope.borrow().frequency_at(place, center, span);
        if let Some((hz, _)) = at {
            self.zoom(1.0 / factor, Some(hz));
        }
    }

    fn zoom(&mut self, factor: f64, around: Option<f64>) {
        let (center, span) = self.view;
        let around = around.unwrap_or(center);
        let whole = self.band.map_or(span, |b| b.1);
        let new = (span * factor).min(whole);
        // What is under the mouse stays there.
        self.look_at(around + (center - around) * new / span, new);
    }
}

fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    text.parse().ok().filter(|n: &f64| n.is_finite())
}

/// The frequencies in a text, in Hz.
pub fn frequencies(text: &str) -> Vec<f64> {
    text.split_whitespace()
        .filter_map(number)
        .map(|mhz| (mhz * 1e6).round())
        .collect()
}

fn age(seconds: f64) -> String {
    match seconds {
        s if s < 100.0 => format!("{s:.0} s"),
        s if s < 6000.0 => format!("{:.0} min", s / 60.0),
        s => format!("{:.1} h", s / 3600.0),
    }
}

/// The edges of a band, as short as possible.
pub fn edges(from: f64, to: f64) -> String {
    let short = |hz: f64| {
        let text = format!("{:.5}", hz / 1e6);
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    format!("{} to {} MHz", short(from), short(to))
}

impl Station {
    /// Adds the controls of this screen as they are at the first start.
    pub fn prepare_scan(&mut self) {
        let texts = [(FROM, "144"), (TO, "146"), (SKIPPED, "")];
        self.texts
            .extend(texts.map(|(name, text)| (name, text.to_string())));
        self.options.extend([
            (WHERE, "Band"),
            (GROUP, "All"),
            (STEP, "12.5 kHz"),
            (MODE, "NFM"),
            (HEARD, "Listen 5 s"),
            (WAIT, "2 s"),
            (CARE, "Normal"),
        ]);
        self.set_value(Slider::Threshold, 25.0);
    }

    pub fn is_scanning(&self) -> bool {
        self.scan.run.is_some()
    }

    pub fn scans_memories(&self) -> bool {
        self.option(WHERE) == "Memories"
    }

    /// The signal has to be this far above the noise, in dB.
    pub fn threshold(&self) -> f32 {
        (self.value(Slider::Threshold) * 0.4).max(4.0)
    }

    fn scan_mode(&self) -> Mode {
        let mode = self.option(MODE);
        Mode::ALL
            .into_iter()
            .find(|m| m.label() == mode)
            .unwrap_or(Mode::Nfm)
    }

    /// What the controls say, for the scanner. `None` as limits if the radio is not known yet.
    fn scan_plan(&self, limits: Option<(f64, f64)>) -> Result<Plan, String> {
        let (lowest, highest) = limits.unwrap_or((0.0, f64::MAX));
        if self.scans_memories() {
            let group = self.option(GROUP);
            let channels: Vec<(f64, f64)> = self
                .memories
                .iter()
                .filter(|m| group == "All" || m.group == group)
                .filter(|m| (lowest..=highest).contains(&m.frequency))
                .map(|m| (m.frequency, m.mode.width() * 1e3))
                .collect();
            return match channels.is_empty() {
                true => Err("There are no memories that this radio can receive".into()),
                false => Ok(Plan::Channels(channels)),
            };
        }
        let edge = |name: &str| {
            let hz = number(self.text(name)).map(|mhz| (mhz * 1e6).round());
            hz.ok_or(format!("{name}: this is not a frequency"))
        };
        let (from, to) = (edge(FROM)?, edge(TO)?);
        if from < lowest || to > highest {
            return Err(format!("This radio receives {}", edges(lowest, highest)));
        }
        let step = self.option(STEP);
        let step = STEPS.iter().find(|s| s.0 == step).map_or(12.5e3, |s| s.1);
        if to - from < step {
            return Err("The end of the band has to be above its beginning".into());
        }
        Ok(Plan::Range {
            from,
            to,
            step,
            width: self.scan_mode().width() * 1e3,
        })
    }

    fn scan_rules(&self) -> Rules {
        let (heard, wait, care) = (self.option(HEARD), self.option(WAIT), self.option(CARE));
        let care = CARES.iter().find(|c| c.0 == care).unwrap_or(&CARES[1]);
        Rules {
            threshold: self.threshold(),
            stop: STOPS
                .iter()
                .find(|s| s.0 == heard)
                .map_or(Stop::WhileHeard, |s| s.1),
            wait: Duration::from_secs(WAITS.iter().find(|w| w.0 == wait).map_or(2, |w| w.1)),
            ignore: care.1,
            average: care.2,
            skipped: frequencies(self.text(SKIPPED)),
        }
    }

    /// Starts to scan with the radio of the selected receiver.
    pub fn start_scan(&mut self) -> Result<(), String> {
        self.stop_scan();
        self.begin_scan(None)
    }

    /// `before` is how the receiver was, if a scan has tuned it already.
    fn begin_scan(&mut self, before: Option<Stay>) -> Result<(), String> {
        let radio = self.current().ok_or("There is no radio to scan with")?;
        let device = radio.device;
        if !radio.running {
            return Err("The radio is stopped".into());
        }
        if radio.is_recording() {
            return Err("A recording cannot be scanned, only a radio".into());
        }
        if self.is_on("Frequency lock") || self.is_on("Center lock") {
            return Err("The frequency is locked, see Lock in the tab Home of Receive".into());
        }
        if self.is_recording(device) {
            return Err("This radio is being recorded".into());
        }
        let plan = self.scan_plan(radio.range())?;
        let scanner = Scanner::new(plan.clone(), self.scan_rules(), radio.rate())?;
        // The past would go on playing over what the scan finds.
        self.rewind(device, None);
        let radio = self.current().ok_or("There is no radio to scan with")?;
        let (place, index) = (radio.center, self.selected());
        self.play_selected();
        if let Some(radio) = self.radio_mut(device) {
            radio.left = None;
        }
        let rx = &self.receivers[index];
        let mode = rx.mode;
        let before = before
            .filter(|b| b.receiver == rx.id)
            .or_else(|| self.stay())
            .ok_or("There is no receiver")?;
        self.scan.run = Some(Run {
            plan,
            scanner,
            device,
            place,
            mode,
            before,
            receivers: self.receivers.len(),
        });
        self.scan.frames.clear();
        self.search(device, true);
        self.sync();
        Ok(())
    }

    /// Ends the scan. A signal that is listened to stays, else the receiver goes back to where it was.
    pub fn stop_scan(&mut self) {
        let Some(run) = self.scan.run.take() else {
            return;
        };
        let listening = run.scanner.listening().is_some();
        let before = run.before;
        if !listening && let Some(rx) = self.receivers.iter_mut().find(|r| r.id == before.receiver)
        {
            (rx.frequency, rx.mode, rx.width) = (before.frequency, before.mode, before.width);
        }
        self.scan.frames.clear();
        self.search(run.device, false);
        self.sync();
    }

    /// Whether the scan moves this radio.
    pub fn scans_with(&self, device: usize) -> bool {
        self.scan.run.as_ref().is_some_and(|r| r.device == device)
    }

    /// Ends the scan of this radio because it is tuned by hand.
    pub fn leave_scan(&mut self, device: usize) {
        if self.scans_with(device) {
            self.stop_scan();
        }
    }

    /// The same for something that only works while the radio stays on a frequency, which nobody would expect to end it.
    pub fn leave_scan_for(&mut self, device: usize, reason: &str) {
        if self.scans_with(device) {
            self.stop_scan();
            self.notice = Some((format!("The scan has ended, {reason}"), self.ticks));
        }
    }

    /// Notes that a radio jumps around, or that it stays on a frequency again.
    fn search(&mut self, device: usize, searching: bool) {
        let frequency = self.audible(device).map(|r| r.frequency);
        if let Some(radio) = self.radio_mut(device)
            && radio.searching != searching
        {
            radio.searching = searching;
            if let (false, Some(frequency)) = (searching, frequency) {
                radio.center = frequency;
                if let Source::Live { status, .. } = &mut radio.source {
                    // Not a real band, so that the next one counts as a new one.
                    status.settings.center = 0.0;
                }
            }
        }
    }

    /// Runs with every refresh.
    pub fn follow_scan(&mut self) {
        let Some(run) = &self.scan.run else { return };
        let device = run.device;
        let there = self.radio(device).is_some_and(|r| r.running);
        if !there || run.receivers != self.receivers.len() {
            return self.stop_scan();
        }
        // Changes count at once, but not while a frequency is typed.
        if self.editing.is_none() {
            let rules = self.scan_rules();
            let plan = self.scan_plan(self.radio(device).and_then(|r| r.range()));
            let run = self.scan.run.as_mut().expect("checked above");
            if *run.scanner.rules() != rules {
                run.scanner.set_rules(rules);
            }
            if plan.as_ref() != Ok(&run.plan) {
                let before = self.scan.run.as_ref().map(|r| r.before.clone());
                self.stop_scan();
                if let Err(e) = plan.map(|_| ()).and_then(|()| self.begin_scan(before)) {
                    self.say(e);
                }
                return;
            }
        }
        let mut frames = std::mem::take(&mut self.scan.frames);
        let place = self.scan.run.as_ref().map_or(0.0, |r| r.place);
        if let Some(radio) = self.radio_mut(device)
            && let Source::Sample { step } = &mut radio.source
        {
            // A made-up radio is there at once.
            let center = radio.searching.then_some(place);
            *step += u64::from(radio.searching);
            frames.push(sample::frame(center.unwrap_or(radio.center), *step));
        }
        let quiet = self.scan.is_quiet(device);
        let time = now();
        let run = self.scan.run.as_mut().expect("checked above");
        let was_listening = run.scanner.listening();
        let progress = run.scanner.update(Instant::now(), &frames);
        if progress.moved || progress.round {
            self.scan.draw_panorama(progress.round, time);
        }
        for hit in &progress.hits {
            let mode = self.mode_at(hit.frequency);
            self.scan.note(*hit, mode, time);
        }
        let run = self.scan.run.as_ref().expect("checked above");
        if let Some((hit, _)) = run.scanner.listening()
            && !run.scanner.is_silent(Instant::now())
        {
            let mode = self.mode_at(hit.frequency);
            self.scan.note(hit, mode, time);
        }
        match progress.order {
            Some(Order::Center(hz)) => {
                if was_listening.is_some() {
                    self.search(device, true);
                    self.sync();
                }
                if let Some(run) = &mut self.scan.run {
                    run.place = hz;
                }
                if let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source) {
                    engine.set_center(hz);
                }
            }
            Some(Order::Listen(hit)) => self.listen_to(device, hit.frequency),
            None if quiet != self.scan.is_quiet(device) => self.sync(),
            None => {}
        }
    }

    /// The mode for a signal: that of the memory it belongs to, or the chosen one.
    fn mode_at(&self, frequency: f64) -> Mode {
        let same = |m: &&crate::records::Memory| (m.frequency - frequency).abs() < 1.0;
        match self.memories.iter().find(same) {
            Some(memory) if self.scans_memories() => memory.mode,
            _ => self.scan_mode(),
        }
    }

    fn listen_to(&mut self, device: usize, frequency: f64) {
        let mode = self.mode_at(frequency);
        let id = self.audible(device).map(|r| r.id);
        let Some(rx) = self.receivers.iter_mut().find(|r| Some(r.id) == id) else {
            return;
        };
        rx.frequency = frequency;
        // A width that was chosen by hand stays.
        if rx.mode != mode {
            rx.mode = mode;
            rx.width = mode.width();
        }
        if let Some(run) = &mut self.scan.run {
            run.mode = mode;
        }
        self.search(device, false);
        self.sync();
    }

    pub fn toggle_scan(&mut self) {
        if self.is_scanning() {
            self.stop_scan();
        } else if let Err(e) = self.start_scan() {
            self.say(e);
        }
    }

    /// Leaves the signal that is listened to.
    pub fn scan_on(&mut self) {
        match &mut self.scan.run {
            Some(run) if run.scanner.listening().is_some() => run.scanner.go_on(),
            _ => self.say("The scan is not on a signal"),
        }
    }

    /// Never stops at this frequency again, or does again.
    pub fn skip(&mut self, frequency: f64, skipped: bool) {
        let mut all = frequencies(self.text(SKIPPED));
        let near = self.scan_mode().width() * 400.0;
        all.retain(|f| (f - frequency).abs() >= near.max(1.0));
        if skipped {
            all.push(frequency);
            all.sort_by(f64::total_cmp);
        }
        let texts: Vec<String> = all.iter().map(|f| (f / 1e6).to_string()).collect();
        self.texts.insert(SKIPPED, texts.join(" "));
        self.unsaved = true;
    }

    pub fn is_skipped(&self, frequency: f64) -> bool {
        let near = (self.scan_mode().width() * 400.0).max(1.0);
        let skipped = frequencies(self.text(SKIPPED));
        skipped.iter().any(|f| (f - frequency).abs() < near)
    }

    pub fn skip_this(&mut self) {
        let run = self.scan.run.as_ref();
        match run.and_then(|r| r.scanner.listening()) {
            Some((hit, _)) => self.skip(hit.frequency, true),
            None => self.say("The scan is not on a signal"),
        }
    }

    pub fn scan_preset(&mut self, preset: &'static Preset) {
        self.texts.insert(FROM, preset.from.to_string());
        self.texts.insert(TO, preset.to.to_string());
        self.options.extend([
            (WHERE, "Band"),
            (STEP, preset.step),
            (MODE, preset.mode.label()),
        ]);
        self.unsaved = true;
    }

    pub fn is_preset(&self, preset: &Preset) -> bool {
        !self.scans_memories()
            && number(self.text(FROM)) == Some(preset.from)
            && number(self.text(TO)) == Some(preset.to)
    }

    /// In a few words what the scan does right now.
    pub fn scan_words(&self) -> String {
        let Some(run) = &self.scan.run else {
            return "Not running".into();
        };
        let radio = self.radio(run.device).map(|r| &r.source);
        if let Some(Source::Live { status, .. }) = radio {
            if status.connection != Connection::Connected {
                return "Waiting for the radio".into();
            }
            if status.delivery < 0.9 {
                return format!(
                    "The network is too slow, only {:.0} % arrives: places can be wrong",
                    status.delivery * 100.0
                );
            }
        }
        if let Some((hit, _)) = run.scanner.listening() {
            let now = Instant::now();
            return match run.scanner.is_silent(now) {
                true => format!("Waiting for an answer on {} MHz", mhz(hit.frequency)),
                false => format!("Listening to {} MHz", mhz(hit.frequency)),
            };
        }
        match (run.scanner.rounds(), run.scanner.plan()) {
            ((0, _), Plan::Range { from, to, .. }) => {
                let part = (run.scanner.position() - from) / (to - from);
                format!("First round, {:.0} %", part.clamp(0.0, 1.0) * 100.0)
            }
            ((_, Some(time)), _) => format!("Searching, {:.1} s a round", time.as_secs_f64()),
            _ => "Searching".into(),
        }
    }

    // What is on the screen

    pub fn scan_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let run: Entry = match self.is_scanning() {
            true => ("Stop scan", "stop", "Start scan", Do(Self::toggle_scan)),
            false => ("Start scan", "play", "Start scan", Do(Self::toggle_scan)),
        };
        let presets: Vec<_> = PRESETS
            .iter()
            .map(|p| {
                let top = div()
                    .font_weight(MEDIUM)
                    .text_size(px(15.0))
                    .line_height(px(21.0))
                    .child(p.name)
                    .into_any_element();
                let below = format!("{:.0} to {:.0}", p.from.floor(), p.to.ceil());
                self.large(p.name, top, below, self.is_preset(p))
                    .on_click(self.does(
                        cx,
                        format!("Band to scan: {}", p.name),
                        "Bands to scan",
                        Kind::Do,
                        move |s| s.scan_preset(p),
                    ))
            })
            .collect();
        vec![
            self.pictures(
                "Scan",
                vec![
                    run,
                    ("Go on", "fwd", "Go on", Do(Self::scan_on)),
                    ("Skip", "cross", "Skip", Do(Self::skip_this)),
                    (
                        "Clear list",
                        "trash",
                        "Clear list",
                        Do(|s| s.scan.found.clear()),
                    ),
                ],
                cx,
            ),
            self.group(
                "Bands to scan",
                row().items_stretch().gap(px(2.0)).children(presets),
                cx,
            ),
        ]
    }

    pub fn scan_screen(&self, cx: &mut Context<Self>) -> Div {
        let (panorama, list) = (!self.is_out(Module::Panorama), !self.is_out(Module::Found));
        let above = match (self.scans_memories(), panorama) {
            // There is no band to show, but the radio on each of the frequencies.
            (true, _) => self.panes(cx),
            (_, true) => self.panorama(cx),
            _ => self.away(vec![Module::Panorama], cx),
        };
        row()
            .items_stretch()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(!self.is_out(Module::ScanControls), |d| {
                d.child(
                    self.scan_controls(cx)
                        .w(px(self.extent(Part::ScanControls))),
                )
                .child(self.border(Border::Part(Part::ScanControls), cx))
            })
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(above.min_h_0())
                    .when(list, |d| {
                        d.child(self.border(Border::Part(Part::Found), cx)).child(
                            self.found_table(cx)
                                .flex_none()
                                .h(px(self.extent(Part::Found))),
                        )
                    }),
            )
    }

    /// Buttons for an option, with its name above them.
    fn scan_choice(&self, name: &'static str, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(name);
        let buttons = entries(name).into_iter().map(|o| {
            button(o, o, chosen == o).on_click(Self::act(cx, move |s| s.set_option(name, o)))
        });
        // Buttons in different groups can have the same name.
        let buttons = row()
            .id(name)
            .flex_wrap()
            .gap(px(4.0))
            .children(buttons.collect::<Vec<_>>());
        column()
            .flex_none()
            .gap(px(5.0))
            .child(self.title(name, name, cx))
            .child(buttons)
    }

    pub fn scan_controls(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let memories = self.scans_memories();
        let edge = |label: &'static str, name: &'static str, cx: &mut Context<Self>| {
            column()
                .flex_1()
                .min_w_0()
                .gap(px(3.0))
                .child(dim(label))
                .child(self.field(name, "MHz", cx))
        };
        let limits = (!memories).then(|| {
            row()
                .flex_none()
                .gap(px(8.0))
                .child(edge("From, MHz", FROM, cx))
                .child(edge("To, MHz", TO, cx))
        });
        let mut parts = vec![self.scan_choice(WHERE, cx)];
        if memories {
            parts.push(self.scan_choice(GROUP, cx));
        } else {
            parts.extend(limits);
            parts.push(self.scan_choice(STEP, cx));
            parts.push(self.scan_choice(MODE, cx));
        }
        parts.push(self.slider_row(
            "Threshold",
            Slider::Threshold,
            format!("{:.0} dB", self.threshold()),
            cx,
        ));
        parts.extend([HEARD, WAIT, CARE].map(|name| self.scan_choice(name, cx)));
        self.scrolls(
            "scan controls",
            column()
                .id("scan controls")
                .flex_none()
                .bg(rgb(hue().panel))
                .overflow_y_scroll()
                .px(px(12.0))
                .py(px(10.0))
                .gap(px(12.0))
                .child(
                    row()
                        .flex_none()
                        .justify_between()
                        .child(dim("Changes count at once"))
                        .children(self.out_button(Module::ScanControls, cx)),
                )
                .children(parts),
            cx,
        )
    }

    /// The whole band as one spectrum and waterfall.
    pub fn panorama(&self, cx: &mut Context<Self>) -> Div {
        let scan = &self.scan;
        let bare = self.inside.is_some_and(|i| i.bare);
        let run = scan.run.as_ref();
        let device = run.map(|r| r.device).or(self.current().map(|r| r.device));
        let radio = device.and_then(|d| self.radio(d));
        let color = radio.map_or(hue().text_soft, |r| r.color());
        let head = row()
            .flex_none()
            .h(px(if tablet() { 48.0 } else { 26.0 }))
            .pl(px(if tablet() { 14.0 } else { 8.0 }))
            .pr(px(2.0))
            .gap(px(8.0))
            .bg(rgb(hue().header))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(square(color, 10.0))
            .child(self.title("Whole band", "Whole band", cx))
            // The scan stays with its radio when another receiver is selected.
            .children(
                radio
                    .filter(|_| self.radios.len() > 1)
                    .map(|r| div().flex_none().child(r.name())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(hue().text_soft))
                    .child(self.scan_words()),
            )
            .when(scan.band.is_some(), |d| {
                let (center, span) = scan.view;
                d.child(
                    flat("wider", "\u{2212}").on_click(Self::act(cx, |s| s.scan.zoom(2.0, None))),
                )
                .child(edges(center - span / 2.0, center + span / 2.0))
                .child(flat("narrower", "+").on_click(Self::act(cx, |s| s.scan.zoom(0.5, None))))
            })
            .children(self.out_button(Module::Panorama, cx));
        let area = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(hue().panel))
            .when(!bare, |d| d.child(head));
        if scan.times.is_empty() {
            let text = match run {
                Some(_) => self.scan_words(),
                None => {
                    "Choose a band and press Start. The radio goes through it part by part.".into()
                }
            };
            return area.child(
                column()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(10.0))
                    .px(px(12.0))
                    .child(dim(text))
                    .when(run.is_none(), |d| {
                        d.child(
                            button("start", "Start", false)
                                .on_click(Self::act(cx, Self::toggle_scan)),
                        )
                    }),
            );
        }
        let (center, span) = scan.view;
        let time = now();
        // A label about every 45 pixels.
        let mut ages: Vec<(f32, String)> = Vec::new();
        for (i, then) in scan.times.iter().enumerate().skip(1) {
            let y = (i * ROWS) as f32;
            if ages.last().map_or(0.0, |a| a.0) + 45.0 <= y {
                ages.push((y, age(time - then)));
            }
        }
        let names = self.config.names.then(|| {
            let shown = |m: &&crate::records::Memory| (m.frequency - center).abs() < span / 2.0;
            let memories = self.memories.iter().filter(shown);
            memories
                .map(|m| (m.frequency, SharedString::from(m.name.clone())))
                .collect()
        });
        let searching = run.filter(|r| r.scanner.listening().is_none());
        let look = Look {
            center,
            span,
            color,
            palette: self.config.palette,
            floor: self.value(Slider::Floor),
            contrast: self.value(Slider::Contrast),
            peak_hold: self.config.peak_hold,
            transmitting: false,
            // While the radio moves around, the receiver is nowhere.
            marks: match (device, searching) {
                (Some(device), None) => self.marks(device),
                _ => Vec::new(),
            },
            aim: self.aim_in_panorama(),
            names: names.unwrap_or_default(),
            unit: "dB",
            band_plan: self.is_on("Band plan"),
            level_scale: self.is_on("Level scale"),
            range: match self.option("Level range") {
                "60 dB" => 60.0,
                "120 dB" => 120.0,
                _ => 90.0,
            },
            part: self.part(),
            style: self.signal_style(),
            persistence: false,
            relief: false,
            // Every part is an average already.
            follow: (1.0, 1.0),
            ages: Some(ages),
            air: None,
        };
        // Up to where the present round has come.
        let position = searching.map(|r| (r.scanner.position() - center) / span + 0.5);
        let scope = scan.scope.clone();
        let hovered = scan.scope.clone();
        let picture = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, cx| {
                let levels = if look.level_scale { LEVELS } else { 0.0 };
                let high = bounds.size.height * look.part;
                scope.borrow_mut().paint(bounds, &look, window, cx);
                if let Some(x) = position.filter(|x| (0.0..=1.0).contains(x)) {
                    let width = bounds.size.width - px(GUTTER + levels);
                    let line = Bounds {
                        origin: point(
                            bounds.origin.x + px(GUTTER) + width * x as f32,
                            bounds.origin.y,
                        ),
                        size: size(px(1.0), high),
                    };
                    window.paint_quad(fill(line, rgb(hue().accent)));
                }
            },
        );
        let at = |s: &Self, position: Point<Pixels>| {
            let (center, span) = s.scan.view;
            let hz = s.scan.scope.borrow().frequency_at(position, center, span);
            hz.map(|h| h.0)
        };
        let spectrum = div()
            .id("panorama")
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .cursor(CursorStyle::Crosshair)
            .child(picture.size_full())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.scan.grabbed = Some((event.position, this.scan.view.0));
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.scan.scope.borrow_mut().pointer = Some(event.position);
                if event.pressed_button != Some(MouseButton::Left) {
                    this.scan.grabbed = None;
                }
                if let Some((from, center)) = this.scan.grabbed {
                    let (_, span) = this.scan.view;
                    let width = f32::from(this.scan.scope.borrow().bounds.size.width).max(1.0);
                    let moved = f32::from(event.position.x - from.x);
                    if moved.abs() > 4.0 {
                        this.scan
                            .look_at(center - (moved / width) as f64 * span, span);
                    }
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                    let taken = this.scan.grabbed.take();
                    let still =
                        |from: Point<Pixels>| f32::from(event.position.x - from.x).abs() <= 4.0;
                    if taken.is_some_and(|t| still(t.0))
                        && let Some(hz) = at(this, event.position)
                    {
                        this.pick(hz);
                    }
                    cx.notify();
                }),
            )
            .on_hover(move |inside, window, _| {
                if !inside {
                    hovered.borrow_mut().pointer = None;
                    window.refresh();
                }
            })
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                if event.source == ScrollSource::Touch {
                    this.pinched &= event.touch_phase != TouchPhase::Started;
                    if this.pinched {
                        return;
                    }
                    let (center, span) = this.scan.view;
                    let hz_per_pixel = this.scan.scope.borrow().hz_per_pixel(span);
                    let moved = f32::from(event.delta.pixel_delta(px(18.0)).x);
                    this.scan
                        .look_at(center - f64::from(moved) * hz_per_pixel, span);
                    cx.notify();
                    return;
                }
                let steps = this.scroll_steps(&event.delta);
                if steps != 0.0 {
                    let around = at(this, event.position);
                    this.scan.zoom(0.8f64.powf(steps), around);
                    cx.notify();
                }
            }));
        area.child(spectrum)
    }

    /// The channel at this place of the panorama.
    fn channel_near(&self, hz: f64) -> f64 {
        let step = self.option(STEP);
        let step = STEPS.iter().find(|s| s.0 == step).map_or(12.5e3, |s| s.1);
        let first = number(self.text(FROM)).map_or(0.0, |mhz| mhz * 1e6);
        let near = self.scan_mode().width() * 500.0;
        let found = self.scan.found.iter().map(|f| f.frequency);
        // A signal beside the pointer is what was meant.
        let signal = found
            .filter(|f| (f - hz).abs() < near.max(self.scan.view.1 / 200.0))
            .min_by(|a, b| (a - hz).abs().total_cmp(&(b - hz).abs()));
        let channel = first + ((hz - first) / step).round() * step;
        signal.unwrap_or(channel).round()
    }

    /// Listens to the channel at this place of the panorama.
    fn pick(&mut self, hz: f64) {
        self.hear(self.channel_near(hz));
    }

    /// What a click on the panorama would listen to.
    fn aim_in_panorama(&self) -> Option<Aim> {
        let (scope, (center, span)) = (self.scan.scope.borrow(), self.scan.view);
        let position = scope.pointer.filter(|_| self.scan.grabbed.is_none())?;
        let frequency = self.channel_near(scope.frequency_at(position, center, span)?.0);
        let mode = self.mode_at(frequency);
        Some(Aim {
            frequency,
            edges: edges_of(mode, mode.width()),
        })
    }

    /// Ends the scan and tunes its radio to a frequency.
    pub fn hear(&mut self, frequency: f64) {
        let device = self.scan.run.as_ref().map(|r| r.device);
        self.stop_scan();
        let Some(device) = device.or(self.current().map(|r| r.device)) else {
            return self.say("There is no radio");
        };
        let mode = self.mode_at(frequency);
        self.tune_radio(device, frequency);
        if self
            .receiver()
            .is_some_and(|r| r.device == device && r.frequency == frequency && r.mode != mode)
        {
            self.set_mode(mode);
        }
    }

    pub fn found_table(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let time = now();
        let radio = self.scan.run.as_ref().and_then(|r| self.radio(r.device));
        let color = radio.or(self.current()).map_or(hue().text, |r| r.color());
        // Frequency, name, level, dB, last, first, times, buttons.
        let line = || {
            row()
                .w_full()
                .flex_none()
                .h(px(tap(27.0)))
                .px(px(10.0))
                .gap(px(12.0))
                .whitespace_nowrap()
        };
        let cell = |width: f32, text: String| div().flex_none().w(px(width)).child(text);
        let right =
            |width: f32, text: String| row().flex_none().w(px(width)).justify_end().child(text);
        let rows: Vec<_> = self
            .scan
            .found
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let hz = f.frequency;
                let skipped = self.is_skipped(hz);
                let now = time - f.last < 1.5;
                let memory = self
                    .memories
                    .iter()
                    .find(|m| (m.frequency - hz).abs() < f.mode.width() * 400.0);
                let known = memory.is_some();
                let name = memory.map_or(String::new(), |m| m.name.clone());
                let mode = f.mode;
                let small = |id: &'static str, label: &'static str, on: bool| {
                    button(id, label, on)
                        .h(px(tap(20.0)))
                        .min_w(px(24.0))
                        .px(px(6.0))
                        .text_size(px(small()))
                };
                let buttons = row()
                    .flex_none()
                    .w(px(118.0))
                    .justify_end()
                    .gap(px(4.0))
                    .when(!known, |d| {
                        d.child(
                            small("save", "Save", false).on_click(Self::act(cx, move |s| {
                                let saved = s.add_memory(None, hz, mode, "Other");
                                s.say(match saved {
                                    Ok(m) => format!("Saved as {}", m.name),
                                    Err(e) => e,
                                });
                            })),
                        )
                    })
                    .child(
                        small("skip", if skipped { "Skipped" } else { "Skip" }, skipped)
                            .on_click(Self::act(cx, move |s| s.skip(hz, !skipped))),
                    );
                let bar = if now {
                    ((f.above + 8.0) / 78.0).clamp(0.01, 1.0)
                } else {
                    0.0
                };
                line()
                    .id(("found", i))
                    .border_t_1()
                    .border_color(rgb(hue().line))
                    .cursor_pointer()
                    .when(!now || skipped, |d| d.text_color(rgb(hue().text_dim)))
                    .child(cell(76.0, mhz(hz)).font_weight(MEDIUM))
                    .child(cell(40.0, mode.label().into()))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .flex_none()
                            .w(px(120.0))
                            .when(phone(), |d| d.hidden())
                            .child(self.meter(
                                bar,
                                ((f.highest + 8.0) / 78.0).clamp(0.01, 1.0),
                                color,
                                9.0,
                            )),
                    )
                    .child(right(48.0, format!("{:.0} dB", f.highest)))
                    // On a phone what is on the air now is only brighter than the rest.
                    .when(!phone(), |d| {
                        let last = if now { "Now".into() } else { clock_at(f.last) };
                        d.child(right(72.0, last))
                            .child(right(72.0, clock_at(f.first)))
                            .child(right(44.0, f.times.to_string()))
                    })
                    .child(buttons)
                    .on_click(Self::act(cx, move |s| s.hear(hz)))
            })
            .collect();
        let empty = rows.is_empty();
        let head = line()
            .text_color(rgb(hue().text_dim))
            .child(
                self.label("Frequency", "Found signals", cx)
                    .flex_none()
                    .w(px(76.0)),
            )
            .child(cell(40.0, "Mode".into()))
            .child(div().flex_1().min_w_0().child("Name"))
            .when(!phone(), |d| d.child(cell(120.0, "Level".into())))
            .child(right(48.0, either("Level", "Highest").into()))
            .when(!phone(), |d| {
                d.child(right(72.0, "Last, UTC".into()))
                    .child(right(72.0, "First, UTC".into()))
                    .child(right(44.0, "Times".into()))
            })
            .child(
                row()
                    .flex_none()
                    .w(px(118.0))
                    .justify_end()
                    .children(self.out_button(Module::Found, cx)),
            );
        column()
            .id("found")
            .min_w_0()
            .bg(rgb(hue().panel))
            .child(head)
            .child(
                self.scrolls(
                    "found rows",
                    column()
                        .id("found rows")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(rows)
                        .when(empty, |d| {
                            let text = "Signals are listed here as soon as they are found.";
                            d.child(dim(text).px(px(10.0)).py(px(8.0)))
                        }),
                    cx,
                ),
            )
    }

    /// Everything about the scan, for other programs.
    pub fn scan_state(&self) -> Value {
        let run = self.scan.run.as_ref();
        let time = now();
        let found: Vec<Value> = self
            .scan
            .found
            .iter()
            .map(|f| {
                json!({
                    "frequency_hz": f.frequency.round(), "mode": f.mode.label(), "highest_above_noise_db": f.highest.round(),
                    "last_utc": clock_at(f.last), "seconds_ago": (time - f.last).round(), "first_utc": clock_at(f.first),
                    "times": f.times, "skipped": self.is_skipped(f.frequency),
                })
            })
            .collect();
        json!({
            "running": run.is_some(),
            "status": self.scan_words(),
            "radio": run.map(|r| r.device),
            "listening_hz": run.and_then(|r| r.scanner.listening()).map(|l| l.0.frequency.round()),
            "scan": self.option(WHERE),
            "from_mhz": self.text(FROM),
            "to_mhz": self.text(TO),
            "threshold_db": self.threshold(),
            "moves_in_a_round": run.map(|r| r.scanner.moves()),
            "rounds": run.map(|r| r.scanner.rounds().0),
            "seconds_in_a_round": run.and_then(|r| r.scanner.rounds().1).map(|t| t.as_secs_f64()),
            "skipped_hz": frequencies(self.text(SKIPPED)),
            "found": found,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_can_be_chosen() {
        for p in &PRESETS {
            assert!(entries(STEP).contains(&p.step), "{}", p.name);
            assert!(p.from < p.to, "{}", p.name);
        }
    }

    #[test]
    fn reads_frequencies() {
        assert_eq!(
            frequencies(" 145,5 nothing 446.00625"),
            [145.5e6, 446_006_250.0]
        );
        assert_eq!(number("1e999"), None);
        assert_eq!(edges(144e6, 446_006_250.0), "144 to 446.00625 MHz");
        assert_eq!(
            [age(12.4), age(125.0), age(7200.0)],
            ["12 s", "2 min", "2.0 h"]
        );
    }

    #[test]
    fn remembers_where_the_receiver_was() {
        let mut rx = Receiver::new(0, 433.5e6, Mode::Nfm, 50.0);
        let mut scan = Scan::new();
        assert!(scan.borrowed(&rx).is_none());
        let plan = Plan::Channels(vec![(100.8e6, 180e3), (145.5e6, 15e3)]);
        let rules = Rules::default();
        scan.run = Some(Run {
            scanner: Scanner::new(plan.clone(), rules, 2.4e6).unwrap(),
            plan,
            device: 0,
            place: 145e6,
            mode: rx.mode,
            before: Stay::of(&rx, 2.4e6),
            receivers: 1,
        });
        // It listens to something.
        (rx.frequency, rx.mode) = (100.8e6, Mode::Wfm);
        let before = scan.borrowed(&rx).unwrap();
        assert_eq!((before.frequency, before.mode), (433.5e6, Mode::Nfm));
        let other = Receiver::new(0, 100.8e6, Mode::Wfm, 50.0);
        assert!(scan.borrowed(&other).is_none());
    }

    #[test]
    fn lists_a_signal_once() {
        let mut scan = Scan::new();
        let hit = |frequency, above| Hit {
            frequency,
            level: 0.0,
            above,
        };
        scan.note(hit(98.8e6, 20.0), Mode::Wfm, 10.0);
        // A broadcast station can seem to be on the next channel now and then.
        scan.note(hit(98.85e6, 15.0), Mode::Wfm, 11.0);
        scan.note(hit(95e6, 15.0), Mode::Wfm, 12.0);
        scan.note(hit(98.8e6, 25.0), Mode::Wfm, 60.0);
        let list: Vec<_> = scan
            .found
            .iter()
            .map(|f| (f.frequency, f.times, f.first, f.last))
            .collect();
        assert_eq!(list, [(95e6, 1, 12.0, 12.0), (98.8e6, 2, 10.0, 60.0)]);
        for i in 0..MOST + 5 {
            let hz = 200e6 + i as f64 * 1e6;
            scan.note(hit(hz, 12.0), Mode::Nfm, 100.0 + i as f64);
        }
        assert_eq!(scan.found.len(), MOST);
        assert!(scan.found[0].frequency > 99e6);
    }

    #[test]
    fn zooms_around_the_mouse_and_stays_in_the_band() {
        let mut scan = Scan::new();
        scan.band = Some((145e6, 2e6));
        scan.view = (145e6, 2e6);
        scan.zoom(0.5, Some(144.5e6));
        assert_eq!(scan.view, (144.75e6, 1e6));
        scan.look_at(140e6, 1e6);
        assert_eq!(scan.view, (144.5e6, 1e6));
        scan.zoom(8.0, None);
        assert_eq!(scan.view, (145e6, 2e6));
    }
}
