// SPDX-License-Identifier: MPL-2.0

//! QO-100: the converter at the dish, the lock to the beacon that takes out its drift, and the siren that stops sending.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui::{Context, Div, SharedString, div, prelude::*, px, rgb};
use perfect_sdr_engine::{BeaconLock, SpectrumFrame, TransponderReport};
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::choice::At;
use crate::orbit::SATELLITES;
use crate::scope::{Air, Scope};
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

/// The switch.
pub const LOCK: &str = "Beacon lock";
/// Makes the strength of the beacon audible while the dish is turned.
pub const AIM: &str = "Aim by sound";
/// The text field with the frequency of the oscillator in the converter, in MHz, and what most of them have.
pub const LNB: &str = "LNB, MHz";
pub const USUAL_LNB: &str = "9750";

const NAME: &str = "QO-100";
/// The beacon in the middle of the narrow band transponder, and the edges of that, in Hz.
/// AMSAT-DL, QO-100 NB Transponder Bandplan and Operating Guidelines, read in December 2026.
pub const BEACON: f64 = 10_489.75e6;
const TRANSPONDER: (f64, f64) = (10_489.5e6, 10_490.0e6);
/// The satellite sends this much higher than it receives.
const DOWN_MINUS_UP: f64 = 8_089.5e6;
/// The middle of the radio's band, beside the beacon because radios have a spike of their own there.
const BAND_BESIDE_BEACON: f64 = -50e3;
/// The widest signal that is allowed, in Hz.
const WIDEST: f64 = 2_700.0;
/// Where the satellite stands: degrees east, and km from the middle of the earth.
const LONGITUDE: f64 = 25.9;
const ORBIT: f64 = 42_164.2;
/// Width of the close-up in Hz.
pub const NEAR: f64 = 24e3;
/// Width of the whole transponder with a margin.
const WHOLE: f64 = 560e3;
/// The drift is noted this often, in ticks, and kept this long.
const NOTE: u64 = 400;
const HISTORY: Duration = Duration::from_secs(30 * 60);
/// How far apart sending and listening may be, in Hz, so that one hears oneself.
const TOGETHER: f64 = 3e3;
/// Ticks between two attempts to bring the beacon into the band of the radio.
const PATIENCE: u64 = 80;
/// Smaller changes in Hz are not worth tuning for.
const LEAST: f64 = 2.0;

/// Whether this position in [`SATELLITES`] is QO-100.
pub fn is_it(satellite: usize) -> bool {
    SATELLITES[satellite].name == NAME
}

/// What a text says about the converter in Hz, if that can be right for this satellite.
pub fn lnb(text: &str) -> Option<f64> {
    let mhz: f64 = text.trim().replace(',', ".").parse().ok()?;
    // The radio has to end up between 1 MHz and 6 GHz.
    (4_500.0..=10_488.0).contains(&mhz).then_some(mhz * 1e6)
}

/// On the button that leads back.
pub fn back_words(before: &Before) -> String {
    let (mhz, mode) = (before.frequency / 1e6, before.mode.label());
    format!("Back to {mhz:.3} MHz {mode}")
}

/// What a part of the transponder is for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Use {
    Beacon,
    Free,
    Cw,
    /// Digital modes up to 500 Hz wide.
    Narrow,
    Digital,
    Voice,
    Mixed,
}

/// What somebody wants to send.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Voice,
    Cw,
    Digital,
}

pub struct Segment {
    /// On the air, in Hz.
    pub from: f64,
    pub to: f64,
    pub usage: Use,
    /// A frequency with a name of its own.
    pub mark: Option<f64>,
    pub name: &'static str,
}

impl Use {
    const ALL: [(&'static str, Use); 7] = [
        ("beacon", Use::Beacon),
        ("free", Use::Free),
        ("cw", Use::Cw),
        ("narrow", Use::Narrow),
        ("digital", Use::Digital),
        ("voice", Use::Voice),
        ("mixed", Use::Mixed),
    ];

    /// What is allowed, in words.
    pub fn words(self) -> &'static str {
        match self {
            Use::Beacon => "Only beacons may send here.",
            Use::Free => "This part is kept free.",
            Use::Cw => "Only CW here.",
            Use::Narrow => "Only digital modes up to 500 Hz wide here.",
            Use::Digital => "Only digital modes up to 2.7 kHz wide here.",
            Use::Voice => "Only SSB up to 2.7 kHz wide here.",
            Use::Mixed => "All modes up to 2.7 kHz wide.",
        }
    }

    fn allows(self, kind: Kind) -> bool {
        match self {
            Use::Beacon | Use::Free => false,
            Use::Cw => kind == Kind::Cw,
            Use::Narrow | Use::Digital => kind == Kind::Digital,
            Use::Voice => kind == Kind::Voice,
            Use::Mixed => true,
        }
    }
}

