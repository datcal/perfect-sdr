// SPDX-License-Identifier: MPL-2.0

//! The main window: what is in it and what the controls do. The other files draw it.
//!
//! A radio is either a real one or, with `--samples`, one that makes up its signals. Each connected radio has one
//! engine and therefore one receiver with sound: the one selected last. Other receivers are only drawn so far.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    App, Bounds, ClickEvent, Context, FocusHandle, KeyDownEvent, MouseButton, MouseMoveEvent,
    Pixels, Point, ScrollDelta, Window, px,
};
use perfect_sdr_engine::{
    Agc, AudioOutput, Connection, Ear, Engine, Format, Gain, Mode as Demodulation, Notch,
    Processing, RANGE, Recorded, Settings, Side, Status, WEB_PAGE, Window as Shape, is_received,
    possible_center, usb,
};
use perfect_sdr_orbit::Location;

use crate::address::{self, Finder};
use crate::borders::{Border, Pull};
use crate::cards::{self, Cards};
use crate::catalog::{self, Catalog};
use crate::choice::{At, Choice, next_number};
use crate::config::{self, Config, Heard};
use crate::correct;
use crate::files::{self, Folder};
use crate::keep::Defaults;
use crate::layouts;
use crate::mcp;
use crate::measure::Measuring;
use crate::orbit::{SATELLITES, Sky};
use crate::own::{self, Owns};
use crate::passes::{self, Watch};
use crate::phone::Phone;
use crate::playback::Player;
use crate::propagation::Propagation;
use crate::qo100::{self, Transponder};
use crate::records::{Ask, Contact, FileWish, Memory, Records};
use crate::rewind;
use crate::sample;
use crate::scan::Scan;
use crate::schedule::{self, Schedule};
use crate::scope::{Aim, Mark, Palette, ROW_TIME, Scope};
use crate::scroll::{Scrolled, Typing};
use crate::search::Search;
use crate::shared::{self, Directory};
use crate::sound::{self, Output};
use crate::stay::Stay;
use crate::streets::Streets;
use crate::sync::{self, Sync};
use crate::tablet::{Tablet, beside, fits_ipad, quick_log};
use crate::theme::desk;
use crate::themes::{self, Signal, theme};
use crate::transceiver::{self, Transceiver};
use crate::transmit;
use crate::update::{self, Updates};
use crate::windows::{Inside, Module, Opened};

/// GPUI counts one notch of a wheel as several lines of text.
pub const LINES_PER_NOTCH: f32 = if cfg!(target_os = "linux") { 3.0 } else { 1.0 };
pub const MAX_RECEIVERS: usize = 8;
/// The navigator shows this many times the part of the band that is above it.
pub const AROUND: f64 = 7.0;
pub const SPANS: [f64; 6] = [60e3, 120e3, 240e3, 480e3, 960e3, 2.4e6];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Am,
    Usb,
    Nfm,
    Lsb,
    Wfm,
    Cw,
}

impl Mode {
    pub const ALL: [Mode; 6] = [
        Mode::Am,
        Mode::Usb,
        Mode::Nfm,
        Mode::Lsb,
        Mode::Wfm,
        Mode::Cw,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Am => "AM",
            Mode::Usb => "USB",
            Mode::Nfm => "NFM",
            Mode::Lsb => "LSB",
            Mode::Wfm => "WFM",
            Mode::Cw => "CW",
        }
    }

    /// Usual width in kHz.
    pub fn width(self) -> f64 {
        match self {
            Mode::Wfm => 180.0,
            Mode::Nfm => 15.0,
            Mode::Am => 10.0,
            Mode::Usb | Mode::Lsb => 2.7,
            Mode::Cw => 0.5,
        }
    }

    /// Largest width in kHz.
    pub fn widest(self) -> f64 {
        match self {
            Mode::Wfm => 250.0,
            Mode::Nfm => 30.0,
            Mode::Am => 20.0,
            Mode::Usb | Mode::Lsb => 6.0,
            Mode::Cw => 2.0,
        }
    }

    /// The same for the engine.
    pub fn demodulation(self) -> Demodulation {
        match self {
            Mode::Wfm => Demodulation::Wfm,
            Mode::Nfm => Demodulation::Nfm,
            Mode::Am => Demodulation::Am,
            Mode::Usb => Demodulation::Usb,
            Mode::Lsb => Demodulation::Lsb,
            Mode::Cw => Demodulation::Cw,
        }
    }

    pub fn from_engine(mode: Demodulation) -> Self {
        Mode::ALL
            .into_iter()
            .find(|m| m.demodulation() == mode)
            .unwrap_or(Mode::Nfm)
    }

    /// Step in Hz to which a click in the spectrum is rounded.
    pub fn raster(self) -> f64 {
        match self {
            Mode::Usb | Mode::Lsb => 100.0,
            Mode::Cw => 10.0,
            _ => 2.5e3,
        }
    }
}

/// A radio that can be connected.
pub struct Device {
    pub name: &'static str,
    pub range: &'static str,
    pub can: &'static str,
    /// `None` is the radio on the network.
    pub sample: Option<f64>,
    span: f64,
}

const fn network(name: &'static str) -> Device {
    Device {
        name,
        range: "24 to 1766 MHz",
        can: "Receive",
        sample: None,
        span: 2.4e6,
    }
}

/// The text fields with the addresses of the network radios, which are the first of [`DEVICES`].
pub const ADDRESSES: [&str; config::RADIOS] = ["Address", "Address 2", "Address 3", "Address 4"];

/// The first of the sample radios in [`DEVICES`].
const SAMPLES: usize = ADDRESSES.len();

/// The recording of a band that is played, in [`DEVICES`].
pub const PLAYED: usize = SAMPLES + 4;

pub const DEVICES: [Device; PLAYED + 1] = [
    network("Network radio"),
    network("Network radio 2"),
    network("Network radio 3"),
    network("Network radio 4"),
    Device {
        name: "RTL-SDR v3",
        range: "0.5 to 1766 MHz",
        can: "Receive",
        sample: Some(145.8e6),
        span: 480e3,
    },
    Device {
        name: "RTL-SDR",
        range: "24 to 1766 MHz",
        can: "Receive",
        sample: Some(437.8e6),
        span: 480e3,
    },
    Device {
        name: "ADS-B FlightStick",
        range: "24 to 1766 MHz",
        can: "Receive",
        sample: Some(1090e6),
        span: 2.4e6,
    },
    Device {
        name: "Pluto+",
        range: "325 to 3800 MHz",
        can: "Receive, transmit",
        sample: Some(436.795e6),
        span: 480e3,
    },
    Device {
        name: "Recording",
        range: "The recorded band",
        can: "Receive",
        sample: None,
        span: 2.4e6,
    },
];

// There are at most four of them.
#[allow(clippy::large_enum_variant)]
pub enum Source {
    Live {
        engine: Engine,
        status: Status,
        /// Which ear hears it; `None` without a sound card.
        side: Option<Side>,
    },
    Sample {
        step: u64,
    },
}

pub struct Radio {
    /// Position in [`DEVICES`].
    pub device: usize,
    /// Name until the receiver itself is known.
    label: &'static str,
    /// Position among the colors of the theme.
    pub slot: usize,
    pub source: Source,
    /// The part of the band that is shown.
    pub center: f64,
    pub span: f64,
    /// Middle of the wider part of the band in the navigator below.
    pub around: Cell<f64>,
    pub running: bool,
    /// Jumps from one frequency to the next to find signals, see `scan.rs`. Its picture stands still then.
    pub searching: bool,
    /// The receiver whose frequency was left to look at another part of the band. It is silent until the band is back, or
    /// until it is tuned or selected.
    pub left: Option<u64>,
    /// Whether it has received anything since it was opened.
    pub worked: bool,
    /// 0 to 100, 0 is automatic.
    pub gain: f32,
    pub scope: Rc<RefCell<Scope>>,
}

impl Radio {
    pub fn color(&self) -> u32 {
        theme().radios[self.slot]
    }

    pub fn name(&self) -> String {
        match &self.source {
            Source::Live { status, .. } => status
                .receiver
                .as_ref()
                .map_or(self.label.into(), |r| r.name.clone()),
            Source::Sample { .. } => DEVICES[self.device].name.into(),
        }
    }

    /// Lowest and highest frequency in Hz, once a real receiver has told what it is.
    pub fn range(&self) -> Option<(f64, f64)> {
        match &self.source {
            Source::Live { status, .. } => status.receiver.as_ref().map(|r| r.range),
            Source::Sample { .. } => None,
        }
    }

    /// Whether it belongs to somebody else, who lets others use it.
    pub fn is_shared(&self) -> bool {
        match &self.source {
            Source::Live { status, .. } => status.receiver.as_ref().is_some_and(|r| r.is_shared),
            Source::Sample { .. } => false,
        }
    }

    /// Whether somebody else has the gain of a shared radio in their hands, and mostly the band too.
    pub fn is_led_by_others(&self) -> bool {
        match &self.source {
            Source::Live { status, .. } => status
                .receiver
                .as_ref()
                .is_some_and(|r| r.is_shared && r.gain_is_fixed),
            Source::Sample { .. } => false,
        }
    }

    /// Whether its gain cannot be chosen: it receives shortwave past its tuner, or its owner keeps the gain.
    pub fn is_direct(&self) -> bool {
        match &self.source {
            Source::Live { status, .. } => status
                .receiver
                .as_ref()
                .is_some_and(|r| r.gain_is_fixed || r.is_direct(status.settings.center)),
            Source::Sample { .. } => false,
        }
    }

    /// Whether it is no radio but plays the recording of a band.
    pub fn is_recording(&self) -> bool {
        self.device == PLAYED
    }

    pub fn is_sample(&self) -> bool {
        matches!(self.source, Source::Sample { .. })
    }

    /// Width of the band that is received at once.
    pub fn rate(&self) -> f64 {
        match &self.source {
            Source::Live { status, .. } => status.settings.received(),
            Source::Sample { .. } => 2.4e6,
        }
    }

    /// Keeps the picture of a real radio inside the band it receives, where there is something to see.
    pub fn fit(&mut self) {
        if let Source::Live { status, .. } = &self.source {
            let (band, rate) = (status.settings.center, status.settings.received());
            let room = ((rate - self.span) / 2.0).max(0.0);
            self.center = self.center.clamp(band - room, band + room);
        }
    }

    /// Takes over the state of a real radio and follows it when its band has changed.
    fn follow(&mut self) {
        let Source::Live { engine, status, .. } = &mut self.source else {
            return;
        };
        let old = (status.settings.center, status.settings.received());
        let before = std::mem::replace(status, engine.status());
        note_connection(self.label, &before.connection, &status.connection);
        self.worked |= status.connection == Connection::Connected;
        if matches!(status.connection, Connection::Lost(_)) {
            // Start connects it again.
            self.running = false;
        }
        if self.searching {
            return;
        }
        let new = (status.settings.center, status.settings.received());
        if old == new {
            return;
        }
        if self.span >= old.1 || self.span > new.1 {
            self.span = new.1;
        }
        let frequency = status.settings.frequency;
        // Where the picture was asked to be it stays, as long as the new band has it.
        let inside = (self.center - new.0).abs() <= (new.1 - self.span) / 2.0 + 1.0;
        if !inside && (frequency - self.center).abs() > self.span * 0.48 {
            self.center = frequency;
        }
        self.fit();
    }

    /// Why there is no connection, in words that help.
    pub fn problem(&self) -> Option<&str> {
        match &self.source {
            Source::Live { status, .. } => match &status.connection {
                Connection::Retrying(reason) | Connection::Lost(reason) => Some(advice(reason)),
                _ => None,
            },
            Source::Sample { .. } => None,
        }
    }

    /// Sample rate and, if something is wrong, what.
    pub fn info(&self) -> String {
        match &self.source {
            Source::Live { status, .. } if let Connection::Lost(reason) = &status.connection => {
                format!("Not connected: {reason}")
            }
            _ if !self.running => "Stopped".into(),
            _ if self.searching => "Scanning, without sound".into(),
            Source::Sample { .. } => "2.4 MS/s, sample signals".into(),
            Source::Live { status, .. } => match &status.connection {
                Connection::Connected if self.is_recording() => {
                    self.tape_words().unwrap_or_default()
                }
                Connection::Connected if status.delivery < 0.9 => {
                    format!(
                        "Network too slow, {:.0} % of the signal arrives",
                        status.delivery * 100.0
                    )
                }
                Connection::Connected
                    if status.receiver.as_ref().is_some_and(|r| {
                        !(r.range.0..=r.range.1).contains(&status.settings.frequency)
                    }) =>
                {
                    "This frequency is out of the reach of the radio".into()
                }
                Connection::Connected => {
                    format!(
                        "{} MS/s, {} lost",
                        status.settings.sample_rate as f64 / 1e6,
                        status.dropped
                    )
                }
                Connection::Connecting => "Connecting".into(),
                Connection::Disconnected => "Stopped".into(),
                Connection::Retrying(reason) => format!("Trying again: {reason}"),
                Connection::Lost(reason) => format!("Not connected: {reason}"),
            },
        }
    }
}

/// What to do about a connection that failed, for the usual reasons.
fn advice(reason: &str) -> &str {
    let has = |parts: &[&str]| parts.iter().any(|p| reason.contains(p));
    if has(&["SpyServer"]) {
        reason
    } else if has(&["lookup", "not known", "host not found"]) {
        "There is no computer with this name in the network. Check the address"
    } else if has(&["refused"]) {
        "The computer answers, but rtl_tcp does not run there or uses another port"
    } else if has(&["No route", "unreachable"]) {
        "The computer cannot be reached. It has to be in the same network, and Perfect SDR needs Local Network in the \
         settings of the phone"
    } else if has(&["timed out"]) {
        "Nothing answers at this address. Is the computer on and in the same network?"
    } else if has(&[WEB_PAGE]) {
        "This is a web page and opens in a browser. The app needs a radio that sends its signal to programs, such as those \
         under Public radios"
    } else if has(&["invalid address"]) {
        "This is no address. Write it like 192.168.1.20:1234"
    } else {
        reason
    }
}

/// Writes into the log when a radio is lost and when it is back, not every attempt.
fn note_connection(radio: &str, before: &Connection, now: &Connection) {
    use Connection::*;
    match (before, now) {
        (Retrying(_) | Lost(_), Retrying(_) | Lost(_)) => {}
        (_, Retrying(reason) | Lost(reason)) => log::warn!(target: "radio", "{radio}: {reason}"),
        (Connecting | Retrying(_), Connected) => log::info!(target: "radio", "{radio}: connected"),
        _ => {}
    }
}