/// The band plan from lowest to highest, without gaps.
pub fn plan() -> &'static [Segment] {
    static PLAN: OnceLock<Vec<Segment>> = OnceLock::new();
    PLAN.get_or_init(|| {
        let hz = |khz: &str| khz.parse::<f64>().map(|k| 10_489e6 + k * 1e3).ok();
        include_str!("../assets/qo100-band-plan.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let mut cells = line.splitn(5, ' ');
                let (from, to) = (hz(cells.next()?)?, hz(cells.next()?)?);
                let usage = cells.next()?;
                Some(Segment {
                    from,
                    to,
                    usage: Use::ALL.iter().find(|u| u.0 == usage)?.1,
                    mark: hz(cells.next()?),
                    name: cells.next()?,
                })
            })
            .collect()
    })
}

pub fn segment(sky: f64) -> Option<&'static Segment> {
    plan().iter().find(|p| (p.from..p.to).contains(&sky))
}

/// Where to send to come out at this frequency, or why a station must not be there.
fn uplink(sky: f64, kind: Option<Kind>, width: f64) -> Result<f64, &'static str> {
    let part = segment(sky).ok_or("Outside of the transponder.")?;
    let kind = kind.ok_or("Choose USB, CW or Digital first.");
    if matches!(part.usage, Use::Beacon | Use::Free) || !part.usage.allows(kind?) {
        return Err(part.usage.words());
    }
    // A digital signal is narrower than what is listened to.
    if kind? == Kind::Voice
        && (width > WIDEST || segment(sky + width).is_none_or(|p| p.usage != part.usage))
    {
        return Err("The voice must be at most 2.7 kHz wide and end before the next part.");
    }
    Ok(sky - DOWN_MINUS_UP)
}

/// Where a dish has to look, in degrees, and how far away the satellite is, in km.
#[derive(Clone, Copy, Debug)]
pub struct Dish {
    pub azimuth: f64,
    pub elevation: f64,
    /// How far the converter is turned counterclockwise, seen from behind the dish.
    pub skew: f64,
    pub distance: f64,
}

/// The satellite stands still over the equator, so this needs no orbit data.
pub fn dish(place: &Location) -> Dish {
    // The earth is a little flat (WGS 84).
    const RADIUS: f64 = 6378.137;
    const FLAT: f64 = 0.006_694_38;
    let (lat_sin, lat_cos) = place.latitude.to_radians().sin_cos();
    let (sin, cos) = (LONGITUDE - place.longitude).to_radians().sin_cos();
    let curve = RADIUS / (1.0 - FLAT * lat_sin * lat_sin).sqrt();
    let height = place.height / 1e3;
    // Seen from the middle of the earth: towards the station, to the east of it and to the north pole.
    let away = (
        ORBIT * cos - (curve + height) * lat_cos,
        ORBIT * sin,
        -(curve * (1.0 - FLAT) + height) * lat_sin,
    );
    let distance = (away.0.powi(2) + away.1.powi(2) + away.2.powi(2)).sqrt();
    let up = (away.0 * lat_cos + away.2 * lat_sin) / distance;
    let north = (away.2 * lat_cos - away.0 * lat_sin) / distance;
    let east = away.1 / distance;
    let azimuth = east.atan2(north);
    let elevation = up.asin();
    // The signal swings parallel to the axis of the earth. What of that points up and to the left in the dish:
    let left = lat_cos * azimuth.sin();
    let upwards = lat_sin * elevation.cos() - lat_cos * azimuth.cos() * elevation.sin();
    Dish {
        azimuth: azimuth.to_degrees().rem_euclid(360.0),
        elevation: elevation.to_degrees(),
        // Upside down is the same.
        skew: (left / upwards).atan().to_degrees(),
        distance,
    }
}

/// What going to QO-100 changes, as it was before. It stays with the receiver until that leaves the transponder.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Before {
    pub frequency: f64,
    pub mode: Mode,
    /// In kHz.
    pub width: f64,
    /// Width of the part of the band that was shown, in Hz.
    pub span: f64,
    /// The satellite that was followed, by its position in [`SATELLITES`].
    pub satellite: usize,
}

/// In the settings file, behind the receiver.
const BEFORE: &str = "before:";

impl Before {
    /// One word for the settings file.
    pub fn mark(&self) -> String {
        format!(
            "{BEFORE}{}:{}:{}:{}:{}",
            self.frequency,
            self.mode.label(),
            self.width,
            self.span,
            SATELLITES[self.satellite].number
        )
    }

    /// Reads that word. What makes no sense is left out.
    pub fn parse(mark: &str) -> Option<Self> {
        let words: Vec<&str> = mark.strip_prefix(BEFORE)?.split(':').collect();
        let [frequency, mode, width, span, satellite] = words[..] else {
            return None;
        };
        let number = |text: &str, least: f64, most: f64| {
            let n = text.parse::<f64>().ok()?;
            (least..=most).contains(&n).then_some(n)
        };
        let mode = Mode::ALL.into_iter().find(|m| m.label() == mode)?;
        Some(Self {
            frequency: number(frequency, 100e3, 6e9)?,
            mode,
            width: number(width, 0.2, mode.widest())?,
            span: number(span, SPANS[0], 100e6)?,
            satellite: SATELLITES
                .iter()
                .position(|s| s.number.to_string() == satellite)?,
        })
    }
}

/// The width of the picture to start with. Up to version 0.16.0 that of QO-100 stayed when the radio had left it.
pub fn kept_span(span: f64) -> Option<f64> {
    (span > 0.0 && span != WHOLE).then_some(span)
}

pub struct Transponder {
    /// Radios whose engine watches, with the frequency of the beacon it was given and when.
    watched: HashMap<usize, (f64, u64)>,
    moved: Option<u64>,
    /// Whether USB is used for a digital mode.
    pub digital: bool,
    /// Where the own signal comes down while it is not linked to the receiver, in Hz on the air.
    pub apart: Option<f64>,
    /// The drift of the last half hour in Hz, of this radio and converter.
    drifts: VecDeque<(Instant, f64)>,
    drift_of: Option<(usize, f64)>,
    /// The last drift of each radio, with the converter it belongs to. A radio that changes its band has to find the
    /// beacon again, and until then this is much closer than nothing.
    last: HashMap<usize, (f64, f64)>,
    /// Spectrum and waterfall around the receiver, and the radio and frequency they are for.
    pub near: Rc<RefCell<Scope>>,
    look: Option<(usize, f64)>,
}

impl Default for Transponder {
    fn default() -> Self {
        Self {
            watched: HashMap::new(),
            moved: None,
            digital: false,
            apart: None,
            drifts: VecDeque::new(),
            drift_of: None,
            last: HashMap::new(),
            near: Rc::new(RefCell::new(Scope::new())),
            look: None,
        }
    }
}

impl Transponder {
    /// Keeps the part of this spectrum that lies around the receiver.
    pub fn look_closer(&self, device: usize, frame: &SpectrumFrame) {
        let Some((_, hz)) = self.look.filter(|l| l.0 == device) else {
            return;
        };
        let step = f64::from(frame.sample_rate) / frame.levels.len() as f64;
        let count = (NEAR * 2.5 / step).round() as usize;
        // In large steps: when its band changes, the curve starts anew.
        let middle =
            ((hz - frame.center) / 5e3).round() * 5e3 / step + frame.levels.len() as f64 / 2.0;
        let from = middle.round() - (count / 2) as f64;
        if from < 0.0 || from as usize + count > frame.levels.len() {
            return;
        }
        let from = from as usize;
        let center = from as f64 + count as f64 / 2.0 - frame.levels.len() as f64 / 2.0;
        self.near.borrow_mut().push(SpectrumFrame {
            center: frame.center + center * step,
            sample_rate: (count as f64 * step).round() as u32,
            levels: frame.levels[from..from + count].to_vec(),
        });
    }

    /// Minutes ago and drift in Hz, the oldest first.
    pub fn drifts(&self) -> Vec<(f32, f64)> {
        let ago = |t: &Instant| t.elapsed().as_secs_f32() / 60.0;
        self.drifts.iter().map(|(t, hz)| (ago(t), *hz)).collect()
    }
}

impl Station {
    fn is_on_qo100(&self) -> bool {
        is_it(self.tracked)
    }

    /// What the converter takes off the frequencies of the followed satellite, in Hz. Only QO-100 needs one.
    pub fn converter(&self) -> f64 {
        match self.is_on_qo100() {
            true => lnb(self.text(LNB)).unwrap_or(lnb(USUAL_LNB).unwrap_or_default()),
            false => 0.0,
        }
    }

    /// What the selected receiver listens to in MHz, before the converter.
    pub fn listened_mhz(&self) -> f64 {
        self.receiver()
            .map_or(0.0, |r| (r.frequency + self.converter()) / 1e6)
    }

    fn is_on_transponder(&self, rx: &Receiver) -> bool {
        let sky = rx.frequency + self.converter();
        self.is_on_qo100() && (TRANSPONDER.0..=TRANSPONDER.1).contains(&sky)
    }

    /// The frequency a receiver is on, for the logbook: before the converter.
    pub fn on_air(&self, rx: &Receiver) -> f64 {
        match self.is_on_transponder(rx) {
            true => rx.frequency + self.converter(),
            false => rx.frequency,
        }
    }

    /// Whether something is done or drawn for the Satellites screen while that is the screen of QO-100.
    pub fn shows_qo100(&self) -> bool {
        // On a computer QO-100 is a satellite like the others until its signals are opened.
        let open = self.inside.is_some() || !desk() || self.signal_shown().is_some();
        self.place() == Screen::Satellites && self.is_on_qo100() && open
    }

    /// The screen whose receiver follows the transponder.
    pub fn talking_screen(&self) -> Screen {
        let talks = self.screen == Screen::Satellites || self.is_out(Module::Talk);
        match talks && self.screen != Screen::Transmit && self.is_on_qo100() {
            true => Screen::Satellites,
            false => Screen::Transmit,
        }
    }

    /// What is added to the frequency of a receiver when it is shown: on the QO-100 screen the converter.
    pub fn shown_offset(&self, rx: &Receiver) -> f64 {
        match self.shows_qo100() && self.is_on_transponder(rx) {
            true => self.converter(),
            false => 0.0,
        }
    }