pub struct Receiver {
    /// Stays the same when others are closed.
    pub id: u64,
    /// The highest of its radio is heard.
    pub played: u64,
    /// Device of the radio it listens on.
    pub device: usize,
    /// What was chosen; for a satellite that is followed, the frequency it sends on.
    pub frequency: f64,
    /// Added to it because the satellite moves or the converter drifts, in Hz.
    pub shift: f64,
    pub mode: Mode,
    /// In kHz.
    pub width: f64,
    pub volume: f32,
    /// 0 to 100, 0 is off.
    pub squelch: f32,
    /// 0 both ears, 1 left, 2 right.
    pub output: usize,
    /// Change it with [`Receiver::set_muted`].
    pub muted: bool,
    /// Muted by the app and not by hand, because another radio has the sound.
    pub waiting: bool,
    /// Highest recent length of the level bar, 0 to 1.
    pub peak: f32,
    /// How everything was before it went to QO-100.
    pub before: Option<qo100::Before>,
}

impl Receiver {
    pub fn new(device: usize, frequency: f64, mode: Mode, volume: f32) -> Self {
        Self {
            id: next_number(),
            played: 0,
            device,
            frequency,
            shift: 0.0,
            mode,
            width: mode.width(),
            volume,
            // Without it the made-up level of a sample radio would look odd.
            squelch: DEVICES[device].sample.map_or(0.0, |_| 18.0),
            output: 0,
            muted: false,
            waiting: false,
            peak: 0.0,
            before: None,
        }
    }

    /// Mutes it or not because somebody wants it so.
    pub fn set_muted(&mut self, muted: bool) {
        (self.muted, self.waiting) = (muted, false);
    }

    /// Where the signal arrives.
    pub fn received(&self) -> f64 {
        self.frequency + self.shift
    }

    /// Edges of the channel relative to the frequency, in Hz.
    pub fn edges(&self) -> (f64, f64) {
        edges_of(self.mode, self.width)
    }
}

/// The sticks that are plugged in. Tests leave the real ones alone.
pub fn sticks() -> Vec<usb::Stick> {
    if cfg!(test) { Vec::new() } else { usb::list() }
}