    /// Where a frequency on the air arrives at the radio. Only those of QO-100 pass the converter.
    pub fn at_radio(&self, hz: f64) -> f64 {
        match self.is_on_qo100() && (10_400e6..=10_600e6).contains(&hz) {
            true => hz - self.converter(),
            false => hz,
        }
    }

    /// How far a signal of the transponder that this radio receives here is moved by the drift, as far as that is
    /// corrected.
    pub fn drift_at(&self, device: usize, hz: f64) -> f64 {
        let near = (hz + self.converter() - BEACON).abs() < WHOLE;
        let mut on = self.receivers.iter().filter(|r| r.device == device);
        match on.find(|r| near && self.is_on_transponder(r)) {
            Some(rx) => rx.shift,
            None => 0.0,
        }
    }

    /// How the transponder is drawn, on its own screen while the radio is there.
    pub fn air(&self, radio: &Radio) -> Option<Air> {
        let converter = self.converter();
        if !self.shows_qo100() || (radio.center + converter - BEACON).abs() > WHOLE {
            return None;
        }
        let device = radio.device;
        let offset = converter - self.drift_at(device, BEACON - converter);
        let beacon = self
            .transponder_report(device)
            .and_then(|r| match r.lock {
                BeaconLock::Locked(hz) => Some(hz),
                _ => None,
            })
            .filter(|_| self.is_on("Beacon level"))
            .and_then(|hz| radio.scope.borrow().level(hz - 1e3, hz + 1e3));
        Some(Air {
            offset,
            parts: plan()
                .iter()
                .map(|p| (p.from - offset, p.to - offset, p.name))
                .collect(),
            limit: beacon.map(|b| (b.0, "Beacon level")),
        })
    }

    /// Whether the band plan is drawn. Nobody can do without it on the transponder.
    pub fn has_band_plan(&self) -> bool {
        self.is_on("Band plan") || desk() && self.shows_qo100()
    }

    /// The beacons and what else has a name of its own.
    pub fn names_on_air(&self, air: Option<&Air>) -> Vec<(f64, SharedString)> {
        let Some(air) = air.filter(|_| self.has_band_plan()) else {
            return Vec::new();
        };
        let marks = plan().iter().filter(|p| p.usage == Use::Beacon);
        marks
            .filter_map(|p| Some((p.mark? - air.offset, p.name.into())))
            .collect()
    }

    /// What the selected receiver listens to on the transponder, in Hz on the air.
    pub fn qo100_downlink(&self) -> Option<f64> {
        let rx = self.receiver().filter(|r| self.is_on_transponder(r))?;
        Some(rx.frequency + self.converter())
    }

    /// Where the own signal would come down.
    pub fn own_downlink(&self) -> Option<f64> {
        let here = self.qo100_downlink()?;
        let apart = self.transponder.apart.filter(|_| !self.is_on("Link send"));
        Some(apart.unwrap_or(here))
    }

    /// Where to send so that it comes down there, whoever may do so.
    pub fn own_uplink(&self) -> Option<f64> {
        Some(self.own_downlink()? - DOWN_MINUS_UP)
    }

    /// What would be sent, going by the mode of the selected receiver.
    pub fn sending_kind(&self) -> Option<Kind> {
        match self.receiver()?.mode {
            Mode::Cw => Some(Kind::Cw),
            Mode::Usb if self.transponder.digital => Some(Kind::Digital),
            Mode::Usb => Some(Kind::Voice),
            _ => None,
        }
    }

    /// Where to send through QO-100, or why that is not allowed. `None` if the receiver is somewhere else.
    pub fn qo100_send(&self) -> Option<Result<f64, &'static str>> {
        let (here, own) = (self.qo100_downlink()?, self.own_downlink()?);
        if (here - own).abs() > TOGETHER {
            return Some(Err("Listen where you send: you have to hear yourself."));
        }
        let width = self.receiver()?.width * 1e3;
        Some(uplink(own, self.sending_kind(), width))
    }

    /// Moves the own signal against the receiver, which ends the link.
    pub fn send_apart(&mut self, hz: f64) {
        let Some(own) = self.own_downlink() else {
            return;
        };
        self.on.remove("Link send");
        self.transponder.apart = Some(own + hz);
        self.unsaved = true;
    }

    pub fn set_kind(&mut self, kind: Kind) {
        self.transponder.digital = kind == Kind::Digital;
        self.set_mode(match kind {
            Kind::Cw => Mode::Cw,
            _ => Mode::Usb,
        });
    }

    /// Tunes the selected receiver to the start of this part and shows the whole transponder.
    pub fn go_to_segment(&mut self, part: &'static Segment) {
        let (hz, kind) = match part.usage {
            Use::Cw => (part.from + 1e3, Kind::Cw),
            Use::Narrow | Use::Digital => (part.from, Kind::Digital),
            _ => (part.from, Kind::Voice),
        };
        let hz = self.at_radio(hz);
        let came = self
            .receiver()
            .is_some_and(|r| !self.is_near_transponder(r.frequency));
        let new = self.remember_before(self.tracked);
        self.jump(hz);
        if self.receiver().is_some_and(|r| r.frequency == hz) {
            self.set_kind(kind);
            self.show_transponder();
            // On an iPad the button to go back is in sight.
            if let Some(back) = self.way_back().filter(|_| came && !self.tablet.on) {
                let words = match phone() {
                    true => format!("{} is on the page of QO-100", back_words(&back)),
                    false => format!("{} is in the group Go to", back_words(&back)),
                };
                self.notice = Some((words, self.ticks));
            }
        } else if let Some(rx) = self.receiver_mut().filter(|_| new) {
            // It could not be tuned, so nothing has changed.
            rx.before = None;
        }
    }

    /// Notes how the selected receiver and its radio are, unless that was done before. Returns whether it is new.
    fn remember_before(&mut self, satellite: usize) -> bool {
        let Some(rx) = self.receiver().filter(|r| r.before.is_none()) else {
            return false;
        };
        let (frequency, mode, width) = (rx.frequency, rx.mode, rx.width);
        let span = self.span_to_keep(rx.device);
        let Some(span) = span else {
            return false;
        };
        if let Some(rx) = self.receiver_mut() {
            rx.before = Some(Before {
                frequency,
                mode,
                width,
                span,
                satellite,
            });
        }
        true
    }

    /// How much of the band this radio shows, or did before it went to QO-100.
    pub fn span_to_keep(&self, device: usize) -> Option<f64> {
        let mut on = self.receivers.iter().filter(|r| r.device == device);
        let before = on.find_map(|r| r.before).map(|b| b.span);
        let radio = self.radio(device)?;
        // A radio that fell back to a narrower band because of a slow connection may have all of it the next time.
        let whole = radio.span >= radio.rate();
        let shown = if whole {
            SPANS[SPANS.len() - 1]
        } else {
            radio.span
        };
        Some(before.unwrap_or(shown))
    }

    fn is_near_transponder(&self, hz: f64) -> bool {
        self.is_on_qo100() && (hz + self.converter() - BEACON).abs() <= WHOLE
    }

    /// Forgets what was before QO-100, and shows as much of the band as then once no other receiver is there.
    pub fn end_visit(&mut self, index: usize) -> Option<Before> {
        let device = self.receivers.get(index)?.device;
        let before = self.receivers[index].before.take()?;
        let mut on = self.receivers.iter().filter(|r| r.device == device);
        if on.all(|r| r.before.is_none())
            && let Some(radio) = self.radio_mut(device)
        {
            radio.span = before.span.min(radio.rate());
            radio.fit();
        }
        Some(before)
    }

    /// Before a receiver is tuned: if that leads away from the transponder, mode, filter and picture are as they were.
    pub fn leave_transponder(&mut self, index: usize, to: f64) {
        let Some(rx) = self.receivers.get(index) else {
            return;
        };
        if rx.before.is_none() || self.is_near_transponder(to) {
            return;
        }
        // Somewhere else, or if it is none of the transponder, the mode was chosen by hand.
        let was_there =
            self.is_near_transponder(rx.frequency) && matches!(rx.mode, Mode::Usb | Mode::Cw);
        if let Some(before) = self.end_visit(index)
            && was_there
            && !self.is_near_transponder(before.frequency)
        {
            let rx = &mut self.receivers[index];
            (rx.mode, rx.width) = (before.mode, before.width);
        }
    }

    /// Where the selected receiver was before it went to QO-100.
    pub fn way_back(&self) -> Option<Before> {
        let rx = self.receiver()?;
        rx.before.filter(|b| {
            self.is_near_transponder(rx.frequency) && !self.is_near_transponder(b.frequency)
        })
    }

    /// Puts the radio back to how it was before it went to QO-100.
    pub fn leave_qo100(&mut self) {
        let Some(before) = self.way_back() else {
            return;
        };
        self.tune(before.frequency);
        if self
            .receiver()
            .is_some_and(|r| r.frequency == before.frequency)
        {
            self.follow(before.satellite);
            self.unsaved = true;
        }
    }

    /// The parts with a button, and what is on that.
    pub fn qo100_goals() -> Vec<(&'static str, &'static Segment)> {
        let names = [
            "CW",
            "Digital",
            "Digital wide",
            "SSB low",
            "SSB high",
            "Mixed",
        ];
        let open = plan()
            .iter()
            .filter(|p| !matches!(p.usage, Use::Beacon | Use::Free));
        names.into_iter().zip(open).collect()
    }

    /// Follows QO-100, with the selected receiver on its transponder.
    pub fn open_qo100(&mut self) {
        let followed = self.tracked;
        if let Some(it) = (0..SATELLITES.len()).find(|i| is_it(*i)) {
            self.follow(it);
        }
        let new = self.qo100_downlink().is_none() && self.remember_before(followed);
        match self.qo100_downlink() {
            Some(_) => self.show_transponder(),
            None => {
                let voice = plan().iter().find(|p| p.usage == Use::Voice);
                voice.into_iter().for_each(|p| self.go_to_segment(p));
                if new && self.qo100_downlink().is_none() {
                    let index = self.selected();
                    self.end_visit(index);
                }
            }
        }
    }

    pub fn show_transponder(&mut self) {
        if self
            .receiver()
            .is_none_or(|r| self.radio(r.device).is_none())
        {
            return;
        }
        self.remember_before(self.tracked);
        self.open_signal(0);
        self.center_transponder();
    }

    /// Moves the picture of the radio there, without opening the page.
    fn center_transponder(&mut self) {
        let Some(device) = self.receiver().map(|r| r.device) else {
            return;
        };
        let middle = BEACON - self.converter();
        let middle = middle + self.drift_at(device, middle);
        let Some(radio) = self.radio_mut(device) else {
            return;
        };
        let span = WHOLE.min(radio.rate());
        if radio.span != span || (radio.center - middle).abs() > 5e3 {
            radio.span = span;
            self.show_center(device, middle, 1e3);
        }
    }

    /// What the engine of this radio knows about the transponder.
    fn transponder_report(&self, device: usize) -> Option<TransponderReport> {
        self.transponder.watched.get(&device)?;
        match &self.radio(device)?.source {
            Source::Live { engine, .. } => engine.transponder(),
            Source::Sample { .. } => None,
        }
    }

    pub fn selected_report(&self) -> Option<TransponderReport> {
        let rx = self.receiver().filter(|r| self.is_on_transponder(r))?;
        let mut report = self.transponder_report(rx.device)?;
        // The engine compares what is heard, which may be another receiver of this radio.
        if !self.is_audible(rx) {
            (report.over_beacon_db, report.siren) = (None, None);
        }
        Some(report)
    }

    /// What is played while the dish is turned: how far the beacon is above the noise in dB, 0 while it is not found.
    pub fn aim_level(&self) -> Option<f32> {
        if !self.is_on(AIM) || !self.is_on_qo100() {
            return None;
        }
        let report = self.seen_at(At::On(self.talking_screen()), Self::selected_report)?;
        Some(report.beacon_db.unwrap_or(0.0))
    }

    /// Drift of converter and radio in Hz, also the last one while the beacon is gone.
    fn drift(&self, report: &TransponderReport) -> Option<f64> {
        Some(report.lock.frequency()? - (BEACON - self.converter()))
    }

    /// How far a receiver on the transponder has to move because of the drift. `None` leaves it to the Doppler shift.
    pub fn beacon_shift(&self, rx: &Receiver) -> Option<f64> {
        if !self.is_on_qo100() {
            return None;
        }
        let last = self.transponder.last.get(&rx.device);
        let last = last.filter(|l| l.0 == self.converter()).map(|l| l.1);
        let known = self
            .transponder_report(rx.device)
            .filter(|_| self.is_on(LOCK) && self.is_on_transponder(rx))
            .and_then(|r| self.drift(&r).or(last));
        let new = known.unwrap_or(0.0).round();
        let same = known.is_some() && (new - rx.shift).abs() < LEAST;
        Some(if same { rx.shift } else { new })
    }

    /// Lets the engines watch the transponder while somebody listens to it, and stops sending when the siren sounds.
    pub fn follow_transponder(&mut self) {
        let beacon = BEACON - self.converter();
        let mut watched = std::mem::take(&mut self.transponder.watched);
        watched.retain(|device, _| self.radio(*device).is_some());
        let mut far = None;
        for radio in &self.radios {
            let Source::Live { engine, .. } = &radio.source else {
                continue;
            };
            let device = radio.device;
            // A scan moves the radio by itself.
            let wanted = !self.scans_with(device)
                && self
                    .receivers
                    .iter()
                    .any(|rx| rx.device == device && self.is_on_transponder(rx));
            if !wanted {
                if watched.remove(&device).is_some() {
                    engine.watch_transponder(None);
                }
                continue;
            }
            // Asks again if the radio was connected anew and does not know about it.
            let known = watched.get(&device).is_some_and(|(hz, since)| {
                *hz == beacon && (engine.transponder().is_some() || self.ticks < since + PATIENCE)
            });
            if !known {
                engine.watch_transponder(Some(beacon));
                watched.insert(device, (beacon, self.ticks));
            }
            if radio.running
                && engine
                    .transponder()
                    .is_some_and(|r| r.lock == BeaconLock::OutOfBand)
                && self
                    .transponder
                    .moved
                    .is_none_or(|t| self.ticks > t + PATIENCE)
                && !self.is_on("Center lock")
            {
                engine.set_center(beacon + BAND_BESIDE_BEACON);
                far = Some(self.ticks);
            }
        }
        self.transponder.watched = watched;
        if far.is_some() {
            self.transponder.moved = far;
            // The band has moved, not the receivers.
            self.sync();
        }
    }

    /// Keeps the drift of the last half hour, the place of the close-up and the link of sending.
    pub fn note_transponder(&mut self) {
        let shown = self.screen == Screen::Satellites || self.is_out(Module::CloseUp);
        let shown = shown && self.is_on_qo100();
        self.transponder.look = self.receiver().filter(|_| shown).map(|r| {
            let (low, high) = r.edges();
            (r.device, r.received() + (low + high) / 2.0)
        });
        // A radio that changes the width of its band moves the picture. Another width was chosen by hand and stays.
        if self.ticks.is_multiple_of(PATIENCE / 2)
            && self.screen == Screen::Satellites
            && self.qo100_downlink().is_some()
            && !self.is_on("Center lock")
            && self
                .current()
                .is_some_and(|r| r.span == WHOLE && r.running && !self.scans_with(r.device))
        {
            self.center_transponder();
        }
        if self.is_on("Link send") {
            self.transponder.apart = None;
        } else if self.transponder.apart.is_none() {
            self.transponder.apart = self.qo100_downlink();
        }
        let locked: Vec<(usize, f64)> = self
            .radios
            .iter()
            .filter_map(|r| Some((r.device, self.transponder_report(r.device)?)))
            .filter(|(_, report)| matches!(report.lock, BeaconLock::Locked(_)))
            .filter_map(|(device, report)| Some((device, self.drift(&report)?)))
            .collect();
        for (device, drift) in locked {
            let of = self.converter();
            self.transponder.last.insert(device, (of, drift));
        }
        if !self.ticks.is_multiple_of(NOTE) {
            return;
        }
        let Some(report) = self.selected_report() else {
            return;
        };
        let known = matches!(report.lock, BeaconLock::Locked(_));
        let Some(drift) = self.drift(&report).filter(|_| known) else {
            return;
        };
        let of = self.receiver().map(|r| (r.device, self.converter()));
        let memory = &mut self.transponder;
        if memory.drift_of != of {
            memory.drift_of = of;
            memory.drifts.clear();
        }
        memory.drifts.push_back((Instant::now(), drift));
        while memory
            .drifts
            .front()
            .is_some_and(|d| d.0.elapsed() > HISTORY)
        {
            memory.drifts.pop_front();
        }
    }

    /// Level of the loudest moments here against the beacon in dB, and whether LEILA's siren sounds.
    pub fn against_beacon(&self) -> (Option<f32>, bool) {
        let report = self.selected_report();
        (
            report.and_then(|r| r.over_beacon_db),
            report.is_some_and(|r| r.siren.is_some()),
        )
    }

    /// Whether the beacon is held, how far the converter drifted, and how loud the beacon is.
    pub fn beacon_state(&self) -> [String; 3] {
        let report = self.selected_report();
        let state = match report.map(|r| r.lock) {
            None => "Not listening here",
            Some(BeaconLock::Searching) => "Searching",
            Some(BeaconLock::Locked(_)) if self.is_on(LOCK) => "Locked",
            Some(BeaconLock::Locked(_)) => "Found, not used",
            Some(BeaconLock::Lost(_)) => "Lost, searching",
            Some(BeaconLock::OutOfBand) => "Outside the band",
        };
        let drift = report.and_then(|r| self.drift(&r));
        let level = report.and_then(|r| r.beacon_db);
        let unknown = || "\u{2013}".to_string();
        [
            state.into(),
            drift.map_or_else(unknown, |d| {
                format!("{:+.3} kHz", d / 1e3).replace('-', "\u{2212}")
            }),
            level.map_or_else(unknown, |l| format!("{l:.0} dB")),
        ]
    }

    /// The lines below the frequencies of QO-100: first those about the beacon, then those about the station here.
    pub fn beacon_lines(&self, cx: &mut Context<Self>) -> Vec<Div> {
        if !self.is_on_qo100() {
            return Vec::new();
        }
        let report = self.selected_report();
        let [state, drift, level] = self.beacon_state();
        let minus = |text: String| text.replace('-', "\u{2212}");
        let over = report.and_then(|r| r.over_beacon_db);
        let loud = over.is_some_and(|o| o > 0.5);
        let siren = report.is_some_and(|r| r.siren.is_some());
        let line = |label: Div, value: String, strong: bool| {
            row()
                .h(px(tap(28.0)))
                .px(px(6.0))
                .justify_between()
                .border_t_1()
                .border_color(rgb(hue().line))
                .child(label.text_color(rgb(hue().text_dim)))
                .child(
                    div()
                        .when(strong, |d| {
                            d.font_weight(MEDIUM).text_color(rgb(hue().text_strong))
                        })
                        .child(value),
                )
        };
        let unknown = || "\u{2013}".to_string();
        vec![
            line(self.label("Beacon", LOCK, cx), state, true),
            line(self.label("Drift", "Drift", cx), drift, false),
            line(
                self.label("Beacon above noise", "Beacon above noise", cx),
                level,
                false,
            ),
            line(
                self.label("Here against beacon", "Here against beacon", cx),
                over.map_or_else(unknown, |o| {
                    let words = if loud { ", too strong" } else { "" };
                    minus(format!("{o:+.0} dB{words}"))
                }),
                loud,
            ),
            line(
                self.label("LEILA", "LEILA", cx),
                match (siren, report.is_some()) {
                    (true, _) => "Siren".into(),
                    (_, true) => "Quiet".into(),
                    _ => unknown(),
                },
                siren,
            ),
        ]
    }

    /// The same for other programs; null while nobody listens to the transponder.
    pub fn transponder_state(&self) -> Value {
        let Some(report) = self.selected_report() else {
            return Value::Null;
        };
        let state = match report.lock {
            BeaconLock::Searching => "searching",
            BeaconLock::Locked(_) => "locked",
            BeaconLock::Lost(_) => "lost, searching",
            BeaconLock::OutOfBand => "outside the received band",
        };
        json!({
            "beacon": state,
            "back_to_hz": self.way_back().map(|b| b.frequency),
            "corrects_drift": self.is_on(LOCK),
            "drift_hz": self.drift(&report).map(f64::round),
            "beacon_above_noise_db": report.beacon_db.map(f32::round),
            "signal_here_over_beacon_db": report.over_beacon_db.map(f32::round),
            "leila_siren": report.siren.is_some(),
            "listening_hz": (self.listened_mhz() * 1e6).round(),
            "uplink_hz": self.own_uplink().map(f64::round),
            "send_linked": self.is_on("Link send"),
            "band_part": self.qo100_downlink().and_then(segment).map(|p| json!({
                "name": p.name, "from_hz": p.from, "to_hz": p.to, "rule": p.usage.words(),
            })),
            "sends_as": self.sending_kind().map(|k| format!("{k:?}")),
            "not_allowed_here": self.qo100_send().and_then(Result::err),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_may_send_where() {
        let (voice, width) = (Some(Kind::Voice), 2_700.0);
        assert_eq!(uplink(10_489.65e6, voice, width), Ok(2_400.15e6));
        assert_eq!(uplink(10_489.9e6, Some(Kind::Cw), 500.0), Ok(2_400.4e6));
        for wrong in [
            10_489.502e6,
            BEACON,
            10_489.86e6,
            10_489.995e6,
            10_490.0e6,
            10_489.4e6,
            // CW, digital modes, and too close to the middle beacon.
            10_489.51e6,
            10_489.6e6,
            10_489.744e6,
        ] {
            assert!(uplink(wrong, voice, width).is_err(), "{wrong}");
        }
        assert!(uplink(10_489.65e6, voice, 3_000.0).is_err());
        assert!(uplink(10_489.65e6, None, width).is_err());
        assert!(uplink(10_489.54e6, Some(Kind::Digital), width).is_ok());
    }

    #[test]
    fn the_plan_has_no_gaps() {
        let plan = plan();
        assert_eq!(plan.len(), 12);
        assert_eq!((plan[0].from, plan[11].to), TRANSPONDER);
        assert!(plan.windows(2).all(|p| p[0].to == p[1].from));
        assert_eq!(segment(BEACON).and_then(|p| p.mark), Some(BEACON));
        assert_eq!(Station::qo100_goals().len(), 6);
    }

    #[test]
    fn points_the_dish() {
        let dish = |latitude, longitude| {
            super::dish(&Location {
                latitude,
                longitude,
                height: 0.0,
            })
        };
        let near = |a: f64, b: f64, most: f64| assert!((a - b).abs() < most, "{a} {b}");
        // JO62. A round earth would give 163.9, 28.8 and 9.7 degrees and 38721 km.
        let north = dish(52.5, 13.0);
        near(north.azimuth, 163.9, 0.1);
        near(north.elevation, 28.8, 0.1);
        near(north.skew, 9.7, 0.2);
        near(north.distance, 38_710.0, 5.0);
        // In the west it turns the other way, in the south of the equator too.
        near(dish(52.5, 38.8).skew, -north.skew, 0.01);
        near(dish(-52.5, 13.0).skew, -north.skew, 0.01);
        near(dish(-52.5, 13.0).azimuth, 180.0 - north.azimuth, 0.01);
        assert!(dish(40.0, -100.0).elevation < 0.0);
    }

    #[test]
    fn keeps_what_was_before() {
        let before = Before {
            frequency: 99.7e6,
            mode: Mode::Wfm,
            width: 180.0,
            span: 2.4e6,
            satellite: 0,
        };
        assert_eq!(Before::parse(&before.mark()), Some(before));
        // It is one word behind a receiver in the settings file.
        assert!(!before.mark().contains(char::is_whitespace));
        assert_eq!(back_words(&before), "Back to 99.700 MHz WFM");
        for wrong in [
            "",
            "heard",
            "before:",
            "before:99700000:WFM:180:2400000",
            "before:99700000:XYZ:180:2400000:25544",
            "before:NaN:WFM:180:2400000:25544",
            "before:99700000:WFM:9999:2400000:25544",
            "before:99700000:WFM:180:0:25544",
            "before:99700000:WFM:180:2400000:1",
        ] {
            assert_eq!(Before::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn does_not_start_with_the_picture_of_the_transponder() {
        assert_eq!(kept_span(WHOLE), None);
        assert_eq!(kept_span(0.0), None);
        assert!(SPANS.iter().all(|s| kept_span(*s) == Some(*s)));
    }

    #[test]
    fn reads_the_converter() {
        assert_eq!(lnb(USUAL_LNB), Some(9.75e9));
        assert_eq!(lnb(" 9749,98 "), Some(9_749.98e6));
        for wrong in ["", "10", "LNB", "10600"] {
            assert_eq!(lnb(wrong), None, "{wrong}");
        }
        assert!(SATELLITES.iter().any(|s| s.name == NAME));
    }
}