/// Edges of a channel with this width in kHz relative to its frequency, in Hz.
pub fn edges_of(mode: Mode, width: f64) -> (f64, f64) {
    let width = width * 1e3;
    match mode {
        Mode::Usb => (0.0, width),
        Mode::Lsb => (-width, 0.0),
        _ => (-width / 2.0, width / 2.0),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Slider {
    Width,
    Volume,
    Squelch,
    Gain,
    Reduction,
    Blanker,
    Notch,
    Floor,
    Contrast,
    /// Volume in the table of receivers.
    RowVolume(usize),
    Microphone,
    /// Moment in the selected pass.
    PassTime,
    /// How far above the noise a signal is, to be found by a scan.
    Threshold,
    /// Of everything that is played, on top of the volume of each receiver.
    Main,
    /// In the recording that is played.
    Position,
    /// How little of the band is shown.
    Zoom,
    Speed,
}

/// The tabs at the top. Each one is a whole screen for one job; the radios keep running when it changes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Screen {
    Receive,
    Scan,
    Satellites,
    Propagation,
    Sstv,
    Logbook,
    Cards,
    Transmit,
}

impl Screen {
    pub const ALL: [Screen; 8] = [
        Screen::Receive,
        Screen::Scan,
        Screen::Satellites,
        Screen::Propagation,
        Screen::Sstv,
        Screen::Logbook,
        Screen::Cards,
        Screen::Transmit,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Screen::Receive => "Receive",
            Screen::Scan => "Scan",
            Screen::Satellites => "Satellites",
            Screen::Propagation => "Propagation",
            Screen::Sstv => "SSTV",
            Screen::Logbook => "Logbook",
            Screen::Cards => "QSL cards",
            Screen::Transmit => "Transmit",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Layout {
    Stacked,
    SideBySide,
    One,
    Grid,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dialog {
    Radios,
    Settings,
    /// What can be played.
    Recordings,
    /// What is recorded at chosen times.
    Schedule,
    /// Saved arrangements.
    Layouts,
    /// Asks before something is deleted, see [`Station::question`].
    Question,
    /// The error reports, see `journal.rs`.
    Reports,
    /// Says once that they are not sent.
    ReportsOff,
}

/// The menu of the right mouse button in a spectrum.
#[derive(Clone, Copy)]
pub struct Menu {
    pub device: usize,
    pub frequency: f64,
    pub position: Point<Pixels>,
    /// When the row of the waterfall below the pointer was received. The rows move on while the menu is open.
    pub time: Option<Instant>,
}

/// The list below a button of the ribbon.
#[derive(Clone, Copy)]
pub struct Popup {
    pub name: &'static str,
    pub position: Point<Pixels>,
}

/// The fields of the row for a contact, in their order.
pub const FORM: [&str; 11] = [
    "Call",
    "Sent",
    "Received",
    "Name",
    "Grid",
    "Satellite",
    "Comment",
    "Date",
    "UTC",
    "MHz",
    "Mode",
];

/// Switches that are on at the start.
pub const ON: [&str; 30] = [
    "Controls",
    beside::LOG,
    beside::SEND,
    "Receivers",
    "Band plan",
    "Level scale",
    "Navigator",
    "Doppler",
    qo100::LOCK,
    "Link send",
    "Beacon level",
    "Details",
    "Footprint",
    "Sky plot",
    "Names",
    "Night",
    "Signal",
    "Heard paths",
    "Beacons",
    "Card",
    "Contact map",
    "Lower sound while sending",
    "Reconnect by itself",
    "Start with the program",
    "Sync logbook",
    "Sync settings",
    "List of amateur satellites",
    "List of weather satellites",
    "List of space stations",
    update::BY_ITSELF,
];

/// Of these, what a computer leaves away until somebody wants to see it. An iPad shows them.
const EXTRAS: [&str; 4] = ["Receivers", "Band plan", "Level scale", "Navigator"];

fn on_at_start() -> impl Iterator<Item = &'static str> {
    let left_away = |name: &&str| fits_ipad() || !EXTRAS.contains(name);
    ON.into_iter().filter(left_away)
}

/// What can be recorded: the sound and the raw signal.
pub const RECORDINGS: [&str; 2] = ["Record audio", "Record spectrum"];

/// The choice that leaves something to the theme.
pub const FROM_THEME: &str = "From theme";

/// What is remembered of the look of spectrum and waterfall.
pub const VIEW_OPTIONS: [&str; 7] = [
    "Bandwidth",
    "Signal display",
    "Smoothing",
    "Level range",
    "Speed",
    "Resolution",
    "Window",
];
pub const VIEW_SWITCHES: [&str; 2] = ["Persistence", "3D view"];

pub struct Start {
    pub config: Config,
    /// Real radios to connect right away.
    pub connect: Vec<usize>,
    /// These were asked for now, and not only connected the last time.
    pub asked: bool,
    pub mute: bool,
    /// Offer radios that make up their signals.
    pub samples: bool,
    /// Port of the MCP server, if it runs even when it is off in the settings.
    pub mcp: Option<u16>,
}

pub struct Station {
    pub config: Config,
    /// The settings as they were written last.
    written: Option<Config>,
    /// The main window is to fill the screen but does not yet. The system does that later, or not at all while the
    /// screen is locked, which must not count as a wish for a normal window.
    pub opens_full: bool,
    /// Whether there are radios that make up their signals.
    pub samples: bool,
    pub radios: Vec<Radio>,
    pub receivers: Vec<Receiver>,
    /// Which receiver each screen works with, see `choice.rs`.
    pub choice: Choice,
    pub audio: Option<AudioOutput>,
    pub audio_error: Option<String>,
    /// What the output was asked for and how it stands, see `sound.rs`.
    pub output: Output,
    pub player: Player,
    /// Sound switched off for the whole program by `--mute`.
    pub silent: bool,

    pub screen: Screen,
    pub phone: Phone,
    pub tablet: Tablet,
    /// Last ribbon tab of each screen, "Home" if there is none.
    pub tabs: HashMap<Screen, &'static str>,
    pub layout: Layout,
    /// Device of the radio that fills the space.
    pub maximized: Option<usize>,
    pub step: f64,
    pub dialog: Option<Dialog>,
    pub page: &'static str,
    pub menu: Option<Menu>,
    pub popup: Option<Popup>,
    pub search: Search,
    /// Info button whose explanation is open.
    pub hint: Option<(&'static str, Point<Pixels>)>,
    /// Names of everything that is switched on.
    pub on: HashSet<&'static str>,
    /// Sections of the receiver controls that are unfolded.
    pub unfolded: HashSet<&'static str>,
    /// What the last click could not do, and when it was.
    pub notice: Option<(String, u64)>,
    /// The folder with the themes is to be opened.
    pub open_themes: bool,
    pub open_log: bool,
    /// The error report that is shown, by its id.
    pub open_report: Option<String>,
    /// The folder with the recordings is to be opened, on the SSTV screen that with the pictures.
    pub open_recordings: bool,
    /// A picture of the main window is to be saved.
    pub photo: bool,
    pub pictures: crate::sstv::Pictures,
    /// Device of the radio that is being recorded, for each of [`RECORDINGS`].
    pub recording: [Option<usize>; 2],
    /// What is plugged in, looked up while the list of radios is open.
    pub sticks: Vec<usb::Stick>,
    pub tests: transmit::Tests,

    values: HashMap<Slider, f32>,
    pub texts: HashMap<&'static str, String>,
    pub editing: Option<&'static str>,
    pub options: HashMap<&'static str, &'static str>,
    pub choices: HashMap<&'static str, usize>,
    /// What is on the disk; the lists below are made from it, see `records.rs`.
    pub records: Records,
    /// Sync with the other devices, see `sync.rs`.
    pub shared: Sync,
    /// Newer versions of the app, see `update.rs`.
    pub updates: Updates,
    /// The radio beside the computer, see `transceiver.rs`.
    pub transceiver: Transceiver,
    pub contacts: Vec<Contact>,
    /// Position of the selected contact.
    pub contact: usize,
    /// Id of the contact whose details are in the fields to be changed.
    pub changing: Option<String>,
    pub memories: Vec<Memory>,
    /// Id of the memory that was selected last.
    pub memory: Option<String>,
    pub question: Option<Ask>,
    /// A window to choose a file is to be opened.
    /// The QSL cards and their editor.
    pub cards: Cards,
    pub own: Owns,
    pub file_wish: Option<FileWish>,
    /// What the open window for files is for, and what to say when it worked.
    #[cfg(target_os = "ios")]
    pub choosing: Option<(FileWish, String)>,
    /// The controls as they were before the settings were read.
    pub defaults: Defaults,
    /// Tuned before, the newest first: frequency, mode and width in kHz.
    pub history: Vec<(f64, Mode, f64)>,

    pub sky: Sky,
    /// Satellites that can be added.
    pub catalog: Catalog,
    pub finder: Finder,
    /// Radios of others.
    pub directory: Directory,
    pub streets: Streets,
    pub propagation: Propagation,
    pub transponder: Transponder,
    pub scan: Scan,
    /// Position of the followed satellite in [`SATELLITES`], and whether it was in view a moment ago.
    pub tracked: usize,
    pub was_up: bool,
    /// The satellite a receiver was tuned to because it rose, and how it was before.
    pub went_to: Option<(usize, Stay)>,
    /// Number of the selected pass.
    pub pass: usize,
    /// Numbers of the passes with a tick for recording.
    pub watch: Watch,
    pub schedule: Schedule,
    pub scrolled: Scrolled,
    pub typing: Typing,

    /// Frequency being typed, in MHz.
    pub entry: String,
    /// Where things are on the screen, noted while drawing.
    pub places: Rc<RefCell<HashMap<Place, Bounds<Pixels>>>>,
    dragging: Option<Drag>,
    /// The radio whose band a finger moves, and the center it has reached.
    pub swiped: Option<(usize, f64)>,
    /// Two fingers zoom, so that the first of them does not also move the band.
    pub pinched: bool,
    /// Where a finger stopped what still rolled.
    pub stopped: Option<Point<Pixels>>,
    /// A text was just chosen, so the keyboard on the screen has to come.
    pub wants_keyboard: bool,
    pub measuring: Measuring,
    /// Size of the window, of the main one unless another is being drawn.
    pub window: (f32, f32),
    /// The other windows that are open, and those to be opened once more.
    pub windows: HashMap<Module, Opened>,
    pub again: HashSet<Module>,
    /// Name and place of the monitors, looked up when another program asks something.
    pub monitors: Vec<(String, Bounds<Pixels>)>,
    /// The window that is being drawn and the one clicked last, if it is not the main one.
    pub inside: Option<Inside>,
    pub front: Option<Module>,
    /// Something changed that is saved a little later.
    pub unsaved: bool,
    /// A picture of this window is wanted.
    #[cfg(target_os = "linux")]
    pub picture: Option<(Option<Module>, gpui_renderer_wgpu::Trigger)>,
    scroll: f32,
    pub ticks: u64,
    pub focus: FocusHandle,

    /// Runs while other programs may control the app.
    server: Option<mcp::Server>,
    /// What had a tick in the menu bar when it was last drawn.
    pub menu_ticks: Vec<bool>,
    /// Text for the clipboard.
    pub copy: Option<String>,
    pub port: u16,
    requests: mcp::Requests,
    /// What happens right now was asked for by another program, not by hand.
    pub remote: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    Slider(Slider),
    Timeline,
    /// The map that fills the screen of a phone.
    Globe,
    Navigator(usize),
    /// A row of radios, or a column if true.
    Pane(bool, usize),
    /// A button of the ribbon that opens a list.
    Opener(&'static str),
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Slider(Slider),
    /// Edge of the selected receiver's channel in the spectrum of this device.
    Edge(usize),
    /// The level scale of this device, from this height and with this floor.
    Level(usize, Pixels, f32),
    /// The strip below the waterfall of this device, held so many Hz beside the middle of the picture.
    Navigator(usize, f64),
    Border(Pull),
    /// The border between spectrum and waterfall of this device.
    Axis(usize),
    /// The seconds beside the waterfall of this device, from this height and with this moment at the top.
    Time(usize, Pixels, Instant),
    /// The bar beside a list, from this height and with the list scrolled this far.
    Scroll(&'static str, Pixels, Pixels),
    /// A box to measure in, see `measure.rs`.
    Box,
    /// The map of the screen, held here.
    Globe(Point<Pixels>),
    /// Something on a QSL card, see `cards.rs`.
    Part,
}

/// The text that was copied, in this app or in another one.
pub fn copied(cx: &gpui::App) -> Option<String> {
    #[cfg(target_os = "ios")]
    return {
        let _ = cx;
        crate::ios::copied()
    };
    #[cfg(not(target_os = "ios"))]
    cx.read_from_clipboard().and_then(|c| c.text())
}

impl Station {
    pub fn new(start: Start, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(25))
                    .await;
                let refresh =
                    |this: &mut Self, cx: &mut Context<Self>| this.at(At::Main, |s| s.refresh(cx));
                if this.update(cx, refresh).is_err() {
                    return;
                }
            }
        })
        .detach();
        let (requests, mut asked) = mcp::requests();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(request) = asked.recv().await {
                let done = cx.update(|window, cx| {
                    crate::commands::run(&this, &request.tool, &request.arguments, window, cx)
                });
                let answer = done.unwrap_or_else(|_| Err("The window is closed".into()));
                let _ = request.reply.send(answer);
            }
        })
        .detach();
        // Closing the window releases the view, and then it is too late for the other. Quitting does not release it.
        cx.on_release(|this, _| this.end()).detach();
        cx.on_app_quit(|this, _| {
            this.end();
            async {}
        })
        .detach();

        let records = Records::open(&start.config.device);
        let mut station = Self {
            texts: HashMap::from([
                ("Call", String::new()),
                ("Name", String::new()),
                ("Grid", String::new()),
                ("Satellite", String::new()),
                ("Comment", String::new()),
                ("Search", String::new()),
                (quick_log::LINE, String::new()),
                (quick_log::TYPED, String::new()),
                (quick_log::MHZ, String::new()),
                (quick_log::MODE, String::new()),
                (catalog::FIND, String::new()),
                (address::FIND, String::new()),
                (shared::FIND, String::new()),
                ("Sent", "59".into()),
                ("Received", "59".into()),
                ("Callsign", String::new()),
                (own::NEW, String::new()),
                (own::OF_CONTACT, String::new()),
                ("Grid locator", String::new()),
                ("Height, m", String::new()),
                (cards::OWN[0].0, String::new()),
                (cards::OWN[1].0, String::new()),
                (cards::OWN[2].0, String::new()),
                (cards::OWN[3].0, String::new()),
                (cards::NAME, String::new()),
                (cards::WORDS, String::new()),
                (cards::COLOR, String::new()),
                (passes::TICKS, String::new()),
                (schedule::PLANS, String::new()),
                (schedule::DATE, String::new()),
                (schedule::START, String::new()),
                (schedule::LENGTH, String::new()),
                (schedule::FREQUENCY, String::new()),
                (layouts::NAME, String::new()),
                (sound::SPEAKER, String::new()),
                (sound::SPEAKER_NAME, String::new()),
                (sound::MICROPHONE, String::new()),
                (sound::MICROPHONE_NAME, String::new()),
                (transmit::TEXT, String::new()),
                (transmit::SHIFT, String::new()),
                (transmit::SEND_MHZ, String::new()),
                (correct::KNOWN, String::new()),
                (qo100::LNB, qo100::USUAL_LNB.into()),
                ("Folder", "Perfect SDR".into()),
                ("Server address", "https://".into()),
                ("Server user", String::new()),
                (sync::PASSWORD, String::new()),
                ("Sync folder", String::new()),
                (transceiver::ADDRESS, String::new()),
                (transceiver::USER, String::new()),
                (transceiver::PASSWORD, String::new()),
            ]),
            opens_full: start.config.main.as_ref().is_some_and(|p| p.full),
            config: start.config,
            written: None,
            samples: start.samples,
            radios: Vec::new(),
            receivers: Vec::new(),
            choice: Choice::default(),
            audio: None,
            audio_error: None,
            output: Output::default(),
            player: Player::default(),
            silent: start.mute,
            screen: Screen::Receive,
            phone: Phone::default(),
            tablet: Tablet::default(),
            tabs: HashMap::new(),
            layout: Layout::Stacked,
            maximized: None,
            step: 12.5e3,
            dialog: None,
            page: "Station",
            menu: None,
            popup: None,
            search: Search::default(),
            hint: None,
            on: on_at_start().collect(),
            unfolded: HashSet::from(["Mode", "Filter", "Noise reduction"]),
            notice: None,
            sticks: sticks(),
            open_themes: false,
            open_log: false,
            open_report: None,
            open_recordings: false,
            photo: false,
            pictures: Default::default(),
            recording: [None; 2],
            tests: Default::default(),
            values: HashMap::from([
                (Slider::Reduction, 45.0),
                (Slider::Blanker, 30.0),
                (Slider::Notch, 0.0),
                (Slider::Floor, 50.0),
                (Slider::Contrast, 50.0),
                (Slider::Microphone, 50.0),
                (Slider::PassTime, 50.0),
                (Slider::Main, 100.0),
            ]),
            editing: None,
            options: HashMap::from([
                ("Delay", "Normal"),
                (sound::LOW_CUT, "Off"),
                (sound::HIGH_CUT, "Off"),
                ("Orbit data", "Daily"),
                ("Lowest pass", "0°"),
                ("Propagation data", "By itself"),
                ("Map band", "20 m"),
                (passes::REMIND, "10 min"),
                (passes::RECORD_AS, "Sound"),
                (schedule::MODE, "NFM"),
                (schedule::RECORD, "Sound"),
                (schedule::REPEAT, "Once"),
                ("Audio format", "FLAC"),
                (rewind::KEEP, "1 min"),
                (rewind::LEAD, "5 s"),
                (transmit::LONGEST, "3 min"),
                (transmit::SPEED, "20 wpm"),
                (transmit::WAY, transmit::SAME),
                (sync::PLACE, sync::HERE),
                (transceiver::WAY, transceiver::HAMLIB),
                (transceiver::FOLLOW, "Off"),
                ("AGC", "Medium"),
                ("Bandwidth", "Automatic"),
                ("Smoothing", "Medium"),
                ("Level range", "90 dB"),
                ("Speed", "Normal"),
                ("Resolution", "Medium"),
                ("Theme", themes::DEFAULT),
                (
                    cards::DESIGN,
                    themes::keep(&crate::card::built_in()[0].name),
                ),
                ("Signal display", FROM_THEME),
                ("Window", "Blackman-Harris"),
                ("Hours ahead", "6 h"),
                ("Satellites shown", "All"),
                ("Band", "All"),
                ("Contact mode", "All"),
                ("Card state", "All"),
                (own::LOGGED_AS, "All"),
                (crate::records::PILE, "To make"),
            ]),
            choices: HashMap::new(),
            records,
            shared: Sync::default(),
            updates: Updates::new(),
            transceiver: Transceiver::default(),
            cards: Cards::default(),
            own: Owns::default(),
            contacts: Vec::new(),
            contact: 0,
            changing: None,
            memories: Vec::new(),
            memory: None,
            question: None,
            file_wish: None,
            #[cfg(target_os = "ios")]
            choosing: None,
            defaults: Defaults::default(),
            history: Vec::new(),
            sky: Sky::new(),
            catalog: Catalog::default(),
            finder: Finder::default(),
            directory: Directory::default(),
            streets: Streets::default(),
            propagation: Propagation::new(),
            transponder: Transponder::default(),
            scan: Scan::new(),
            tracked: 0,
            was_up: true,
            went_to: None,
            pass: 0,
            watch: Watch::default(),
            schedule: Schedule::default(),
            scrolled: Scrolled::default(),
            typing: Typing::default(),
            entry: String::new(),
            places: Rc::default(),
            measuring: Measuring::default(),
            dragging: None,
            swiped: None,
            pinched: false,
            stopped: None,
            wants_keyboard: false,
            window: (1440.0, 900.0),
            windows: HashMap::new(),
            again: HashSet::new(),
            monitors: Vec::new(),
            inside: None,
            front: None,
            // The name of this device has to be kept from the first start on.
            unsaved: true,
            #[cfg(target_os = "linux")]
            picture: None,
            scroll: 0.0,
            ticks: 0,
            focus,
            server: None,
            menu_ticks: Vec::new(),
            copy: None,
            port: start.mcp.unwrap_or(mcp::PORT),
            requests,
            remote: false,
        };
        station.prepare_scan();
        station.reload_cards();
        station.defaults = station.defaults();
        station.restore();
        station.start_sound();
        station.load_accounts();
        station.follow_journal();
        station.list_records();
        if start.mcp.is_some() || station.config.mcp {
            station.serve(true);
        }
        for (name, radio) in ADDRESSES.into_iter().zip(&station.config.radios) {
            station.texts.insert(name, radio.address.clone());
        }
        // The name of an older version for the same thing. Its "Line" was only there because nobody had chosen.
        if let Some(old) = station.config.view.remove("Style").filter(|s| s != "Line") {
            station.config.view.insert("Signal display".into(), old);
        }
        themes::reload();
        if let Some(name) = station.config.view.get("Theme") {
            themes::choose(name);
        }
        for problem in themes::problems() {
            log::warn!(target: "theme", "{problem}");
        }
        for name in VIEW_OPTIONS {
            let kept = station.config.view.get(name);
            if let Some(value) = Self::entries(name)
                .iter()
                .find(|e| kept.is_some_and(|k| k == *e))
            {
                station.options.insert(name, value);
            }
        }
        let kept = &station.config.view;
        station.on.extend(
            VIEW_SWITCHES
                .into_iter()
                .filter(|s| kept.get(*s).is_some_and(|v| v == "true")),
        );
        // Connecting notes the receivers that are there by then.
        let (kept, layout) = (station.config.receivers.clone(), station.layout);
        let wanted = start.asked || station.is_on("Start with the program");
        for device in start.connect.iter().filter(|_| wanted) {
            station.connect(*device);
        }
        station.reopen(&kept);
        if layout != Layout::Stacked {
            station.layout = layout;
        }
        station.notice = None;
        // The samples are for trying and for pictures.
        if !start.samples {
            station.tell_about_reports();
        }
        if start.samples && start.connect.is_empty() {
            station.connect_samples();
        }
        station.sync();
        station
    }

    /// Two radios that make up their signals.
    pub fn connect_samples(&mut self) {
        self.connect(SAMPLES);
        self.add_receiver(SAMPLES, 145.825e6);
        self.connect(SAMPLES + 1);
        if let [first, second, ..] = &mut self.receivers[..] {
            (first.volume, second.volume) = (62.0, 30.0);
            second.muted = true;
        }
        self.select(0);
    }

    /// Zooming with two fingers and chosen files.
    #[cfg(target_os = "ios")]
    fn follow_ipad(&mut self, cx: &mut Context<Self>) {
        if self.ticks == 1 && !self.text("Sync folder").is_empty() {
            crate::ios::reopen_folder();
        }
        for event in crate::ios::events() {
            match event {
                crate::ios::Event::Pinch(place, factor) => self.pinch(place, factor),
                crate::ios::Event::Chosen(path) => self.chosen(path),
                crate::ios::Event::Reopened(path) => self.use_sync_folder(&path),
                crate::ios::Event::Microphone => self.speak(),
                crate::ios::Event::Problem(problem) => self.say(problem),
            }
            cx.notify();
        }
    }

    /// Fetches what is new; runs about 40 times a second.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.ticks += 1;
        #[cfg(target_os = "ios")]
        self.follow_ipad(cx);
        self.follow_menus(cx);
        if let Some(text) = self.copy.take() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.say("Copied");
        }
        for radio in &mut self.radios {
            radio.follow();
            let mut scope = radio.scope.borrow_mut();
            match &mut radio.source {
                Source::Live { engine, .. } => {
                    self.scan
                        .share(radio.device, radio.searching, engine.take_spectra())
                        .into_iter()
                        .for_each(|frame| {
                            self.transponder.look_closer(radio.device, &frame);
                            scope.push(frame);
                        });
                }
                // Three ticks are a little more than the time of one row.
                Source::Sample { step }
                    if radio.running
                        && !radio.searching
                        && self
                            .ticks
                            .is_multiple_of(scope.row_time().as_millis() as u64 / 23) =>
                {
                    *step += 1;
                    let frame = sample::frame(radio.center, *step);
                    self.transponder.look_closer(radio.device, &frame);
                    scope.push_row(frame);
                }
                Source::Sample { .. } => {}
            }
        }
        for index in 0..self.radios.len() {
            self.stay_with_owner(self.radios[index].device);
        }
        self.follow_past();
        self.follow_sound();
        self.follow_player();
        self.follow_test();
        for index in 0..self.radios.len() {
            // Another receiver is heard now, or none.
            if self.left(self.radios[index].device).is_none() {
                self.radios[index].left = None;
            }
        }
        for index in 0..self.receivers.len() {
            let now = self.fraction(self.level(&self.receivers[index]));
            let rx = &mut self.receivers[index];
            rx.peak = now.max(rx.peak - 0.002);
        }
        if self.notice.as_ref().is_some_and(|n| self.ticks > n.1 + 160) {
            self.notice = None;
        }
        // Not in the first seconds, when every radio is still connecting.
        if self.ticks > 200 {
            self.hand_over_sound();
        }
        // These go on while another screen is open.
        self.at(At::On(Screen::Scan), Self::follow_scan);
        self.at(At::On(Screen::Satellites), Self::follow_satellites);
        self.at(At::On(Screen::Receive), Self::follow_transceiver);
        self.at(At::On(Screen::Satellites), Self::note_transponder);
        self.at(At::On(self.talking_screen()), Self::follow_transponder);
        self.follow_propagation(cx);
        self.follow_cards(cx);
        if self.ticks.is_multiple_of(20) {
            self.follow_themes();
            self.follow_updates(cx);
        }
        if std::mem::take(&mut self.open_themes) {
            match themes::prepare_folder() {
                Ok(folder) => files::show(&folder, cx),
                Err(e) => self.complain("files", e),
            }
        }
        if std::mem::take(&mut self.open_log)
            && let Some(file) = self.log_file()
        {
            files::show(&file, cx);
        }
        if let Some(wish) = self.file_wish.take() {
            self.choose_file(wish, cx);
        }
        if self.ticks.is_multiple_of(80) {
            self.follow_records();
            self.follow_sync();
            self.share_designs();
            self.follow_journal();
        }
        if let Some(page) = self.shared.open.take() {
            cx.open_url(&page);
        }
        if std::mem::take(&mut self.open_recordings) {
            let folder = match self.screen {
                Screen::Sstv => crate::sstv::folder().unwrap_or_default(),
                _ => self.recordings_folder(),
            };
            match std::fs::create_dir_all(&folder) {
                Ok(()) => files::show(&folder, cx),
                Err(e) => self.complain("files", format!("{}: {e}", folder.display())),
            }
        }
        let photo = std::mem::take(&mut self.photo);
        if photo && cfg!(target_os = "linux") {
            #[cfg(target_os = "linux")]
            self.save_screenshot(cx);
        }
        for news in std::mem::take(&mut self.watch.news) {
            cx.show_system_notification(news);
        }
        self.follow_recordings();
        self.follow_phone();
        self.follow_pictures(cx);
        self.arrange_windows(cx);
        // Whatever changed, by whichever way, is on the disk within two seconds, also if the app is killed then.
        if self
            .ticks
            .is_multiple_of(if self.unsaved { 40 } else { 80 })
        {
            self.unsaved = false;
            self.note_radios();
            self.note_controls();
            self.exchange_settings();
            if self.written.as_ref() != Some(&self.config) {
                self.write();
            }
        }
        if self.opened() == Some(Dialog::Radios) && self.ticks.is_multiple_of(40) {
            self.look_for_sticks();
        }
        if self.ticks.is_multiple_of(2) {
            cx.notify();
        }
    }

    /// Takes the picture that was asked for while this window is drawn.
    pub fn take_picture(&mut self, _window: Option<Module>) {
        #[cfg(target_os = "linux")]
        if self.picture.as_ref().is_some_and(|p| p.0 == _window)
            && let Some((_, trigger)) = self.picture.take()
        {
            trigger.capture_next_frame();
        }
    }

    /// Saves what the main window shows next in the folder for pictures.
    #[cfg(target_os = "linux")]
    fn save_screenshot(&mut self, cx: &mut Context<Self>) {
        let (trigger, picture) = gpui_renderer_wgpu::picture();
        // What was said before does not belong on the picture.
        self.notice = None;
        self.picture = Some((None, trigger));
        let work = cx.background_executor().spawn(async move {
            let picture = picture
                .recv_timeout(Duration::from_secs(4))
                .map_err(|_| "The window draws nothing")??;
            let folder = files::folder(files::Folder::Pictures)?;
            let size = (picture.width, picture.height);
            let file = crate::mcp::encode(picture, size)?;
            let name = format!("Screenshot {} {}", date(), clock_at(now()).replace(':', ""));
            let path = folder.join(format!("{name}.png"));
            perfect_sdr_logbook::write_safely(&path, &file)
                .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
            Ok::<_, String>(path)
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.tell(result.map(|path| format!("Saved: {}", path.display())));
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps orbits, passes and the shift of the receivers up to date.
    fn follow_satellites(&mut self) {
        let now = now();
        self.follow_catalog();
        self.follow_finder();
        self.follow_directory();
        if self.ticks.is_multiple_of(20) || self.ticks == 1 {
            let every = match self.option("Orbit data") {
                "Daily" => Some(86_400.0),
                "Weekly" => Some(7.0 * 86_400.0),
                _ => None,
            };
            let (home, mut wanted) = (self.location(), self.satellites_wanted());
            if !wanted.contains(&self.tracked) {
                wanted.push(self.tracked);
            }
            if self.tablet.on && crate::theme::desk() && self.screen == Screen::Satellites {
                self.load_catalog();
            }
            match self.sky.follow(now, home, &wanted, every) {
                Some(Ok(())) => self.notice = Some(("The orbit data is new".into(), self.ticks)),
                Some(Err(e)) => {
                    log::warn!(target: "satellites", "Orbit data: {e}");
                    self.say(format!("Orbit data: {e}"));
                }
                None => {}
            }
            // Leaves a pass that is over.
            if self.sky.pass(self.pass).is_none_or(|p| p.set < now) {
                let next = self.passes_shown().first().map(|p| p.number);
                self.pass = next.unwrap_or(self.pass);
            }
            let up = self.sky.is_up(self.tracked, now);
            if self
                .went_to
                .as_ref()
                .is_some_and(|w| !self.sky.is_up(w.0, now))
            {
                self.come_from_satellite();
            }
            if up && !self.was_up && self.is_on("Follow receive") {
                self.go_to_satellite();
            }
            self.was_up = up;
        }
        self.correct_doppler(now);
        if self.ticks.is_multiple_of(40) {
            self.follow_passes();
            self.follow_schedule();
        }
    }

    /// The location from the settings, if it makes sense.
    pub fn location(&self) -> Option<Location> {
        let height = self.text("Height, m").trim().replace(',', ".");
        Some(Location {
            height: height
                .parse()
                .ok()
                .filter(|h: &f64| h.abs() < 9000.0)
                .unwrap_or(0.0),
            ..Location::from_grid(self.text("Grid locator"))?
        })
    }

    /// Satellites that are in the list.
    pub fn satellites_wanted(&self) -> Vec<usize> {
        (0..SATELLITES.len())
            .filter(|i| self.has_satellite(*i))
            .collect()
    }

    pub fn update_orbits(&mut self) {
        let wanted = self.satellites_wanted();
        let text = if self.sky.load(now(), &wanted) {
            "Loading the orbit data"
        } else if self.sky.is_refused(now()) {
            crate::orbit_data::REFUSED
        } else {
            "The orbit data is less than two hours old, there is nothing newer yet"
        };
        self.notice = Some((text.into(), self.ticks));
    }

    /// Tunes to what the followed satellite sends, unless a receiver is there already.
    pub fn tune_to_satellite(&mut self) {
        let satellite = &SATELLITES[self.tracked];
        if satellite.channel_at(self.listened_mhz()).is_none()
            && let Some(channel) = satellite.channels.first()
        {
            let hz = (channel.down * 1e6 - self.converter()).round();
            self.jump_with(hz, channel.receive_mode());
        }
    }

    /// Moves the receivers that listen to the followed satellite along with its signal.
    fn correct_doppler(&mut self, now: f64) {
        let satellite = &SATELLITES[self.tracked];
        // A little before it rises the frequency should already be right. Further below, somebody else may be there.
        let view = self
            .sky
            .view(self.tracked, now)
            .filter(|v| v.elevation > -5.0 && self.is_on("Doppler"));
        let mut changed = false;
        let beacon: Vec<_> = self
            .receivers
            .iter()
            .map(|r| self.beacon_shift(r))
            .collect();
        for (rx, beacon) in self.receivers.iter_mut().zip(beacon) {
            let shift = beacon.unwrap_or_else(|| {
                view.filter(|_| satellite.channel_at(rx.frequency / 1e6).is_some())
                    .map_or(0.0, |v| v.doppler(rx.frequency).round())
            });
            changed |= rx.shift != shift;
            rx.shift = shift;
        }
        if changed {
            for radio in self.radios.iter().filter(|r| !r.searching) {
                if let (Source::Live { engine, .. }, Some(rx)) =
                    (&radio.source, self.audible(radio.device))
                {
                    engine.set_picture_channel(self.picture_channel(radio));
                    engine.set_frequency(rx.received());
                }
            }
        }
    }

    /// Length of the level bar for a level above the noise.
    pub fn fraction(&self, level: Option<(f32, f32)>) -> f32 {
        level.map_or(0.0, |(_, above)| ((above + 8.0) / 78.0).clamp(0.01, 1.0))
    }

    pub fn is_on(&self, name: &str) -> bool {
        match name {
            "Peak hold" => self.config.peak_hold,
            "Signal names" => self.config.names,
            "Show info buttons" => self.config.help,
            "Control through MCP" => self.server.is_some(),
            _ if RECORDINGS.contains(&name) => {
                (0..RECORDINGS.len()).any(|i| RECORDINGS[i] == name && self.recording[i].is_some())
            }
            _ => self.on.contains(name),
        }
    }

    pub fn toggle(&mut self, name: &'static str) {
        if self.open_part(name) {
            return;
        }
        let on = !self.is_on(name);
        if let Some(index) = RECORDINGS.iter().position(|r| *r == name) {
            if on {
                self.start_recording(index);
            } else {
                self.stop_recording(index);
            }
            return;
        }
        match name {
            "Control through MCP" => {
                self.serve(on);
                self.config.mcp = self.server.is_some();
                self.save();
            }
            "Peak hold" => self.config.peak_hold = on,
            "Signal names" => self.config.names = on,
            "Show info buttons" => {
                self.config.help = on;
                self.hint = None;
            }
            _ => {
                if on {
                    self.on.insert(name);
                } else {
                    self.on.remove(name);
                }
            }
        }
        self.unsaved = true;
        if name == passes::EVERY {
            self.forget_ticks();
        }
        if matches!(
            name,
            "Reduction" | "Blanker" | "Notch" | "Reconnect by itself"
        ) {
            self.sync();
        }
        if VIEW_SWITCHES.contains(&name) {
            self.config.view.insert(name.into(), on.to_string());
            self.save();
        }
        // Without this the orbits of a list would only come with the next look for new ones.
        if on && SATELLITES.iter().any(|s| s.list == name) && self.option("Orbit data") != "By hand"
        {
            let wanted = self.satellites_wanted();
            self.sky.load(now(), &wanted);
        }
    }

    /// Where recordings are saved: the folder of the settings, inside the music folder unless it says where it is.
    pub fn recordings_folder(&self) -> PathBuf {
        files::desktop(Folder::Music)
            .unwrap_or_default()
            .join(self.text("Folder").trim())
    }

    /// Records the radio of the selected receiver, until it is stopped or that radio stops.
    pub fn start_recording(&mut self, index: usize) {
        // A radio that jumps around has nothing to record. On a signal it stays there.
        if let Some(device) = self.current().map(|r| r.device) {
            self.leave_scan_for(device, "because its radio is recorded");
            // The sound of the receiver is only there with its band.
            if index == 0 && self.left(device).is_some() {
                if let Some(radio) = self.radio_mut(device) {
                    radio.left = None;
                }
                self.sync();
            }
        }
        let folder = self.recordings_folder();
        let format = match self.option("Audio format") {
            "WAV" => Format::Wav,
            _ => Format::Flac,
        };
        let problem = match self.current() {
            Some(radio) if !radio.running => "The radio is stopped, there is nothing to record",
            Some(Radio {
                device,
                source: Source::Live { engine, .. },
                ..
            }) => {
                let _ = engine.take_record_error();
                match index {
                    0 => engine.record_sound(Some((folder, format))),
                    _ => engine.record_signal(Some(folder)),
                }
                self.recording[index] = Some(*device);
                return;
            }
            Some(_) => "Sample radios have nothing to record",
            None => "There is no radio to record",
        };
        self.notice = Some((problem.into(), self.ticks));
    }

    pub fn stop_recording(&mut self, index: usize) {
        let Some(device) = self.recording[index].take() else {
            return;
        };
        if let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source) {
            match index {
                0 => engine.record_sound(None),
                _ => engine.record_signal(None),
            }
        }
        let folder = self.recordings_folder();
        self.notice = Some((format!("Saved in {}", folder.display()), self.ticks));
    }

    /// What is written at the end of the names of new recordings of this radio.
    pub fn label_recordings(&self, device: usize, label: &str) {
        if let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source) {
            engine.label_recordings(label);
        }
    }

    /// What of this radio is being recorded, in words.
    pub fn recorded(&self, device: usize) -> Option<&'static str> {
        match self.recording.map(|r| r == Some(device)) {
            [true, true] => Some("Recording audio and spectrum"),
            [true, false] => Some("Recording audio"),
            [false, true] => Some("Recording spectrum"),
            _ => None,
        }
    }

    pub fn is_recording(&self, device: usize) -> bool {
        self.recording.contains(&Some(device))
    }

    /// Ends the recordings of radios that are gone or stopped, and tells if one failed.
    fn follow_recordings(&mut self) {
        for index in 0..RECORDINGS.len() {
            let Some(device) = self.recording[index] else {
                continue;
            };
            let radio = self.radio(device).filter(|r| r.running);
            match radio.map(|r| &r.source) {
                Some(Source::Live { engine, .. }) => {
                    if let Some(error) = engine.take_record_error() {
                        self.stop_recording(index);
                        self.complain("recording", format!("Not recorded: {error}"));
                    }
                }
                _ => self.stop_recording(index),
            }
        }
    }

    /// Files being recorded now: which of [`RECORDINGS`], the device and what the engine says about it.
    pub fn recordings(&self) -> impl Iterator<Item = (&'static str, usize, &Recorded)> {
        self.radios.iter().flat_map(|radio| {
            let files = match &radio.source {
                Source::Live { status, .. } => [&status.sound_file, &status.signal_file],
                Source::Sample { .. } => [&None, &None],
            };
            RECORDINGS
                .into_iter()
                .zip(files)
                .filter_map(|(name, file)| Some((name, radio.device, file.as_ref()?)))
        })
    }

    /// The tone the notch removes in Hz; 0 if it finds whistles by itself.
    pub fn notch_frequency(&self) -> f32 {
        self.value(Slider::Notch) * 50.0
    }

    /// Filter, gain control and what is done against noise, for the engine.
    pub fn processing(&self, rx: &Receiver) -> Processing {
        Processing {
            width: Some(rx.width * 1e3),
            agc: match self.option("AGC") {
                "Off" => Agc::Off,
                "Fast" => Agc::Fast,
                "Slow" => Agc::Slow,
                _ => Agc::Medium,
            },
            reduction_db: self
                .is_on("Reduction")
                .then(|| self.value(Slider::Reduction) * 0.3),
            // From 20 times as strong as usual down to twice.
            blanker: self
                .is_on("Blanker")
                .then(|| 20.0 * 0.1f32.powf(self.value(Slider::Blanker) / 100.0)),
            notch: self.is_on("Notch").then(|| match self.notch_frequency() {
                0.0 => Notch::Auto,
                hz => Notch::At(hz),
            }),
        }
    }

    /// Whether other programs can control the app.
    pub fn serves(&self) -> bool {
        self.server.is_some()
    }

    /// Starts or stops the server that lets other programs on this computer control the app.
    fn serve(&mut self, on: bool) {
        self.server = None;
        // Several tests at once would want the same port, which the real app may have too.
        if on && !cfg!(test) {
            match mcp::Server::start(self.port, self.requests.clone()) {
                Ok(server) => self.server = Some(server),
                Err(e) => self.complain("mcp", format!("MCP on port {}: {e}", self.port)),
            }
        }
    }

    /// Reads the themes again if a file has changed.
    pub fn follow_themes(&mut self) {
        if let Some(problems) = themes::reload() {
            let all = themes::problems();
            // The changed files first, then what else is wrong with the theme in use.
            let rest = all.into_iter().filter(|p| !problems.contains(p));
            let all: Vec<String> = problems.iter().cloned().chain(rest).collect();
            if all.is_empty() {
                self.notice = Some(("The themes were read again".into(), self.ticks));
            }
            self.tell_theme_problems(all);
        }
    }

    fn tell_theme_problems(&mut self, problems: Vec<String>) {
        for problem in &problems {
            log::warn!(target: "theme", "{problem}");
        }
        if let Some(first) = problems.first() {
            let more = match problems.len() - 1 {
                0 => String::new(),
                n => format!(" (and {n} more)"),
            };
            self.notice = Some((format!("Theme: {first}{more}"), self.ticks));
        }
    }

    /// How the spectrum is drawn now.
    pub fn signal_style(&self) -> Signal {
        match self.option("Signal display") {
            "Line" => Signal::Trace,
            "Glow" => Signal::Glow,
            "3D" => Signal::Ridge,
            "Bars" => Signal::Bars,
            "Filled" => Signal::Filled,
            "Colored" => Signal::Colored,
            _ => theme().signal,
        }
    }

    pub fn option(&self, name: &str) -> &'static str {
        match name {
            "Colors" => self.config.palette.label(),
            "Theme" => themes::chosen(),
            _ => self.options.get(name).copied().unwrap_or(""),
        }
    }

    pub fn set_option(&mut self, name: &'static str, value: &'static str) {
        if name == cards::DESIGN {
            self.leave_design();
        }
        match Palette::ALL
            .into_iter()
            .find(|p| name == "Colors" && p.label() == value)
        {
            Some(palette) => {
                self.config.palette = palette;
                self.save();
            }
            None if name == "Theme" => {
                self.config.view.insert(name.into(), value.into());
                self.save();
                themes::choose(value);
                self.tell_theme_problems(themes::problems());
            }
            None => {
                self.options.insert(name, value);
                self.unsaved = true;
            }
        }
        if VIEW_OPTIONS.contains(&name) {
            self.config.view.insert(name.into(), value.into());
            self.save();
        }
        match name {
            "Speed" => {
                let time = self.row_time();
                self.radios
                    .iter()
                    .for_each(|r| r.scope.borrow_mut().set_row_time(time));
                self.transponder.near.borrow_mut().set_row_time(time);
            }
            "AGC" | rewind::KEEP | rewind::LEAD => self.sync(),
            cards::DESIGN => self.fill_card_fields(),
            "Bandwidth" | "Resolution" | "Window" => {
                self.sync();
                if self.radios.iter().all(Radio::is_sample) {
                    self.notice = Some((
                        format!("{name}: sample signals always look the same"),
                        self.ticks,
                    ));
                }
            }
            _ => {}
        }
    }

    /// Time between two rows of the waterfall.
    pub fn row_time(&self) -> Duration {
        match self.option("Speed") {
            "Slow" => ROW_TIME * 2,
            "Fast" => ROW_TIME * 2 / 3,
            _ => ROW_TIME,
        }
    }

    pub fn pull(&mut self, pull: Pull) {
        self.dragging = Some(Drag::Border(pull));
    }

    /// The border that is being dragged.
    pub fn pulled(&self) -> Option<Border> {
        match self.dragging {
            Some(Drag::Border(pull)) => Some(pull.border),
            _ => None,
        }
    }

    pub fn show(&mut self, screen: Screen) {
        self.close_card_editor();
        // A computer has the transmitter beside the waterfall.
        let sends = desk() && screen == Screen::Transmit;
        let screen = if sends { Screen::Receive } else { screen };
        self.screen = screen;
        if screen == Screen::Cards {
            self.fill_card_fields();
        }
        self.leave_page();
        self.popup = None;
        self.menu = None;
        self.hint = None;
        self.editing = None;
        self.entry.clear();
        if sends {
            self.open_beside(beside::SEND);
        }
    }

    pub fn tab(&self) -> &'static str {
        self.tabs.get(&self.screen).copied().unwrap_or("Home")
    }

    pub fn open_settings(&mut self, page: &'static str) {
        self.close_card_editor();
        self.page = page;
        self.dialog = Some(Dialog::Settings);
    }

    pub fn close_dialog(&mut self) {
        // It was opened from there.
        self.directory.open = false;
        self.dialog = (self.dialog == Some(Dialog::Reports)).then_some(Dialog::Settings);
        self.question = None;
        self.end_change();
    }

    pub fn save(&mut self) {
        self.note_radios();
        self.note_controls();
        self.exchange_settings();
        self.write();
    }

    fn write(&mut self) {
        if let Err(e) = config::save(&self.config) {
            log::error!(target: "settings", "{e}");
            self.notice = Some((e, self.ticks + 240));
        }
        self.written = Some(self.config.clone());
    }

    /// Opens the receivers as they were when the app was closed, on the radios that are there again.
    fn reopen(&mut self, kept: &[Heard]) {
        let there = |device: usize| self.radio(device).is_some();
        let kept: Vec<&Heard> = kept.iter().filter(|k| there(k.radio)).collect();
        let is_kept = |device: usize| kept.iter().any(|k| k.radio == device);
        let mut receivers: Vec<Receiver> = kept
            .iter()
            .take(MAX_RECEIVERS)
            .map(|k| {
                let mode = Mode::from_engine(k.mode);
                Receiver {
                    width: k.width.clamp(0.2, mode.widest()),
                    squelch: k.squelch,
                    output: k.output,
                    muted: k.muted,
                    waiting: k.waiting,
                    before: k.marks.iter().find_map(|m| qo100::Before::parse(m)),
                    ..Receiver::new(k.radio, k.frequency, mode, k.volume)
                }
            })
            .collect();
        // Radios that had none keep the one they got when they were connected.
        receivers.extend(
            std::mem::take(&mut self.receivers)
                .into_iter()
                .filter(|r| !is_kept(r.device)),
        );
        receivers.truncate(MAX_RECEIVERS);
        self.receivers = receivers;
        self.choose_as_kept(&kept);
        for (device, frequency) in self
            .radios
            .iter()
            .filter_map(|r| Some((r.device, self.audible(r.device)?.frequency)))
            .collect::<Vec<_>>()
        {
            if let Some(radio) = self.radio_mut(device) {
                radio.center = frequency;
            }
        }
    }

    /// Keeps everything that is not in a file yet and completes the files, because the app closes.
    fn end(&mut self) {
        (self.editing, self.dragging) = (None, None);
        self.save();
        // Quitting does not drop the engines.
        (0..RECORDINGS.len()).for_each(|i| self.stop_recording(i));
        self.keep_unfinished_pictures(None);
        self.radios.clear();
        self.transceiver.close();
    }

    /// Notes the real radios and their receivers in the settings.
    fn note_radios(&mut self) {
        // Radios that were left out of this start, because others were asked for, keep their receivers.
        let old = std::mem::take(&mut self.config.receivers);
        let now = self.receivers.iter().enumerate();
        let tuned = |r: &Receiver| match self.borrowed(r) {
            Some(stay) => (stay.frequency, stay.mode, stay.width),
            None => (r.frequency, r.mode, r.width),
        };
        let open = now.filter(|(_, r)| r.device < SAMPLES).map(|(i, r)| Heard {
            radio: r.device,
            frequency: tuned(r).0,
            mode: tuned(r).1.demodulation(),
            width: tuned(r).2,
            volume: r.volume,
            squelch: r.squelch,
            output: r.output,
            // What a recording mutes comes back when it ends, also by closing the app.
            muted: r.muted && !self.player.has_silenced(r.id),
            waiting: r.waiting,
            selected: i == self.selected_on(Screen::Receive),
            marks: self.marks_to_keep(r),
        });
        self.config.receivers = config::receivers_to_keep(old, open.collect(), |radio| {
            self.config.radios[radio].connected && self.radio(radio).is_none()
        });
        for (device, name) in ADDRESSES.into_iter().enumerate() {
            let address = self.text(name).trim().to_string();
            self.config.radios[device].address = address;
            if let Some(rx) = self.receivers.iter().find(|r| r.device == device) {
                let (frequency, mode, width) = match self.borrowed(rx) {
                    Some(stay) => (stay.frequency, stay.mode, stay.width),
                    None => (rx.frequency, rx.mode, rx.width),
                };
                let radio = &mut self.config.radios[device];
                radio.frequency = frequency;
                radio.volume = rx.volume;
                radio.squelch = rx.squelch;
                radio.output = rx.output;
                radio.width = width;
                radio.mode = mode.demodulation();
            }
            let span = self.span_to_keep(device);
            if let Some(connected) = self.radios.iter().find(|r| r.device == device) {
                let radio = &mut self.config.radios[device];
                (radio.gain, radio.span) = (connected.gain, span.unwrap_or(connected.span));
            }
        }
    }

    pub fn text(&self, name: &str) -> &str {
        self.texts.get(name).map_or("", String::as_str)
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    /// Whether something is being typed or dragged.
    pub fn is_busy(&self) -> bool {
        self.editing.is_some() || self.dragging.is_some()
    }

    /// Shows a radio on the network in the list of radios without connecting it, if there is a place for it.
    pub fn offer_radio(&mut self, address: &str) {
        let known = (0..SAMPLES).any(|d| config::is_same(self.address(d), address));
        let free = |d: &usize| self.radio(*d).is_none() && self.address(*d).is_empty();
        if let Some(device) = (0..SAMPLES).find(free).filter(|_| !known) {
            self.config.radios[device] = config::Remembered {
                address: address.into(),
                ..Default::default()
            };
            self.texts.insert(ADDRESSES[device], address.into());
        }
    }

    /// Looks which sticks are plugged in.
    pub fn look_for_sticks(&mut self) {
        self.sticks = sticks();
    }

    /// Connects a stick on USB or a server, in the place it had before if there was one.
    pub fn connect_address(&mut self, address: &str) {
        let free = |d: &usize| self.radio(*d).is_none();
        let place = (0..SAMPLES)
            .find(|d| config::is_same(self.address(*d), address))
            .or_else(|| (0..SAMPLES).find(|d| free(d) && self.address(*d).is_empty()))
            .or_else(|| (0..SAMPLES).rev().find(free));
        let Some(device) = place else {
            return;
        };
        if !config::is_same(self.address(device), address) {
            self.config.radios[device] = Default::default();
            self.texts.insert(ADDRESSES[device], address.to_string());
        }
        self.connect(device);
    }

    /// Address of a real radio, empty for the others.
    pub fn address(&self, device: usize) -> &str {
        match device {
            PLAYED => &self.player.address,
            _ => ADDRESSES
                .get(device)
                .map_or("", |name| self.text(name).trim()),
        }
    }

    pub fn radio(&self, device: usize) -> Option<&Radio> {
        self.radios.iter().find(|r| r.device == device)
    }

    pub fn radio_mut(&mut self, device: usize) -> Option<&mut Radio> {
        self.radios.iter_mut().find(|r| r.device == device)
    }

    /// Radio of the selected receiver.
    pub fn current(&self) -> Option<&Radio> {
        self.radio(self.receiver()?.device)
    }

    /// Hands the state of the controls to the engines, which ignore what they already have.
    pub fn sync(&self) {
        for radio in &self.radios {
            let Source::Live {
                engine,
                status,
                side,
            } = &radio.source
            else {
                continue;
            };
            engine.set_correction(self.correction(radio.device));
            engine.set_reconnect(self.is_on("Reconnect by itself"));
            let Some(rx) = self.audible(radio.device) else {
                engine.set_volume(0.0);
                continue;
            };
            engine.set_picture_mode(self.picture_mode());
            engine.set_picture_channel(self.picture_channel(radio));
            self.send_history(engine);
            engine.set_mode(rx.mode.demodulation());
            engine.set_processing(self.processing(rx));
            match self.option("Bandwidth") {
                "0.96 MHz" => engine.set_sample_rate(960_000, false),
                "1.92 MHz" => engine.set_sample_rate(1_920_000, false),
                "2.4 MHz" => engine.set_sample_rate(2_400_000, false),
                _ => engine.set_sample_rate(2_400_000, true),
            }
            // While it scans, `scan.rs` moves it.
            let left = radio.left == Some(rx.id);
            if !radio.searching && !left {
                engine.set_frequency(rx.received());
            }
            engine.set_analysis(
                match self.option("Resolution") {
                    "Low" => 4096,
                    "High" => 16384,
                    _ => 8192,
                },
                match self.option("Window") {
                    "Hann" => Shape::Hann,
                    "Flat top" => Shape::FlatTop,
                    _ => Shape::BlackmanHarris,
                },
            );
            let away = radio.searching || self.scan.is_quiet(radio.device);
            let quiet = self.silent || rx.muted || away || left;
            engine.set_volume(if quiet { 0.0 } else { rx.volume / 100.0 });
            if let Some(side) = side {
                side.set([Ear::Both, Ear::Left, Ear::Right][rx.output]);
            }
            let steps = status.receiver.as_ref().map_or(29, |r| r.gain_count);
            engine.set_gain(match (radio.gain / 100.0 * steps as f32).round() as usize {
                0 => Gain::Auto,
                step => Gain::Step(step - 1),
            });
            let squelch = rx.squelch;
            engine.set_squelch((squelch > 0.0).then(|| (squelch * 0.8 - 80.0).round()));
        }
    }

    pub fn connect(&mut self, device: usize) {
        // The made-up radios are there to show the app. The first real one takes their place.
        if device < SAMPLES
            && !self.address(device).is_empty()
            && self.radios.iter().all(Radio::is_sample)
        {
            self.radios.clear();
            self.receivers.clear();
            self.layout = Layout::Stacked;
        }
        let slot = (0..theme().radios.len()).find(|s| self.radios.iter().all(|r| r.slot != *s));
        let Some(slot) = slot.filter(|_| self.radio(device).is_none()) else {
            return;
        };
        // A server serves one program at a time, so a second connection would wait forever.
        let same = |d: &usize| {
            *d != device
                && !self.address(device).is_empty()
                && config::is_same(self.address(*d), self.address(device))
        };
        if let Some(known) = (0..SAMPLES).find(same).filter(|_| device < SAMPLES) {
            // It was typed in once more. The first one has its settings, so that one is used.
            self.config.radios[device] = Default::default();
            self.texts.insert(ADDRESSES[device], String::new());
            if self.radio(known).is_some() {
                self.notice = Some(("This radio is already connected".into(), self.ticks));
            } else {
                self.connect(known);
            }
            return;
        }
        // Two stations at once are only noise, so the first one keeps the sound.
        let muted = device < SAMPLES
            && self
                .receivers
                .iter()
                .any(|r| r.device < SAMPLES && !r.muted);
        let mut scope = Scope::new();
        scope.set_row_time(self.row_time());
        let (source, frequency, mode, volume) = match DEVICES[device].sample {
            Some(frequency) => {
                // Fill the waterfall, so that it looks as after a while.
                for step in 0..400 {
                    scope.push_row(sample::frame(frequency, step));
                }
                (Source::Sample { step: 400 }, frequency, Mode::Nfm, 55.0)
            }
            None => {
                let address = self.address(device).to_string();
                if address.is_empty() {
                    self.edit(ADDRESSES[device]);
                    return;
                }
                let c = self.config.radios.get(device).unwrap_or(&self.player.start);
                let mode = Mode::from_engine(c.mode);
                let settings = Settings {
                    sample_rate: 2_400_000,
                    mode: c.mode,
                    volume: 0.0,
                    ..Default::default()
                };
                let (engine, sound) = Engine::start(settings);
                let side = self.audio.as_ref().map(|audio| audio.add(sound));
                engine.set_frequency(c.frequency);
                engine.set_correction(c.ppm);
                engine.set_reconnect(self.is_on("Reconnect by itself"));
                engine.connect(&address);
                let mut status = engine.status();
                // Not a real band yet, so that the first one counts as a new one.
                status.settings.center = 0.0;
                let source = Source::Live {
                    engine,
                    status,
                    side,
                };
                (source, c.frequency, mode, c.volume)
            }
        };
        let label = if usb::is_address(self.address(device)) {
            "RTL-SDR stick"
        } else {
            DEVICES[device].name
        };
        if let Some(kept) = self.config.radios.get_mut(device) {
            kept.connected = true;
        }
        self.radios.push(Radio {
            device,
            label,
            slot,
            source,
            center: frequency,
            span: match self
                .config
                .radios
                .get(device)
                .map(|r| qo100::kept_span(r.span))
            {
                Some(Some(kept)) => kept.clamp(SPANS[0], SPANS[SPANS.len() - 1]),
                _ => DEVICES[device].span,
            },
            around: Cell::new(frequency),
            running: true,
            searching: false,
            left: None,
            worked: false,
            gain: match DEVICES[device].sample {
                Some(_) => 58.0,
                None => self.config.radios.get(device).map_or(0.0, |r| r.gain),
            },
            scope: Rc::new(RefCell::new(scope)),
        });
        if self.receivers.len() < MAX_RECEIVERS {
            self.receivers
                .push(Receiver::new(device, frequency, mode, volume));
            let index = self.receivers.len() - 1;
            self.choose_receiver(index);
            let rx = &mut self.receivers[index];
            (rx.muted, rx.waiting) = (muted, muted);
            if let Some(kept) = self.config.radios.get(device) {
                (rx.squelch, rx.output) = (kept.squelch, kept.output);
                if (0.2..=rx.mode.widest()).contains(&kept.width) {
                    rx.width = kept.width;
                }
            }
            if muted {
                self.notice = Some((
                    "This radio starts muted, the first one keeps the sound".into(),
                    self.ticks,
                ));
            }
        }
        self.maximized = None;
        if self.radios.len() > 2 {
            self.layout = Layout::Grid;
        }
        self.sync();
        self.save();
    }

    pub fn disconnect(&mut self, device: usize) {
        self.keep_unfinished_pictures(Some(device));
        self.note_radios();
        if let Some(kept) = self.config.radios.get_mut(device) {
            kept.connected = false;
        }
        self.radios.retain(|r| r.device != device);
        self.receivers.retain(|r| r.device != device);
        self.maximized = None;
        self.menu = None;
        self.sync();
        self.save();
    }

    pub fn set_running(&mut self, device: usize, running: bool) {
        let address = self.address(device).to_string();
        let Some(radio) = self.radio_mut(device).filter(|r| r.running != running) else {
            return;
        };
        radio.running = running;
        if let Source::Live { engine, status, .. } = &mut radio.source {
            if running {
                engine.connect(&address)
            } else {
                engine.disconnect()
            }
            *status = engine.status();
        }
    }

    pub fn any_running(&self) -> bool {
        self.radios.iter().any(|r| r.running)
    }

    pub fn toggle_all(&mut self) {
        let running = !self.any_running();
        let devices: Vec<usize> = self.radios.iter().map(|r| r.device).collect();
        devices
            .into_iter()
            .for_each(|d| self.set_running(d, running));
    }

    /// Starts or stops the radio of the selected receiver.
    pub fn toggle_radio(&mut self) {
        if let Some((device, running)) = self.current().map(|r| (r.device, r.running)) {
            self.set_running(device, !running);
        }
    }

    /// Gives the sound to a radio that works, if the one that has it does not.
    fn hand_over_sound(&mut self) {
        let worked = |device: usize| self.radio(device).is_some_and(|r| r.worked);
        let states: Vec<Hearing> = self
            .receivers
            .iter()
            .filter(|r| r.device < SAMPLES)
            .map(|r| Hearing {
                muted: r.muted,
                waiting: r.waiting,
                worked: worked(r.device),
            })
            .collect();
        let Some(next) = next_to_hear(&states) else {
            return;
        };
        let real = self.receivers.iter_mut().filter(|r| r.device < SAMPLES);
        for (index, rx) in real.enumerate() {
            if index == next {
                rx.set_muted(false);
            } else if !rx.muted {
                // It must not join in when its radio answers after all.
                (rx.muted, rx.waiting) = (true, true);
            }
        }
        self.notice = Some((
            "The first radio does not answer, so another one has the sound".into(),
            self.ticks,
        ));
        self.sync();
    }

    pub fn toggle_mute(&mut self) {
        if let Some(rx) = self.receiver_mut() {
            rx.set_muted(!rx.muted);
        }
        self.sync();
    }

    pub fn start_contact(&mut self) {
        // What is heard through the satellite is not on the frequency of the radio in the hand.
        if let Some(satellite) = self.heard_through() {
            self.quick_through(satellite);
        }
        if desk() && self.screen == Screen::Receive {
            self.show(Screen::Receive);
            self.open_beside(beside::LOG);
        } else {
            self.show_with_receiver(Screen::Logbook);
        }
        if self.tablet.on {
            self.edit(quick_log::LINE);
        } else {
            self.edit("Call");
        }
    }

    pub fn select(&mut self, index: usize) {
        self.choose_receiver(index);
        self.play_selected();
        self.come_back();
        self.entry.clear();
        self.sync();
    }

    /// Selects a receiver of this radio, unless one is selected already.
    pub fn select_radio(&mut self, device: usize) -> Result<(), String> {
        if self.receiver().is_none_or(|r| r.device != device) {
            let index = self.receivers.iter().position(|r| r.device == device);
            self.select(index.ok_or("This radio has no receiver")?);
        }
        Ok(())
    }

    pub fn add_receiver(&mut self, device: usize, frequency: f64) {
        self.menu = None;
        if self.receivers.len() < MAX_RECEIVERS && self.radio(device).is_some() {
            // The side stays if the radio has no receiver at the moment.
            let kept = self.config.radios.get(device).map_or(0, |r| r.output);
            let output = self.audible(device).map_or(kept, |r| r.output);
            self.receivers.push(Receiver {
                output,
                ..Receiver::new(device, frequency, Mode::Nfm, 50.0)
            });
            self.choose_receiver(self.receivers.len() - 1);
            self.tune(frequency);
            self.sync();
        }
    }

    /// 0 both ears, 1 left, 2 right. All receivers of a radio share its one sound, so they change
    /// together: otherwise a row could say "Both" while the radio plays on one side.
    pub fn set_output(&mut self, index: usize, output: usize) {
        let device = self.receivers[index].device;
        for rx in self.receivers.iter_mut().filter(|r| r.device == device) {
            rx.output = output;
        }
        self.sync();
    }

    pub fn close_receiver(&mut self, index: usize) {
        self.note_radios();
        self.leave_receiver(index);
        self.end_visit(index);
        self.receivers.remove(index);
        self.sync();
    }

    /// Tunes the selected receiver and moves the picture if the frequency would be outside.
    pub fn tune(&mut self, frequency: f64) {
        self.menu = None;
        if self.is_on("Frequency lock") {
            self.notice = Some(("The frequency is locked".into(), self.ticks));
            return;
        }
        let Some(device) = self.receiver().map(|r| r.device) else {
            return;
        };
        self.leave_scan(device);
        let limits = match self.radio(device).map(|r| &r.source) {
            Some(Source::Live { status, .. }) if device != PLAYED => {
                let known = status.receiver.as_ref().map(|r| r.range);
                let (lowest, highest) = known.unwrap_or(RANGE);
                lowest..=highest
            }
            _ => 1e5..=6e9,
        };
        if !limits.contains(&frequency.round()) {
            let led = self.radio(device).is_some_and(Radio::is_led_by_others);
            let words = match led {
                true => format!(
                    "Only {:.3} to {:.3} MHz can be received here now. The owner of this radio or another listener decides \
                     about its band",
                    limits.start() / 1e6,
                    limits.end() / 1e6
                ),
                false => format!("This radio cannot tune to {:.4} MHz", frequency / 1e6),
            };
            self.notice = Some((words, self.ticks));
            return;
        }
        let frequency = frequency.round();
        let index = self.selected();
        self.leave_transponder(index, frequency);
        self.receivers[index].frequency = frequency;
        if self.is_in_band(device, frequency, self.receivers[index].mode) {
            self.play_selected();
        } else if !self.make_room(index) {
            // The radio has to move, and it follows what is heard.
            self.receivers[index].played = next_number();
        }
        self.come_back();
        if let Some(radio) = self.radio_mut(device)
            && (frequency - radio.center).abs() > radio.span * 0.48
        {
            radio.center = frequency;
            radio.fit();
        }
        self.sync();
    }

    /// Moves the band so that it holds this receiver, which is only there for pictures, and also the one that is heard.
    /// Returns whether that is possible.
    fn make_room(&self, index: usize) -> bool {
        let rx = &self.receivers[index];
        let Some(radio) = self.radio(rx.device) else {
            return false;
        };
        let Some(heard) = self.audible(rx.device).filter(|r| r.id != rx.id) else {
            return false;
        };
        if self.place() != Screen::Sstv || radio.is_recording() || radio.left.is_some() {
            return false;
        }
        let Source::Live { engine, status, .. } = &radio.source else {
            return false;
        };
        let rate = radio.rate();
        let both = [rx, heard].map(|r| (r.received(), r.mode.demodulation()));
        let limits = status.receiver.as_ref().map_or(RANGE, |r| r.range);
        let center = band_with(both.map(|(hz, mode)| (hz, rate * 0.46 - mode.bandwidth() / 2.0)))
            .map(|(low, high)| status.settings.center.clamp(low, high))
            .map(|hz| possible_center(hz.clamp(limits.0, limits.1), rate))
            .filter(|center| both.iter().all(|r| is_received(r.0, *center, rate, r.1)));
        if let Some(center) = center {
            engine.set_center(center);
        }
        center.is_some()
    }

    /// Tunes a receiver of this radio: the selected one, else its first, else a new one.
    pub fn tune_radio(&mut self, device: usize, frequency: f64) {
        if self.receiver().is_none_or(|r| r.device != device) {
            match self.receivers.iter().position(|r| r.device == device) {
                Some(index) => self.choose_receiver(index),
                None => return self.add_receiver(device, frequency),
            }
        }
        self.tune(frequency);
    }

    /// Tunes the selected receiver, also if another radio shows this frequency already. Without any receiver, a radio that
    /// shows it gets one.
    pub fn jump(&mut self, frequency: f64) {
        let frequency = self.at_radio(frequency);
        let shown = |r: &&Radio| (frequency - r.center).abs() < r.span / 2.0;
        let selected = self.receiver().map(|r| r.device);
        let Some(device) = selected.or_else(|| Some(self.radios.iter().find(shown)?.device)) else {
            return;
        };
        let before = self.receiver().map(|r| (r.frequency, r.mode, r.width));
        self.tune_radio(device, frequency);
        if let Some(before) = before.filter(|b| b.0 != frequency) {
            self.history.retain(|h| h.0 != frequency && h.0 != before.0);
            self.history.insert(0, before);
            self.history.truncate(8);
        }
    }

    /// Goes back to a frequency, and listens to it as before.
    pub fn go_back_to(&mut self, (frequency, mode, width): (f64, Mode, f64)) {
        self.jump_with(frequency, mode);
        if let Some(rx) = self.receiver_mut().filter(|r| r.frequency == frequency) {
            rx.width = width;
        }
        self.sync();
    }

    /// Tunes and sets the mode, unless the frequency cannot be reached.
    pub fn jump_with(&mut self, frequency: f64, mode: Mode) {
        self.close_over();
        self.jump(frequency);
        if self.receiver().is_some_and(|r| r.frequency == frequency) {
            self.set_mode(mode);
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if self.test_mode().is_some() {
            return self.set_test_mode(mode);
        }
        if let Some(rx) = self.receiver_mut() {
            rx.mode = mode;
            rx.width = mode.width();
        }
        self.play_selected();
        self.sync();
    }

    /// Moves to the next multiple of the step.
    pub fn nudge(&mut self, steps: f64) {
        let Some(rx) = self.receiver() else { return };
        // The usual steps are wider than the stations there.
        let step = match self.shows_qo100() {
            true => self.step.min(rx.mode.raster()),
            false => self.step,
        };
        let current = rx.frequency / step;
        let base = if steps > 0.0 {
            (current + 1e-6).floor()
        } else {
            (current - 1e-6).ceil()
        };
        self.tune((base + steps) * step);
    }

    pub fn zoom(&mut self, device: usize, direction: i32) {
        let frequency = self
            .receiver()
            .filter(|r| r.device == device)
            .map(|r| r.frequency);
        if let Some(radio) = self.radio_mut(device) {
            let rate = radio.rate();
            radio.span = if direction < 0 {
                SPANS
                    .into_iter()
                    .rfind(|s| *s < radio.span)
                    .unwrap_or(SPANS[0])
            } else {
                let wider = SPANS.into_iter().find(|s| *s > radio.span);
                wider.map_or(rate, |s| s.min(rate))
            };
            if let Some(frequency) = frequency.filter(|_| direction < 0) {
                radio.center = frequency;
            }
            radio.fit();
        }
    }

    /// Radios on the screen and in how many columns.
    pub fn arrangement(&self) -> (Vec<&Radio>, usize) {
        let here = |r: &&Radio| !self.is_out(Module::Radio(r.device));
        if self.screen != Screen::Receive || self.phone.on {
            return (self.current().into_iter().filter(here).collect(), 1);
        }
        let shown: Vec<&Radio> = match (self.maximized, self.layout) {
            (Some(device), _) => self.radio(device).into_iter().collect(),
            (None, Layout::One) => self.current().into_iter().collect(),
            _ => self.radios.iter().collect(),
        };
        let shown: Vec<&Radio> = shown.into_iter().filter(here).collect();
        let columns = match self.layout {
            Layout::SideBySide => shown.len().max(1),
            Layout::Grid if shown.len() > 1 => 2,
            _ => 1,
        };
        (shown, columns)
    }

    pub fn marks(&self, device: usize) -> Vec<Mark> {
        let all = self
            .receivers
            .iter()
            .enumerate()
            .filter(|(_, r)| r.device == device);
        all.map(|(i, r)| Mark {
            number: i + 1,
            frequency: r.received(),
            edges: r.edges(),
            selected: i == self.selected(),
        })
        .collect()
    }

    /// Level of a receiver's channel and its distance to the noise in dB.
    pub fn level(&self, rx: &Receiver) -> Option<(f32, f32)> {
        let radio = self.radio(rx.device).filter(|r| r.running)?;
        let (low, high) = rx.edges();
        radio
            .scope
            .borrow()
            .level(rx.received() + low, rx.received() + high)
    }

    // Sliders

    pub fn value(&self, slider: Slider) -> f32 {
        match slider {
            Slider::Width => self
                .receiver()
                .map_or(0.0, |r| (r.width / r.mode.widest() * 100.0) as f32),
            Slider::Volume => self.receiver().map_or(0.0, |r| r.volume),
            Slider::RowVolume(index) => self.receivers.get(index).map_or(0.0, |r| r.volume),
            Slider::Squelch => self.receiver().map_or(0.0, |r| r.squelch),
            Slider::Gain => self.current().map_or(0.0, |r| r.gain),
            Slider::Position => self.played_part(),
            Slider::Zoom => self.zoom_part(),
            Slider::Speed => self.speed_part(),
            _ => self.values.get(&slider).copied().unwrap_or(0.0),
        }
    }

    pub fn set_value(&mut self, slider: Slider, value: f32) {
        let index = if let Slider::RowVolume(index) = slider {
            index
        } else {
            self.selected()
        };
        // On the iPad the moment goes along with the time until it is moved.
        self.tablet.ahead |= slider == Slider::PassTime;
        match slider {
            Slider::Width => {
                if let Some(rx) = self.receivers.get_mut(index) {
                    rx.width =
                        ((value as f64 / 100.0 * rx.mode.widest() * 10.0).round() / 10.0).max(0.2);
                }
            }
            Slider::Volume | Slider::RowVolume(_) => {
                if let Some(rx) = self.receivers.get_mut(index) {
                    rx.volume = value;
                }
            }
            Slider::Squelch => {
                if let Some(rx) = self.receivers.get_mut(index) {
                    rx.squelch = value;
                }
            }
            Slider::Gain => {
                let device = self.receiver().map(|r| r.device);
                if let Some(radio) = device.and_then(|d| self.radio_mut(d)) {
                    radio.gain = value;
                }
            }
            Slider::Position => self.play_from_part(value),
            Slider::Zoom => self.zoom_to_part(value),
            Slider::Speed => self.set_speed_part(value),
            _ => {
                self.values.insert(slider, value);
            }
        }
        self.unsaved = true;
        self.sync();
    }

    pub fn grab(&mut self, slider: Slider, position: Point<Pixels>) {
        self.dragging = Some(Drag::Slider(slider));
        self.slide(slider, position);
    }

    fn slide(&mut self, slider: Slider, position: Point<Pixels>) {
        let place = self.places.borrow().get(&Place::Slider(slider)).copied();
        if let Some(place) = place.filter(|p| p.size.width > px(0.0)) {
            let part = ((position.x - place.origin.x) / place.size.width).clamp(0.0, 1.0);
            let percent = part * 100.0;
            self.set_value(
                slider,
                match slider {
                    // A percent of an hour is too much.
                    Slider::Position => percent,
                    _ => percent.round(),
                },
            );
        }
    }

    // Mouse in the spectrum

    /// Whether the position is on an edge of the selected channel.
    pub fn on_edge(&self, device: usize, position: Point<Pixels>) -> bool {
        self.is_near_edge(device, position, 5.0)
    }

    /// The same with another distance, in pixels.
    pub fn is_near_edge(&self, device: usize, position: Point<Pixels>, reach: f64) -> bool {
        let (Some(rx), Some(radio)) = (
            self.receiver().filter(|r| r.device == device),
            self.radio(device),
        ) else {
            return false;
        };
        let scope = radio.scope.borrow();
        let Some((hz, true)) = scope.frequency_at(position, radio.center, radio.span) else {
            return false;
        };
        let reach = radio.span / f32::from(scope.bounds.size.width).max(1.0) as f64 * reach;
        let edges = rx.edges();
        [edges.0, edges.1]
            .iter()
            .any(|e| *e != 0.0 && (rx.received() + e - hz).abs() < reach)
    }

    pub fn frequency_at(&self, device: usize, position: Point<Pixels>) -> Option<f64> {
        let radio = self.radio(device)?;
        let hz = radio
            .scope
            .borrow()
            .frequency_at(position, radio.center, radio.span)?
            .0;
        // Fine enough for every mode, coarse enough to hit a channel.
        let mode = self.receiver().filter(|r| r.device == device);
        let fine = mode.map_or(2.5e3, |r| r.mode.raster());
        let raster = match radio.span {
            span if span > 1e6 && fine == 2.5e3 => 25e3,
            _ => fine,
        };
        // Where the converter has drifted, the station is still on its own frequency.
        let hz = hz - self.drift_at(device, hz);
        Some((hz / raster).round() * raster)
    }

    /// What a click here would listen to.
    pub fn aim(&self, device: usize, position: Point<Pixels>) -> Option<Aim> {
        let radio = self.radio(device)?;
        let scope = radio.scope.borrow();
        let elsewhere = scope.on_axis(position) || scope.on_level_scale(position);
        let held = self.dragging.is_some() || self.on_edge(device, position);
        if elsewhere || held || self.is_on("Frequency lock") {
            return None;
        }
        self.aim_at(device, self.frequency_at(device, position)?)
    }

    /// The channel that would be heard after tuning this radio to a frequency.
    pub fn aim_at(&self, device: usize, frequency: f64) -> Option<Aim> {
        let on = |r: &&Receiver| r.device == device;
        // The same one that `tune_radio` takes.
        let rx = self.receiver().filter(on);
        let rx = rx.or_else(|| self.receivers.iter().find(on));
        let edges = match rx {
            Some(rx) => rx.edges(),
            None if self.receivers.len() < MAX_RECEIVERS => {
                Receiver::new(device, frequency, Mode::Nfm, 0.0).edges()
            }
            None => return None,
        };
        let shift = match self.drift_at(device, frequency) {
            0.0 => rx.map_or(0.0, |r| r.shift),
            drift => drift,
        };
        Some(Aim {
            frequency: frequency + shift,
            edges,
        })
    }

    /// The receiver of this radio that is silent because another part of the band is shown.
    pub fn left(&self, device: usize) -> Option<&Receiver> {
        let left = self.radio(device)?.left?;
        self.audible(device).filter(|r| r.id == left)
    }

    /// The radio goes back to the selected receiver, if it was left.
    fn come_back(&mut self) {
        let Some((id, device)) = self.receiver().map(|r| (r.id, r.device)) else {
            return;
        };
        if let Some(radio) = self.radio_mut(device).filter(|r| r.left == Some(id)) {
            radio.left = None;
        }
    }

    /// Whether the strip below the waterfall of this device is being dragged.
    pub fn drags_navigator(&self, device: usize) -> bool {
        matches!(self.dragging, Some(Drag::Navigator(d, _)) if d == device)
    }

    fn navigator_at(&self, device: usize, position: Point<Pixels>) -> Option<f64> {
        let place = self
            .places
            .borrow()
            .get(&Place::Navigator(device))
            .copied()?;
        let radio = self.radio(device)?;
        let part = f64::from(
            f32::from(position.x - place.origin.x) / f32::from(place.size.width).max(1.0),
        )
        .clamp(0.0, 1.0);
        Some(radio.around.get() + (part - 0.5) * radio.span * AROUND)
    }

    /// Shows another part of the band. A real radio moves there, its receivers stay on their frequencies.
    fn move_center(&mut self, device: usize, position: Point<Pixels>, beside: f64) {
        let (Some(hz), Some(radio)) = (self.navigator_at(device, position), self.radio(device))
        else {
            return;
        };
        // Every move interrupts the reception for a moment, so not for each pixel.
        let least = radio.rate() / 50.0;
        self.show_center(device, ((hz - beside) / 5e3).round() * 5e3, least);
    }

    /// Shows the band around this frequency. A real radio moves if it has to, by at least so many Hz; else the picture
    /// stays inside of what it receives. Its receivers keep their frequencies. If the one that is heard does not fit into
    /// the new band, it is silent until the band is back. While its sound is recorded, the band stays around it.
    pub fn show_center(&mut self, device: usize, center: f64, least: f64) {
        let locked = self.is_on("Center lock");
        if self.radio(device).is_none() {
            return;
        }
        if locked {
            self.notice = Some(("The center is locked".into(), self.ticks));
            return;
        }
        self.leave_scan(device);
        let recorded = self.recording[0] == Some(device);
        let heard = self.audible(device).map(|r| (r.id, r.received(), r.mode));
        let Some(radio) = self.radio_mut(device) else {
            return;
        };
        let center = center.max(radio.span / 2.0);
        radio.center = center;
        if radio.is_recording() {
            // It has no other band to show.
            radio.fit();
            return;
        }
        let (rate, span) = (radio.rate(), radio.span);
        let Source::Live { engine, status, .. } = &radio.source else {
            return;
        };
        let room = ((rate - span) / 2.0).max(0.0);
        let band = status.settings.center;
        let limits = status.receiver.as_ref().map_or(RANGE, |r| r.range);
        let fits = |new: f64| heard.is_none_or(|h| is_received(h.1, new, rate, h.2.demodulation()));
        let reach = heard.map(|h| (h.1, rate * 0.46 - h.2.demodulation().bandwidth() / 2.0));
        let possible = |hz: f64| possible_center(hz.clamp(limits.0, limits.1), rate);
        let new = possible(band_for((center - room, center + room), band, reach));
        let mut stopped = false;
        let new = match (recorded && !fits(new), reach) {
            (true, Some((hz, reach))) => {
                stopped = true;
                // One Hz less, because it is rounded.
                let near = possible(new.clamp(hz - reach + 1.0, hz + reach - 1.0));
                if fits(near) { near } else { band }
            }
            _ => new,
        };
        let left = heard.filter(|_| !fits(new)).map(|h| h.0);
        if (new - band).abs() < least && left == radio.left {
            radio.fit();
        } else {
            engine.set_center(new);
            if left.is_some() {
                // The engine always listens somewhere; there it does not move the band when something is changed.
                engine.set_frequency(new);
            }
            radio.left = left;
            if stopped {
                radio.center = center.clamp(new - room, new + room);
            }
            self.sync();
        }
        if stopped {
            let words = "The sound is recorded, so the radio stays near its receiver";
            self.notice = Some((words.into(), self.ticks));
        }
    }

    /// Takes hold of the bright part of the strip, or brings it to the pointer.
    pub fn grab_navigator(&mut self, device: usize, position: Point<Pixels>) {
        let (Some(hz), Some(radio)) = (self.navigator_at(device, position), self.radio(device))
        else {
            return;
        };
        let beside = hz - radio.center;
        if beside.abs() <= radio.span / 2.0 {
            self.dragging = Some(Drag::Navigator(device, beside));
        } else {
            self.dragging = Some(Drag::Navigator(device, 0.0));
            self.move_center(device, position, 0.0);
        }
    }

    pub fn press(&mut self, device: usize, position: Point<Pixels>, clicks: usize) {
        if self
            .radio(device)
            .is_some_and(|r| r.scope.borrow().on_axis(position))
        {
            if clicks == 2 {
                self.config.sizes.remove("spectrum");
                self.save();
            } else {
                self.dragging = Some(Drag::Axis(device));
            }
            return;
        }
        if self
            .radio(device)
            .is_some_and(|r| r.scope.borrow().on_level_scale(position))
        {
            self.dragging = Some(Drag::Level(device, position.y, self.value(Slider::Floor)));
            return;
        }
        if let Some(time) = self.shown_time(device).filter(|_| {
            self.radio(device)
                .is_some_and(|r| r.scope.borrow().on_time_scale(position))
        }) {
            self.dragging = Some(Drag::Time(device, position.y, time));
            return;
        }
        if self.grab_box(device, position) {
            self.dragging = Some(Drag::Box);
        } else if self.on_edge(device, position) {
            self.dragging = Some(Drag::Edge(device));
        } else if let Some(hz) = self.frequency_at(device, position) {
            self.tune_radio(device, hz);
        }
    }

    pub fn hold_bar(&mut self, name: &'static str, y: Pixels) {
        self.dragging = Some(Drag::Scroll(name, y, self.scroll_place(name)));
    }

    pub fn open_menu(&mut self, device: usize, position: Point<Pixels>) {
        if let Some(frequency) = self.frequency_at(device, position) {
            let radio = self.radio(device);
            self.menu = Some(Menu {
                device,
                frequency,
                position,
                time: radio.and_then(|r| r.scope.borrow().time_at(position)),
            });
        }
    }

    pub fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.dragging.is_none() {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.released();
            return;
        }
        self.drag_to(event.position);
        cx.notify();
    }

    /// What is held follows the mouse or the finger.
    pub fn drag_to(&mut self, position: Point<Pixels>) {
        let Some(drag) = self.dragging else { return };
        match drag {
            Drag::Slider(slider) => self.slide(slider, position),
            Drag::Box => self.pull_box(position),
            Drag::Part => self.drag_part(position),
            Drag::Scroll(name, from, place) => self.pull_bar(name, place, position.y - from),
            Drag::Level(_, from, floor) => {
                let moved = f32::from(position.y - from);
                self.set_value(
                    Slider::Floor,
                    (floor + moved * 0.55).round().clamp(0.0, 100.0),
                );
            }
            Drag::Globe(from) => {
                self.drag_globe(position - from);
                self.dragging = Some(Drag::Globe(position));
            }
            Drag::Navigator(device, beside) => self.move_center(device, position, beside),
            Drag::Time(device, from, time) => self.drag_time(device, time, position.y - from),
            Drag::Border(pull) => self.move_border(pull, position),
            Drag::Axis(device) => {
                let bounds = self.radio(device).map(|r| r.scope.borrow().bounds);
                if let Some(bounds) = bounds.filter(|b| b.size.height > px(0.0)) {
                    let part = (position.y - bounds.origin.y) / bounds.size.height;
                    self.config
                        .sizes
                        .insert("spectrum".into(), part.clamp(0.12, 0.85));
                }
            }
            Drag::Edge(device) => {
                let hz = self
                    .radio(device)
                    .and_then(|r| r.scope.borrow().frequency_at(position, r.center, r.span));
                if let (Some((hz, _)), Some(rx)) = (hz, self.receiver_mut()) {
                    let one_sided = matches!(rx.mode, Mode::Usb | Mode::Lsb);
                    let width =
                        (hz - rx.received()).abs() / 1e3 * if one_sided { 1.0 } else { 2.0 };
                    // Steps of 0.1 kHz where the filters are narrow.
                    let steps = if rx.mode.widest() > 6.0 { 2.0 } else { 10.0 };
                    rx.width = ((width * steps).round() / steps).clamp(0.2, rx.mode.widest());
                }
                self.unsaved = true;
                self.sync();
            }
        }
    }

    pub fn hold_globe(&mut self, position: Point<Pixels>) {
        self.dragging = Some(Drag::Globe(position));
    }

    /// Something on a card is in the hand.
    pub fn hold_part(&mut self) {
        self.dragging = Some(Drag::Part);
    }

    pub fn released(&mut self) {
        match self.dragging.take() {
            Some(Drag::Border(_) | Drag::Axis(_)) => self.save(),
            Some(Drag::Box) => self.drop_box(),
            Some(Drag::Part) => self.drop_part(),
            // The sound follows when the waterfall is where it should be.
            Some(Drag::Time(device, ..)) => {
                let time = self.radio(device).and_then(|r| r.scope.borrow().past());
                self.rewind(device, time);
            }
            _ => {}
        }
    }

    /// Device whose waterfall is being moved through the time.
    pub fn dragged_time(&self) -> Option<usize> {
        match self.dragging {
            Some(Drag::Time(device, ..)) => Some(device),
            _ => None,
        }
    }

    pub fn scroll_steps(&mut self, delta: &ScrollDelta) -> f64 {
        self.scroll += match delta {
            ScrollDelta::Lines(lines) => (lines.y + lines.x) / LINES_PER_NOTCH,
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y + pixels.x) / 30.0,
        };
        let steps = self.scroll.trunc();
        self.scroll -= steps;
        steps as f64
    }

    // Keyboard

    pub fn edit(&mut self, field: &'static str) {
        self.show_field(field);
        self.editing = Some(field);
        self.wants_keyboard = true;
    }

    fn edit_key(&mut self, field: &'static str, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        self.unsaved |= !cards::TYPED.contains(&field);
        if quick_log::FIELDS.contains(&field) {
            let paste = key.modifiers.secondary(cx) && key.key == "v";
            return self.quick_key(field, key, paste.then(|| copied(cx)).flatten(), cx);
        }
        let there = self.form_fields();
        let text = self.texts.entry(field).or_default();
        let mut typed = None;
        if key.modifiers.secondary(cx) {
            if key.key == "v" {
                typed = copied(cx);
            }
        } else {
            match key.key.as_str() {
                "enter" => {
                    self.editing = None;
                    match field {
                        _ if FORM.contains(&field) => self.save_contact(),
                        "Memory name" => self.rename_memory(),
                        own::NEW => self.add_typed_callsign(),
                        address::FIND => self.find_address(),
                        crate::phone::NEW | crate::phone::PORT => self.connect_typed(),
                        layouts::NAME => self.save_typed_layout(),
                        cards::NAME => self.card_name_typed(),
                        _ if schedule::FIELDS.contains(&field) => self.add_typed_plan(),
                        transmit::TEXT => self.send_morse(),
                        _ if let Some(device) = ADDRESSES.iter().position(|a| *a == field) => {
                            self.connect(device)
                        }
                        _ => {}
                    }
                    return;
                }
                "tab" if let Some(place) = FORM.iter().position(|f| *f == field) => {
                    let place = there.iter().position(|f| *f == FORM[place]).unwrap_or(0);
                    let count = there.len();
                    let step = if key.modifiers.shift { count - 1 } else { 1 };
                    self.editing = Some(there[(place + step) % count]);
                }
                "tab" if let Some(place) = schedule::FIELDS.iter().position(|f| *f == field) => {
                    let count = schedule::FIELDS.len();
                    let step = if key.modifiers.shift { count - 1 } else { 1 };
                    self.editing = Some(schedule::FIELDS[(place + step) % count]);
                }
                "escape" if self.changing.is_some() && FORM.contains(&field) => {
                    self.editing = None;
                    self.clear_form();
                    return;
                }
                "escape" | "tab" => self.editing = None,
                "backspace" => {
                    text.pop();
                }
                _ => typed = key.key_char.clone(),
            }
        }
        if let Some(typed) = typed {
            text.extend(typed.chars().filter(|c| !c.is_control()));
            if matches!(
                field,
                "Call" | "Callsign" | "Grid" | "Grid locator" | "Mode" | own::NEW
            ) {
                *text = perfect_sdr_logbook::capitals(text);
            }
        }
        if cards::TYPED.contains(&field) {
            self.card_typed(field);
        }
    }

    pub fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        cx.notify();
        if self.search.is_open() {
            return self.search_key(event, cx);
        }
        if event.keystroke.key == "k" && event.keystroke.modifiers.secondary(cx) {
            return self.open_search(cx);
        }
        // Both also while a callsign is typed.
        let pressed = event.keystroke.key.as_str();
        if pressed == "escape" && self.is_speaking() {
            return self.toggle_speaking();
        }
        if pressed == "enter" && event.keystroke.modifiers.secondary(cx) && self.can_send_here() {
            return self.send_or_stop();
        }
        if let Some(field) = self.editing {
            return self.edit_key(field, event, cx);
        }
        if self.cards.open && self.dialog.is_none() && self.hint.is_none() {
            return self.card_key(event, cx);
        }
        let key = &event.keystroke;
        if key.modifiers.secondary(cx) {
            if key.key == "l" {
                self.start_contact();
            }
            return;
        }
        if key.key == "escape" {
            self.entry.clear();
            if self.changes_radio() {
                return self.end_change();
            }
            if self.hint.take().is_none()
                && self.menu.take().is_none()
                && self.popup.take().is_none()
                && !self.tablet.close()
                && !self.leave_signal()
                && !(self.dialog.is_none() && self.clear_box())
            {
                self.close_dialog();
            }
            return;
        }
        if self.dialog.is_some() {
            return;
        }
        if self.quick_begins(key) {
            self.edit(quick_log::LINE);
            return self.edit_key(quick_log::LINE, event, cx);
        }
        // Digits are only typed where they can be seen.
        let typing = self.is_out(Module::Controls)
            || (self.screen == Screen::Receive && self.is_on("Controls"))
            || self.shows_qo100();
        match key.key.as_str() {
            "up" => self.nudge(1.0),
            "down" => self.nudge(-1.0),
            "left" => self.jump_back(),
            "right" => self.jump_ahead(),
            "end" => self.go_live(),
            "tab" if !self.receivers.is_empty() => {
                self.select((self.selected() + 1) % self.receivers.len())
            }
            "m" => self.toggle_mute(),
            "space" => self.toggle_radio(),
            "enter" => {
                if let Ok(mhz) = self.entry.parse::<f64>() {
                    self.tune(self.at_radio(mhz * 1e6));
                }
                self.entry.clear();
            }
            "backspace" => {
                self.entry.pop();
            }
            _ if !typing => {}
            _ => match key.key_char.as_deref() {
                Some(c)
                    if c.len() == 1
                        && c.as_bytes()[0].is_ascii_digit()
                        && self.entry.len() < 10 =>
                {
                    self.entry.push_str(c)
                }
                Some("." | ",") if !self.entry.is_empty() && !self.entry.contains('.') => {
                    self.entry.push('.')
                }
                _ => {}
            },
        }
    }

    /// A click handler that changes the station and draws it again.
    pub fn act(
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.editing = None;
            this.popup = None;
            action(this);
            cx.notify();
        })
    }
}

/// Seconds since 1970.
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// UTC as hours, minutes and seconds.
pub fn clock() -> String {
    clock_at(now())
}

pub fn clock_at(time: f64) -> String {
    let seconds = time as u64;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// UTC as year, month and day.
pub fn date() -> String {
    date_at(now())
}

pub fn date_at(time: f64) -> String {
    // Years that start in March put the leap day at the end.
    let days = (time / 86_400.0) as i64 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (
        day - (153 * month + 2) / 5 + 1,
        if month < 10 { month + 3 } else { month - 9 },
    );
    format!(
        "{:04}-{month:02}-{day:02}",
        era * 400 + year + i64::from(month <= 2)
    )
}

/// What decides which receiver has the sound.
struct Hearing {
    muted: bool,
    waiting: bool,
    /// Whether its radio has received anything since it was opened.
    worked: bool,
}

/// The receiver that gets the sound because none of those that have it ever received anything.
///
/// One that was muted by hand stays muted, and so does everything after the audible one was muted by hand.
fn next_to_hear(receivers: &[Hearing]) -> Option<usize> {
    let mut audible = receivers.iter().filter(|r| !r.muted).peekable();
    let wanted = audible.peek().is_some() || receivers.iter().all(|r| r.waiting);
    if !wanted || audible.any(|r| r.worked) {
        return None;
    }
    receivers.iter().position(|r| r.waiting && r.worked)
}

/// Between which frequencies the middle of a band has to be for two receivers, each with its frequency and its reach.
fn band_with(both: [(f64, f64); 2]) -> Option<(f64, f64)> {
    let [a, b] = both;
    // One Hz less, because it is rounded.
    let low = (a.0 - a.1).max(b.0 - b.1) + 1.0;
    let high = (a.0 + a.1).min(b.0 + b.1) - 1.0;
    (low <= high).then_some((low, high))
}

/// Where the middle of the received band goes to contain all middles from `part.0` to `part.1`: as near as possible to
/// where it is, but so that a receiver at `heard.0` with this reach stays in it, if there is such a place.
fn band_for(part: (f64, f64), band: f64, heard: Option<(f64, f64)>) -> f64 {
    let keeps = heard
        .map(|(hz, reach)| (part.0.max(hz - reach), part.1.min(hz + reach)))
        .filter(|(low, high)| low <= high);
    let (low, high) = keeps.unwrap_or(part);
    band.clamp(low, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_to_do_about_a_failed_connection() {
        let lookup =
            "failed to lookup address information: nodename nor servname provided, or not known";
        assert!(advice(lookup).contains("Check the address"));
        assert!(advice("10.0.0.2:1234: Connection refused (os error 61)").contains("rtl_tcp"));
        assert!(advice("10.0.0.2:1234: No route to host (os error 65)").contains("same network"));
        assert!(advice("10.0.0.2:1234: connection timed out").contains("Nothing answers"));
        // What says enough itself stays.
        assert_eq!(
            advice("this is not an rtl_tcp server"),
            "this is not an rtl_tcp server"
        );
    }

    #[test]
    fn a_band_holds_two_receivers_if_they_are_near_enough() {
        assert_eq!(
            band_with([(100.0, 10.0), (110.0, 5.0)]),
            Some((106.0, 109.0))
        );
        assert_eq!(band_with([(100.0, 10.0), (120.0, 5.0)]), None);
    }

    #[test]
    fn the_band_keeps_the_receiver_if_it_can() {
        let heard = Some((100.0, 10.0));
        // It fits already.
        assert_eq!(band_for((95.0, 105.0), 98.0, heard), 98.0);
        // Only as far as needed.
        assert_eq!(band_for((104.0, 114.0), 98.0, heard), 104.0);
        // Coming back, it does not stop where the receiver is still silent.
        assert_eq!(band_for((105.0, 125.0), 120.0, heard), 110.0);
        // Too far away.
        assert_eq!(band_for((130.0, 140.0), 98.0, heard), 130.0);
        assert_eq!(band_for((130.0, 140.0), 135.0, heard), 135.0);
        assert_eq!(band_for((130.0, 140.0), 98.0, None), 130.0);
    }

    #[test]
    fn a_radio_that_works_gets_the_sound() {
        let next = |receivers: &[(bool, bool, bool)]| {
            let receivers: Vec<Hearing> = receivers
                .iter()
                .map(|&(muted, waiting, worked)| Hearing {
                    muted,
                    waiting,
                    worked,
                })
                .collect();
            next_to_hear(&receivers)
        };
        let (dead, alive) = ((false, false, false), (false, false, true));
        let (waits, waits_dead) = ((true, true, true), (true, true, false));
        let by_hand = (true, false, true);
        assert_eq!(next(&[dead, waits_dead, waits]), Some(2));
        assert_eq!(next(&[alive, waits]), None);
        assert_eq!(next(&[dead, waits_dead]), None);
        assert_eq!(next(&[dead, by_hand]), None);
        // The one with the sound was closed.
        assert_eq!(next(&[waits_dead, waits]), Some(1));
        // The one with the sound was muted by hand.
        assert_eq!(next(&[by_hand, waits]), None);
        assert_eq!(next(&[]), None);
    }

    #[test]
    fn knows_the_date() {
        assert_eq!(date_at(0.0), "1970-01-01");
        assert_eq!(date_at(951_782_400.0), "2000-02-29");
        assert_eq!(date_at(1_798_073_157.0), "2026-12-24");
        assert_eq!(clock_at(1_798_073_157.0), "00:45:57");
    }
}
