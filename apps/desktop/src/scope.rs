// SPDX-License-Identifier: MPL-2.0

//! Spectrum and waterfall of one radio.
//!
//! The history is kept as levels and drawn as images of a few rows each. A finished image never changes, so only the
//! newest one has to be sent to the graphics card for a new row. Zooming or other colors draw them again.

mod area;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, Corners, Hsla, PathBuilder, Pixels, Point, RenderImage, SharedString, TextAlign,
    TextRun, Window, fill, font, point, px, rgb, size,
};
use image::{Frame, RgbaImage};
use perfect_sdr_engine::SpectrumFrame;

pub use area::{Area, Spot};

use crate::theme::{clear, hue, small, theme};
use crate::themes::{Signal, blend, mix, version};

/// Width of the level scale and height of the frequency scale.
pub const GUTTER: f32 = 38.0;
const SCALE: f32 = 20.0;
/// Usual part of the height the spectrum takes.
pub const SPECTRUM: f32 = 0.42;
/// Width of the bar that shows the color of each level.
pub const LEVELS: f32 = 46.0;
/// Room for the band plan at the bottom of the spectrum, in dB.
const PLAN: f32 = 12.0;
/// Usual time between two rows of the waterfall, which are one pixel high.
pub const ROW_TIME: Duration = Duration::from_millis(70);
const TILE_ROWS: u64 = 64;
/// Fewer are kept only if the past that can be listened to is shorter than they are.
const MAX_ROWS: usize = 1536;
/// Frames that leave a trace in the spectrum, about two and a half seconds.
const TRACES: usize = 60;
/// Rows in the 3D view, and how much smaller its far end is.
const DEPTH: usize = 220;
const FAR: f32 = 1.4;
/// Part of the height that lies above the ground of the 3D view.
const SKY: f32 = 0.3;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Palette {
    /// The colors that come with the theme.
    Theme,
    Thermal,
    Green,
    Gray,
    Classic,
    Ice,
    Plasma,
    Viridis,
    Rainbow,
}

impl Palette {
    pub const ALL: [Palette; 9] = [
        Palette::Theme,
        Palette::Thermal,
        Palette::Green,
        Palette::Gray,
        Palette::Classic,
        Palette::Ice,
        Palette::Plasma,
        Palette::Viridis,
        Palette::Rainbow,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Palette::Theme => "From theme",
            Palette::Thermal => "Thermal",
            Palette::Green => "Green",
            Palette::Gray => "Gray",
            Palette::Classic => "Classic",
            Palette::Ice => "Ice",
            Palette::Plasma => "Plasma",
            Palette::Viridis => "Viridis",
            Palette::Rainbow => "Rainbow",
        }
    }

    /// Position and color; all but those of a theme start with black.
    fn stops(self) -> &'static [(f32, [f32; 3])] {
        match self {
            Palette::Theme => &[],
            Palette::Thermal => &[
                (0.0, [0.0, 0.0, 0.0]),
                (0.12, [18.0, 6.0, 4.0]),
                (0.32, [92.0, 20.0, 10.0]),
                (0.55, [196.0, 62.0, 14.0]),
                (0.76, [246.0, 160.0, 34.0]),
                (0.9, [255.0, 226.0, 120.0]),
                (1.0, [255.0, 255.0, 240.0]),
            ],
            Palette::Green => &[
                (0.0, [0.0, 0.0, 0.0]),
                (0.14, [4.0, 18.0, 14.0]),
                (0.38, [10.0, 78.0, 54.0]),
                (0.6, [60.0, 148.0, 66.0]),
                (0.8, [206.0, 206.0, 72.0]),
                (1.0, [255.0, 255.0, 232.0]),
            ],
            Palette::Gray => &[
                (0.0, [0.0, 0.0, 0.0]),
                (0.2, [22.0, 22.0, 22.0]),
                (0.6, [140.0, 140.0, 140.0]),
                (1.0, [255.0, 255.0, 255.0]),
            ],
            Palette::Classic => &[
                (0.0, [0.0, 0.0, 0.0]),
                (0.2, [0.0, 14.0, 70.0]),
                (0.42, [0.0, 90.0, 170.0]),
                (0.62, [30.0, 180.0, 130.0]),
                (0.8, [240.0, 220.0, 50.0]),
                (1.0, [255.0, 70.0, 30.0]),
            ],
            Palette::Ice => &[
                (0.0, [0.0, 0.0, 0.0]),
                (0.2, [6.0, 22.0, 52.0]),
                (0.45, [20.0, 84.0, 150.0]),
                (0.7, [80.0, 180.0, 226.0]),
                (0.88, [190.0, 236.0, 250.0]),
                (1.0, [255.0, 255.0, 255.0]),
            ],
            Palette::Plasma => &[
                (0.0, [0.0, 0.0, 0.0]),
                (0.15, [36.0, 6.0, 86.0]),
                (0.38, [128.0, 8.0, 156.0]),
                (0.6, [214.0, 66.0, 104.0]),
                (0.8, [250.0, 152.0, 60.0]),
                (1.0, [255.0, 240.0, 80.0]),
            ],
            Palette::Viridis => &[
                (0.0, [0.0, 0.0, 0.0]),
                (0.15, [52.0, 10.0, 74.0]),
                (0.36, [58.0, 82.0, 139.0]),
                (0.58, [32.0, 146.0, 140.0]),
                (0.8, [110.0, 206.0, 88.0]),
                (1.0, [255.0, 235.0, 50.0]),
            ],
            Palette::Rainbow => &[
                (0.0, [0.0, 0.0, 0.0]),
                (0.14, [50.0, 10.0, 130.0]),
                (0.32, [20.0, 80.0, 255.0]),
                (0.5, [0.0, 210.0, 200.0]),
                (0.66, [60.0, 220.0, 40.0]),
                (0.82, [255.0, 220.0, 0.0]),
                (1.0, [255.0, 40.0, 20.0]),
            ],
        }
    }

    /// 256 colors as blue, green, red, opaque, which is the order GPUI expects.
    fn table(self) -> Vec<[u8; 4]> {
        let bytes = |c: u32| [16, 8, 0].map(|shift| (c >> shift & 0xff) as f32);
        let stops: Vec<_> = match self {
            Palette::Theme => {
                let steps = &theme().palette;
                steps.iter().map(|(x, c)| (*x, bytes(*c))).collect()
            }
            _ => self.stops().to_vec(),
        };
        (0..256)
            .map(|i| {
                let x = i as f32 / 255.0;
                let upper = stops
                    .iter()
                    .position(|s| x <= s.0)
                    .unwrap_or(stops.len() - 1)
                    .max(1);
                let ((from, a), (to, b)) = (stops[upper - 1], stops[upper]);
                let t = (x - from) / (to - from);
                let c = |i: usize| (a[i] + (b[i] - a[i]) * t) as u8;
                [c(2), c(1), c(0), 255]
            })
            .collect()
    }
}

/// A receiver, as drawn in the spectrum.
#[derive(Clone)]
pub struct Mark {
    pub number: usize,
    pub frequency: f64,
    /// Edges of the channel relative to the frequency, in Hz.
    pub edges: (f64, f64),
    pub selected: bool,
}

/// The channel that a click would tune to, as drawn under the mouse pointer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Aim {
    pub frequency: f64,
    /// Edges of the channel relative to the frequency, in Hz.
    pub edges: (f64, f64),
}

/// A part of a band: from and to in kHz, use, and whether it is a part inside a wider one.
type Part = (f64, f64, &'static str, bool);

/// What the bands are used for in Europe, in broad strokes.
const BAND_PLAN: [Part; 18] = [
    (144_000.0, 146_000.0, "2 m amateur", false),
    (145_200.0, 145_594.0, "FM simplex", true),
    (145_594.0, 145_794.0, "Repeaters", true),
    (145_806.0, 146_000.0, "Satellites", true),
    (430_000.0, 440_000.0, "70 cm amateur", false),
    (435_000.0, 438_000.0, "Satellites", true),
    (87_500.0, 108_000.0, "FM broadcast", false),
    (118_000.0, 137_000.0, "Airband", false),
    (137_000.0, 138_000.0, "Weather satellites", true),
    (156_000.0, 162_050.0, "Marine", false),
    (3_500.0, 3_800.0, "80 m amateur", false),
    (7_000.0, 7_200.0, "40 m amateur", false),
    (14_000.0, 14_350.0, "20 m amateur", false),
    (21_000.0, 21_450.0, "15 m amateur", false),
    (28_000.0, 29_700.0, "10 m amateur", false),
    (50_000.0, 52_000.0, "6 m amateur", false),
    (1_240_000.0, 1_300_000.0, "23 cm amateur", false),
    (1_087_000.0, 1_093_000.0, "ADS-B", false),
];

/// Everything that decides how the scope looks, besides the signal.
#[derive(Clone)]
pub struct Look {
    pub center: f64,
    pub span: f64,
    pub color: u32,
    pub palette: Palette,
    /// 0 to 100, as the sliders.
    pub floor: f32,
    pub contrast: f32,
    pub peak_hold: bool,
    pub transmitting: bool,
    pub marks: Vec<Mark>,
    pub aim: Option<Aim>,
    pub names: Vec<(f64, SharedString)>,
    /// Unit behind the level at the mouse pointer.
    pub unit: &'static str,
    pub band_plan: bool,
    pub level_scale: bool,
    /// Height of the spectrum in dB.
    pub range: f32,
    /// Part of the height the spectrum takes.
    pub part: f32,
    pub style: Signal,
    /// Show where the curve was lately.
    pub persistence: bool,
    /// Show the waterfall as a landscape.
    pub relief: bool,
    /// Part of a change the curve follows at once: upwards and downwards.
    pub follow: (f32, f32),
    /// Labels of the waterfall by their distance from its top, if its rows do not follow each other in a fixed time.
    pub ages: Option<Vec<(f32, String)>>,
    /// A band behind a converter.
    pub air: Option<Air>,
}

/// What is known about a band that reaches the radio through a converter.
#[derive(Clone)]
pub struct Air {
    /// Added to the frequencies at the radio to get those that are sent, in Hz.
    pub offset: f64,
    /// Takes the place of the usual band plan: from and to at the radio in Hz, and the use.
    pub parts: Vec<(f64, f64, &'static str)>,
    /// A level that is marked with a line and a name.
    pub limit: Option<(f32, &'static str)>,
}

struct Row {
    time: Instant,
    center: f64,
    rate: f64,
    levels: Vec<f32>,
    /// Colors it keeps, if the radio has moved since.
    colors: Option<(f32, f32)>,
}

struct Tile {
    number: u64,
    rows: u64,
    image: Arc<RenderImage>,
}

/// What an image of the waterfall was drawn with.
#[derive(Clone, Copy, PartialEq)]
struct View {
    center: f64,
    span: f64,
    width: u32,
    palette: Palette,
    /// Of the theme, whose colors may be shown.
    version: u32,
    /// Level of the darkest color and distance to the brightest one.
    floor: f32,
    reach: f32,
    /// What the sliders add to the first and multiply the second with.
    sliders: (f32, f32),
}

impl View {
    /// 0 for the darkest color, 1 for the brightest.
    fn shade(&self, row: &Row, level: f32) -> f32 {
        let (floor, reach) = row.colors.map_or((self.floor, self.reach), |c| {
            (c.0 + self.sliders.0, c.1 * self.sliders.1)
        });
        ((level - floor) / reach).clamp(0.0, 1.0)
    }
}

pub struct Scope {
    rows: VecDeque<Row>,
    /// Number of rows ever added; the newest row has the number `count - 1`.
    count: u64,
    tiles: Vec<Tile>,
    view: Option<View>,
    /// The frame the next row is averaged from, and how many frames are in it.
    pending: Option<(SpectrumFrame, f32)>,
    last_row: Instant,
    /// Smoothed curve and peaks, with the band they belong to.
    curve: Vec<f32>,
    peaks: Vec<f32>,
    band: (f64, f64),
    noise: Option<f32>,
    /// Level of the strong signals; sinks slowly after they are gone.
    strong: Option<f32>,
    /// Center and width of the part on the screen.
    seen: (f64, f64),
    /// Darkest level and distance to the brightest one that suit the present signals.
    colors: (f32, f32),
    row_time: Duration,
    /// The latest frames, only kept while their traces are shown.
    traces: VecDeque<Vec<f32>>,
    keep_traces: bool,
    trace_image: Option<Arc<RenderImage>>,
    /// The 3D view and what it was drawn with: newest row, height and colors.
    relief_image: Option<(u64, u32, View, Arc<RenderImage>)>,
    relief: bool,
    /// The older rows of the ridges, and the light behind the glowing line.
    ridge_image: Option<(RidgeKey, Arc<RenderImage>)>,
    glow_image: Option<(u32, Arc<RenderImage>)>,
    /// Part of the height the spectrum takes.
    part: f32,
    /// Lowest level on the scale.
    bottom: f32,
    follow: (f32, f32),
    /// Highest level in the spectrum and how many dB it shows, as last drawn.
    shown_levels: (f32, f32),
    pub bounds: Bounds<Pixels>,
    /// Width of the level scale at the right, 0 without one.
    levels: f32,
    pub pointer: Option<Point<Pixels>>,
    max_rows: usize,
    /// The past that is shown instead of the present, if any.
    past: Option<Past>,
    /// Until then the past was chosen by hand and the sound may not have followed yet.
    chosen_until: Instant,
}

struct Past {
    /// Of the top row.
    time: Instant,
    /// Number of the top row, and the spectrum there with its band.
    row: u64,
    curve: Vec<f32>,
    band: (f64, f64),
}

/// How long the sound needs to follow the waterfall.
const FOLLOWS: Duration = Duration::from_millis(250);
/// Rows that make up the spectrum of a moment in the past.
const PAST_ROWS: u64 = 6;

/// Everything the older rows of the ridges depend on.
#[derive(Clone, Copy, PartialEq)]
struct RidgeKey {
    newest: u64,
    band: (f64, f64),
    size: (u32, u32),
    /// Lowest and highest level on the scale, and the noise.
    levels: (f32, f32, f32),
    color: u32,
    version: u32,
}

/// How many rows the ridges show, how many rows of the waterfall lie between two of them, and how narrow and how high up
/// the last one is.
const RIDGES: usize = 30;
const RIDGE_STEP: u64 = 3;
const RIDGE_WIDTH: f32 = 0.62;
const RIDGE_RISE: f32 = 0.52;

/// Place of the noise in the colors.
const NOISE: f32 = 0.18;

impl Scope {
    pub fn new() -> Self {
        Self {
            rows: VecDeque::new(),
            count: 0,
            tiles: Vec::new(),
            view: None,
            pending: None,
            last_row: Instant::now(),
            curve: Vec::new(),
            peaks: Vec::new(),
            band: (0.0, 1.0),
            noise: None,
            strong: None,
            seen: (0.0, f64::MAX),
            colors: (-107.0, 60.0),
            row_time: ROW_TIME,
            traces: VecDeque::new(),
            keep_traces: false,
            trace_image: None,
            relief_image: None,
            relief: false,
            ridge_image: None,
            glow_image: None,
            part: SPECTRUM,
            bottom: -122.0,
            follow: (0.5, 0.28),
            shown_levels: (0.0, 90.0),
            bounds: Bounds::default(),
            levels: 0.0,
            pointer: None,
            max_rows: MAX_ROWS,
            past: None,
            chosen_until: Instant::now(),
        }
    }

    pub fn push(&mut self, frame: SpectrumFrame) {
        let mut sorted: Vec<f32> = frame.levels.iter().step_by(8).copied().collect();
        sorted.sort_by(f32::total_cmp);
        // Not the middle: a few broadcast stations can fill more than half of the band.
        let quiet = sorted[sorted.len() * 3 / 10];
        let noise = self.noise.map_or(quiet, |n| n + 0.1 * (quiet - n));
        self.noise = Some(noise);
        // The scale moves in steps of 10 dB, and only when the noise has clearly moved.
        if (noise - 11.0 - self.bottom).abs() > 8.0 {
            self.bottom = ((noise - 11.0) / 10.0).round() * 10.0 - 2.0;
        }

        let band = (frame.center, frame.sample_rate as f64);
        if band == self.band && self.curve.len() == frame.levels.len() {
            for ((smooth, peak), new) in self
                .curve
                .iter_mut()
                .zip(&mut self.peaks)
                .zip(&frame.levels)
            {
                *smooth += (new - *smooth)
                    * if new > smooth {
                        self.follow.0
                    } else {
                        self.follow.1
                    };
                *peak = smooth.max(*peak - 0.05);
            }
        } else {
            // What was received before keeps its colors: another band can be much stronger or weaker.
            let colors = self.colors;
            self.rows.iter_mut().for_each(|r| {
                r.colors.get_or_insert(colors);
            });
            self.band = band;
            self.curve.clone_from(&frame.levels);
            self.peaks.clone_from(&frame.levels);
            self.strong = None;
            self.noise = Some(quiet);
            self.traces.clear();
        }
        self.choose_colors(self.noise.unwrap_or(noise));
        if self.keep_traces {
            if self.traces.len() == TRACES {
                self.traces.pop_front();
            }
            self.traces.push_back(frame.levels.clone());
        }

        match &mut self.pending {
            Some((sum, frames))
                if (sum.center, sum.sample_rate, sum.levels.len())
                    == (frame.center, frame.sample_rate, frame.levels.len()) =>
            {
                sum.levels
                    .iter_mut()
                    .zip(&frame.levels)
                    .for_each(|(s, l)| *s += l);
                *frames += 1.0;
            }
            _ => self.pending = Some((frame, 1.0)),
        }
        if self.last_row.elapsed() >= self.row_time {
            // Keep the pace even if this call came late, but do not try to catch up after a break.
            self.last_row += self.row_time;
            if self.last_row.elapsed() > self.row_time * 4 {
                self.last_row = Instant::now();
            }
            self.finish_row();
        }
    }

    /// Fits the colors to the signals: dark for the noise, bright for the strongest signals, but not
    /// for a single line.
    /// They change in steps, because every change draws the waterfall again.
    fn choose_colors(&mut self, noise: f32) {
        // Only what is on the screen: a strong station beside it would make everything else dark.
        let count = self.curve.len();
        let place = |hz: f64| {
            ((((hz - self.band.0) / self.band.1 + 0.5) * count as f64).max(0.0) as usize).min(count)
        };
        let (center, span) = self.seen;
        let (from, to) = (place(center - span / 2.0), place(center + span / 2.0));
        let seen = if to > from + 50 { from..to } else { 0..count };
        let mut levels: Vec<f32> = self.curve[seen].to_vec();
        let place = levels.len() - 1 - levels.len() / 500;
        let now = *levels.select_nth_unstable_by(place, f32::total_cmp).1;
        let strong = self.strong.map_or(now, |s| now.max(s - 0.04));
        self.strong = Some(strong);
        // Noise is dark, but not black, so that one can see where something is received.
        let top = strong + 3.0;
        let reach = ((top - noise) / (1.0 - NOISE)).clamp(20.0, 66.0);
        let floor = noise - reach * NOISE;
        if (floor - self.colors.0).abs() > 1.0 {
            self.colors.0 = floor.round();
        }
        if (reach - self.colors.1).abs() > 4.0 {
            self.colors.1 = reach.round();
        }
    }

    /// Level of the darkest color and distance to the brightest one, for two sliders from 0 to 100.
    pub fn colors(&self, floor: f32, contrast: f32) -> (f32, f32) {
        (
            self.colors.0 - (floor - 50.0) * 0.4,
            self.colors.1 * (1.0 - (contrast - 50.0) * 0.011),
        )
    }

    /// Changes the time between two rows. Rows of another speed would not fit the time scale, so they go.
    pub fn set_row_time(&mut self, time: Duration) {
        if time != self.row_time {
            self.row_time = time;
            self.rows.clear();
            self.past = None;
            self.view = None;
            self.relief_image = None;
        }
    }

    pub fn row_time(&self) -> Duration {
        self.row_time
    }

    /// Adds a row at once, to fill the waterfall before it is shown.
    pub fn push_row(&mut self, frame: SpectrumFrame) {
        self.last_row = Instant::now();
        self.push(frame);
        self.finish_row();
    }

    /// Adds so many equal rows at once, or with 0 only changes the curve.
    pub fn push_rows(&mut self, frame: SpectrumFrame, rows: usize) {
        self.last_row = Instant::now();
        self.push(frame.clone());
        self.pending = None;
        for _ in 0..rows {
            self.pending = Some((frame.clone(), 1.0));
            self.finish_row();
        }
    }

    fn finish_row(&mut self) {
        let Some((mut frame, frames)) = self.pending.take() else {
            return;
        };
        frame.levels.iter_mut().for_each(|l| *l /= frames);
        self.rows.push_back(Row {
            time: Instant::now(),
            center: frame.center,
            rate: frame.sample_rate as f64,
            levels: frame.levels,
            colors: None,
        });
        self.count += 1;
        while self.rows.len() > self.max_rows {
            self.rows.pop_front();
        }
    }

    /// Keeps the rows of at least this time, and one screen more.
    pub fn keep(&mut self, time: Duration) {
        let rows = time.as_secs_f64() / self.row_time.as_secs_f64();
        self.max_rows = MAX_ROWS.max(rows as usize + 256);
    }

    /// When the top row was received, unless it is the newest one.
    pub fn past(&self) -> Option<Instant> {
        self.past.as_ref().map(|p| p.time)
    }

    /// Shows the rows from this moment on downwards, or the present.
    pub fn show_past(&mut self, time: Option<Instant>) {
        self.chosen_until = Instant::now() + FOLLOWS;
        self.set_past(time);
    }

    /// The same for the sound that goes on, which does not count right after [`Scope::show_past`].
    pub fn follow_past(&mut self, time: Option<Instant>) {
        if Instant::now() > self.chosen_until {
            self.set_past(time);
        }
    }

    fn set_past(&mut self, time: Option<Instant>) {
        let Some(time) = time.filter(|_| !self.rows.is_empty()) else {
            self.past = None;
            return;
        };
        let oldest = self.count - self.rows.len() as u64;
        let at = self.rows.partition_point(|r| r.time <= time).max(1) - 1;
        let row = oldest + at as u64;
        if let Some(past) = self.past.as_mut().filter(|p| p.row == row) {
            past.time = time;
            return;
        }
        let top = &self.rows[at];
        let band = (top.center, top.rate);
        let same = |r: &&Row| (r.center, r.rate) == band && r.levels.len() == top.levels.len();
        let near = self.rows.range(..=at).rev().take(PAST_ROWS as usize);
        let near: Vec<&Row> = near.take_while(same).collect();
        let mut curve = vec![0.0; top.levels.len()];
        for row in &near {
            curve.iter_mut().zip(&row.levels).for_each(|(c, l)| *c += l);
        }
        curve.iter_mut().for_each(|c| *c /= near.len() as f32);
        self.past = Some(Past {
            time,
            row,
            curve,
            band,
        });
    }

    /// Number of the row after the top one.
    fn head(&self) -> u64 {
        let oldest = self.count - self.rows.len() as u64;
        self.past
            .as_ref()
            .map_or(self.count, |p| (p.row + 1).clamp(oldest, self.count))
    }

    /// The spectrum at the top row with its band.
    fn curve(&self) -> (&[f32], (f64, f64)) {
        match &self.past {
            Some(past) => (&past.curve, past.band),
            None => (&self.curve, self.band),
        }
    }

    /// When the row at this position was received.
    pub fn time_at(&self, position: Point<Pixels>) -> Option<Instant> {
        let (y, h) = (
            f32::from(position.y - self.bounds.origin.y),
            f32::from(self.bounds.size.height),
        );
        let below = (h * self.part).round() + SCALE;
        if self.relief || !(below..h).contains(&y) {
            return None;
        }
        let oldest = self.count - self.rows.len() as u64;
        let row = self.head().checked_sub((y - below) as u64 + 1)?;
        let row = self.rows.get(row.checked_sub(oldest)? as usize)?;
        Some(row.time)
    }

    /// Whether the position is on the seconds beside the waterfall.
    pub fn on_time_scale(&self, position: Point<Pixels>) -> bool {
        let below = f32::from(self.bounds.size.height) * self.part + SCALE;
        !self.relief
            && position.x < self.bounds.origin.x + px(GUTTER)
            && f32::from(position.y - self.bounds.origin.y) > below
    }

    /// Strongest level between two frequencies and its distance to the noise.
    pub fn level(&self, low: f64, high: f64) -> Option<(f32, f32)> {
        let (curve, band) = self.curve();
        let level = strongest(curve, band, low, high)?;
        Some((level, level - self.noise?))
    }

    /// Where the middle of the signal between two frequencies is, and its distance to the noise.
    pub fn middle(&self, low: f64, high: f64) -> Option<(f64, f32)> {
        let (_, above) = self.level(low, high)?;
        let (curve, (center, rate)) = self.curve();
        let top = strongest(curve, (center, rate), low, high)?;
        let (mut sum, mut weights) = (0.0, 0.0);
        for (i, level) in curve.iter().enumerate() {
            let hz = center + (i as f64 / curve.len() as f64 - 0.5) * rate;
            // What is much weaker is noise or a neighbor.
            if (low..=high).contains(&hz) && top - level < above.min(20.0) {
                let weight = 10f64.powf((level - top) as f64 / 10.0);
                sum += hz * weight;
                weights += weight;
            }
        }
        (weights > 0.0).then(|| (sum / weights, above))
    }

    /// The strongest signals with frequency, level and distance to the noise, the strongest first. What
    /// lies around one and is not close to the noise belongs to it.
    pub fn peaks(&self, count: usize) -> Vec<(f64, f32, f32)> {
        let Some(noise) = self.noise else {
            return Vec::new();
        };
        let (center, rate) = self.band;
        let step = rate / self.curve.len().max(1) as f64;
        let low = center - rate / 2.0;
        let mut free: Vec<f32> = self.curve.iter().map(|l| l - noise).collect();
        let mut peaks = Vec::new();
        while peaks.len() < count {
            let best = (0..free.len()).max_by(|a, b| free[*a].total_cmp(&free[*b]));
            let Some((at, above)) = best.map(|i| (i, free[i])).filter(|b| b.1 > 6.0) else {
                break;
            };
            // The value of a bin belongs to its lower edge.
            peaks.push((low + at as f64 * step, noise + above, above));
            let taken = |level: &f32| *level > above * 0.3;
            let start = free[..at]
                .iter()
                .rposition(|l| !taken(l))
                .map_or(0, |i| i + 1);
            let end = free[at..]
                .iter()
                .position(|l| !taken(l))
                .map_or(free.len(), |i| at + i);
            free[start..end].fill(0.0);
        }
        peaks
    }

    /// The curve between two frequencies in `count` steps, relative to the noise.
    pub fn section(&self, low: f64, high: f64, count: usize) -> Vec<f32> {
        let step = (high - low) / count as f64;
        let noise = self.noise.unwrap_or(0.0);
        (0..count)
            .map(|i| {
                strongest(
                    &self.curve,
                    self.band,
                    low + step * i as f64,
                    low + step * (i + 1) as f64,
                )
                .map_or(0.0, |l| l - noise)
            })
            .collect()
    }

    /// Frequency at a position, or `None` left of the display. The second value tells if it is in the spectrum part.
    pub fn hz_per_pixel(&self, span: f64) -> f64 {
        let width = f32::from(self.bounds.size.width) - GUTTER - self.levels;
        span / f64::from(width.max(1.0))
    }

    pub fn frequency_at(
        &self,
        position: Point<Pixels>,
        center: f64,
        span: f64,
    ) -> Option<(f64, bool)> {
        let x = f32::from(position.x - self.bounds.origin.x) - GUTTER;
        let width = f32::from(self.bounds.size.width) - GUTTER - self.levels;
        if width <= 0.0 || !(0.0..=width).contains(&x) {
            return None;
        }
        let (y, h) = (
            f32::from(position.y - self.bounds.origin.y),
            f32::from(self.bounds.size.height),
        );
        let below = h * self.part + SCALE;
        let mut side = x / width - 0.5;
        if self.relief && y > below {
            // Further away the same distance on the screen is a wider part of the band.
            side = (side * distance((y - below) / (h - below).max(1.0))).clamp(-0.5, 0.5);
        }
        Some((center + side as f64 * span, y < h * self.part))
    }

    /// Whether the position is on the frequencies between spectrum and waterfall.
    pub fn on_axis(&self, position: Point<Pixels>) -> bool {
        let y = f32::from(position.y - self.bounds.origin.y)
            - f32::from(self.bounds.size.height) * self.part;
        (0.0..=SCALE).contains(&y)
    }

    pub fn on_level_scale(&self, position: Point<Pixels>) -> bool {
        position.x > self.bounds.right() - px(self.levels)
    }

    pub fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        look: &Look,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.bounds = bounds;
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        self.levels = if look.level_scale { LEVELS } else { 0.0 };
        self.follow = look.follow;
        self.part = look.part;
        if self.seen != (look.center, look.span) {
            self.seen = (look.center, look.span);
            self.strong = None;
        }
        self.relief = look.relief;
        self.keep_traces = look.persistence;
        let width = w - GUTTER - self.levels;
        let right = GUTTER + width;
        if width < 40.0 || h < 60.0 {
            return;
        }
        let spectrum = (h * self.part).round();
        let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let x_of = |hz: f64| GUTTER + ((hz - look.center) / look.span) as f32 * width + width / 2.0;
        let below_noise = if look.band_plan { PLAN } else { 0.0 };
        // Nothing is stronger than the full scale of a real radio, which is 0 dB.
        let most = if look.unit == "dB" { 5.0 } else { f32::MAX };
        let highest = (self.bottom + look.range).min(most.max(self.bottom + 40.0));
        let range = highest - self.bottom + below_noise;
        self.shown_levels = (highest, range);
        let y_of = |db: f32| (highest - db) / range * spectrum;
        let mut pen = Pen {
            left,
            top,
            window,
            cx,
        };

        pen.rect(0.0, 0.0, w, h, rgb(theme().plot));
        if look.style == Signal::Glow && theme().glow != 0 {
            let image = self.light(pen.window, pen.cx);
            let place = Bounds {
                origin: point(px(left + GUTTER), px(top)),
                size: size(px(width), px(spectrum)),
            };
            let _ = pen
                .window
                .paint_image(place, place, Corners::default(), image, 0, false);
        }
        let (floor, reach) = self.colors(look.floor, look.contrast);
        let first_line = (self.bottom / 20.0).ceil() as i32;
        let lines: Vec<f32> = (first_line..first_line + 8)
            .map(|n| n as f32 * 20.0)
            .filter(|db| (8.0..spectrum - 2.0).contains(&y_of(*db)))
            .collect();
        for db in &lines {
            pen.rect(GUTTER, y_of(*db).round(), width, 1.0, rgb(theme().grid));
        }
        const STEPS: [f64; 13] = [
            1e3, 2e3, 5e3, 10e3, 20e3, 25e3, 50e3, 100e3, 200e3, 250e3, 500e3, 1e6, 2e6,
        ];
        let step = STEPS
            .into_iter()
            .find(|s| s / look.span * width as f64 > if look.air.is_some() { 76.0 } else { 62.0 })
            .unwrap_or(5e6);
        let low = look.center - look.span / 2.0;
        let offset = look.air.as_ref().map_or(0.0, |a| a.offset);
        let ticks: Vec<f64> = (((low + offset) / step).ceil() as i64..)
            .map(|n| n as f64 * step - offset)
            .take_while(|f| *f < low + look.span)
            .collect();
        for f in &ticks {
            pen.rect(x_of(*f).round(), 0.0, 1.0, spectrum, rgb(theme().grid));
        }

        // Channels of the receivers, behind the curve.
        let visible = |x: f32| (GUTTER..=right).contains(&x);
        for mark in &look.marks {
            let (from, to) = channel(mark.frequency, mark.edges, &x_of, right);
            if to > from {
                let color = match (mark.selected, look.transmitting) {
                    (true, true) => clear(hue().transmit, 0x66),
                    (true, false) => clear(hue().text_strong, 0x26),
                    _ => clear(hue().text_strong, 0x12),
                };
                pen.rect(from, 0.0, to - from, spectrum, color);
            }
        }

        let columns = width as usize;
        let edges = |x: usize| {
            let at = |x: usize| low + look.span * x as f64 / columns as f64;
            (at(x), at(x + 1))
        };
        let (now, band) = self.curve();
        let line = |values: &[f32]| -> Vec<Option<f32>> {
            (0..columns)
                .map(|x| {
                    shown(values, band, edges(x).0, edges(x).1)
                        .map(|l| y_of(l).clamp(0.0, spectrum))
                })
                .collect()
        };
        // The peaks belong to the present.
        let peaks = line(if self.past.is_some() {
            now
        } else {
            &self.peaks
        });
        if look.peak_hold && !matches!(look.style, Signal::Bars | Signal::Ridge) {
            pen.curve(&peaks, 1.0, rgb(theme().hold));
        }
        let curve = line(now);
        let table = look.palette.table();
        let color_of = |db: f32| {
            let [b, g, r, _] = table[((db - floor) / reach * 255.0).clamp(0.0, 255.0) as usize];
            u32::from_be_bytes([0, r, g, b])
        };
        match look.style {
            Signal::Trace | Signal::Glow => {}
            Signal::Bars => {
                if look.peak_hold {
                    pen.bars(&peaks, spectrum, theme().hold);
                }
                pen.bars(&curve, spectrum, look.color);
            }
            Signal::Ridge => {
                let noise = self.noise.unwrap_or(self.bottom + 11.0);
                let key = RidgeKey {
                    newest: self.head() / RIDGE_STEP,
                    band: (look.center, look.span),
                    size: (columns as u32, spectrum as u32),
                    levels: (highest - range, highest, noise),
                    color: look.color,
                    version: version(),
                };
                let image = self.draw_ridges(key, pen.window, pen.cx);
                let place = Bounds {
                    origin: point(px(left + GUTTER), px(top)),
                    size: size(px(columns as f32), px(spectrum)),
                };
                let _ = pen
                    .window
                    .paint_image(place, place, Corners::default(), image, 0, false);
            }
            Signal::Filled => pen.area(&curve, spectrum, Hsla::from(rgb(look.color)).opacity(0.28)),
            Signal::Colored => {
                for (x, y) in curve
                    .iter()
                    .enumerate()
                    .filter_map(|(x, y)| Some((x, (*y)?)))
                {
                    let color = color_of(highest - y / spectrum * range);
                    pen.rect(GUTTER + x as f32, y, 1.0, spectrum - y, rgb(color));
                }
            }
        }
        if let Some(old) = self.trace_image.take() {
            pen.cx.drop_image(old, Some(pen.window));
        }
        if look.persistence && self.past.is_none() && !self.traces.is_empty() {
            let size_of = (columns as u32 / 2, spectrum as u32 / 2);
            let lines: Vec<Vec<Option<f32>>> = self
                .traces
                .iter()
                .map(|frame| {
                    let step = look.span / size_of.0 as f64;
                    let level = |x: u32| {
                        let from = low + step * x as f64;
                        shown(frame, self.band, from, from + step).map(|l| y_of(l) / 2.0)
                    };
                    (0..size_of.0).map(level).collect()
                })
                .collect();
            let image = trace_image(&lines, size_of, &table);
            let place = Bounds {
                origin: point(px(left + GUTTER), px(top)),
                size: size(px(width), px(spectrum)),
            };
            let _ =
                pen.window
                    .paint_image(place, place, Corners::default(), image.clone(), 0, false);
            self.trace_image = Some(image);
        }
        match look.style {
            Signal::Bars => {}
            Signal::Colored => pen.curve(&curve, 1.1, rgb(hue().text_strong)),
            Signal::Trace | Signal::Filled => pen.curve(&curve, 1.1, rgb(look.color)),
            Signal::Glow => {
                let color = Hsla::from(rgb(look.color));
                for (width, light) in [(15.0, 0.05), (10.0, 0.07), (6.0, 0.13), (3.4, 0.25)] {
                    pen.curve(&curve, width, color.opacity(light));
                }
                pen.curve(&curve, 1.6, color);
                let bright = Hsla::from(rgb(hue().text_strong));
                pen.curve(&curve, 0.8, bright.opacity(0.7));
            }
            Signal::Ridge => {
                let ground = y_of(self.noise.unwrap_or(self.bottom + 11.0));
                pen.area(
                    &curve,
                    spectrum,
                    Hsla::from(rgb(theme().plot)).opacity(0.88),
                );
                pen.graded(&curve, 1.5, &ridge_colors(look.color), |y| {
                    (ground - y) / (spectrum * RIDGE_WIDTH)
                });
            }
        }

        // Waterfall
        let below = spectrum + SCALE;
        let view = View {
            center: look.center,
            span: look.span,
            width: columns as u32,
            palette: look.palette,
            version: version(),
            floor,
            reach,
            sliders: (floor - self.colors.0, reach / self.colors.1),
        };
        if !look.relief {
            self.draw_tiles(view, (h - below).max(0.0) as u64, pen.window, pen.cx);
        }
        let head = self.head();
        let area = Bounds {
            origin: point(px(left + GUTTER), px(top + below)),
            size: size(px(width), px(h - below)),
        };
        if look.relief {
            let height = (h - below).max(0.0) as u32;
            if height > 40 {
                let image = self.draw_relief(view, height, pen.window, pen.cx);
                let place = Bounds {
                    origin: area.origin,
                    size: size(px(columns as f32), px(height as f32)),
                };
                let _ = pen
                    .window
                    .paint_image(place, place, Corners::default(), image, 0, false);
            }
        }
        for tile in self.tiles.iter().filter(|_| !look.relief) {
            let newest = tile.number * TILE_ROWS + tile.rows - 1;
            let y = below + head as f32 - 1.0 - newest as f32;
            let place = Bounds {
                origin: point(px(left + GUTTER), px(top + y)),
                size: size(px(width), px(tile.rows as f32)),
            };
            let _ = pen.window.paint_image(
                area,
                place,
                Corners::default(),
                tile.image.clone(),
                0,
                false,
            );
        }

        // Scales
        pen.rect(0.0, spectrum, w, SCALE, rgb(hue().panel));
        pen.rect(0.0, 0.0, GUTTER, h, rgb(hue().panel));
        for db in &lines {
            pen.text(
                &format!("{db:.0}"),
                GUTTER - 6.0,
                y_of(*db) + 4.0,
                TextAlign::Right,
                rgb(hue().text_dim),
            );
        }
        // One row is one pixel. Labels need some distance, whatever the speed.
        let second = 1.0 / self.row_time.as_secs_f32();
        let every = if second * 5.0 > 50.0 { 5 } else { 10 };
        for (y, text) in look.ages.iter().flatten() {
            if below + y < h - 6.0 {
                let y = below + y + 4.0;
                pen.text(text, GUTTER - 6.0, y, TextAlign::Right, rgb(hue().text_dim));
            }
        }
        // The rows between the present and the top one.
        let hidden = (self.count - head) as f32;
        for n in (hidden / second / every as f32) as i32 + 1.. {
            let y = below + second * (n * every) as f32 - hidden;
            if y > h - 6.0 || look.relief || look.ages.is_some() {
                break;
            }
            pen.text(
                &format!("{} s", n * every),
                GUTTER - 6.0,
                y + 4.0,
                TextAlign::Right,
                rgb(hue().text_dim),
            );
        }
        let decimals = if step >= 100e3 {
            1
        } else if step >= 10e3 {
            2
        } else {
            3
        };
        for f in &ticks {
            let x = x_of(*f);
            pen.rect(x.round(), spectrum, 1.0, 4.0, rgb(hue().mark));
            if x > GUTTER + 22.0 && x < right - 24.0 {
                pen.text(
                    &format!("{:.decimals$}", (f + offset) / 1e6),
                    x,
                    spectrum + 15.0,
                    TextAlign::Center,
                    rgb(hue().text_soft),
                );
            }
        }

        if look.band_plan {
            // Bars and light stop here also where the plan has nothing to say.
            pen.rect(GUTTER, spectrum - 17.0, width, 17.0, rgb(hue().section));
            for (i, (from, to, name)) in look.air.iter().flat_map(|a| &a.parts).enumerate() {
                let (from, to) = (x_of(*from).max(GUTTER), x_of(*to).min(right));
                if to - from < 1.0 {
                    continue;
                }
                let back = [hue().row_selected, hue().button_lit][i % 2];
                pen.rect(from, spectrum - 17.0, to - from - 1.0, 16.0, rgb(back));
                if to - from > pen.width(name) + 8.0 {
                    let (x, y) = ((from + to) / 2.0, spectrum - 5.0);
                    pen.text(name, x, y, TextAlign::Center, rgb(hue().text));
                }
            }
            let shown = |p: &&Part| x_of(p.1 * 1e3) > GUTTER + 8.0 && x_of(p.0 * 1e3) < right - 8.0;
            let parts = BAND_PLAN.iter().filter(shown).any(|p| p.3);
            for (from, to, name, inner) in BAND_PLAN {
                let (from, to) = (x_of(from * 1e3).max(GUTTER), x_of(to * 1e3).min(right));
                if to - from < 3.0 {
                    continue;
                }
                pen.rect(
                    from,
                    spectrum - 17.0,
                    to - from - 1.0,
                    16.0,
                    rgb(if inner {
                        hue().row_selected
                    } else {
                        hue().section
                    }),
                );
                if (inner || !parts) && to - from > pen.width(name) + 10.0 {
                    pen.text(
                        name,
                        (from + to) / 2.0,
                        spectrum - 5.0,
                        TextAlign::Center,
                        rgb(hue().text),
                    );
                }
            }
        }

        if let Some(air) = &look.air {
            // Outside of the band there is nothing to look for.
            if let (Some(first), Some(last)) = (air.parts.first(), air.parts.last()) {
                let (from, to) = (x_of(first.0), x_of(last.1));
                for (a, b) in [(GUTTER, from.min(right)), (to.max(GUTTER), right)] {
                    if b > a {
                        let dark = clear(hue().background, 0x99);
                        pen.rect(a, 0.0, b - a, spectrum, dark);
                        pen.rect(a, below, b - a, h - below, dark);
                    }
                }
            }
            if let Some((level, name)) = air.limit {
                let y = y_of(level).round();
                if (0.0..spectrum - 18.0).contains(&y) {
                    let color = rgb(hue().text);
                    for i in 0..(width / 9.0) as usize {
                        pen.rect(GUTTER + i as f32 * 9.0, y, 5.0, 1.0, color);
                    }
                    let y = if y > 18.0 { y - 5.0 } else { y + 14.0 };
                    let x = GUTTER + width * 0.88;
                    let wide = pen.width(name) + 8.0;
                    pen.rect(x - wide / 2.0, y - 11.0, wide, 14.0, rgb(theme().plot));
                    pen.text(name, x, y, TextAlign::Center, color);
                }
            }
        }

        if look.level_scale {
            // Reaches 13 dB below the usual spectrum.
            let top = (self.bottom + 102.0).min(most.max(self.bottom + 40.0));
            let y_of = |db: f32| (top - db) / (top - self.bottom + 13.0) * h;
            let (top, end) = (y_of(floor + reach), y_of(floor));
            pen.rect(right, 0.0, LEVELS, h, rgb(hue().background));
            pen.rect(right + 3.0, top, 10.0, end - top + 1.0, rgb(hue().text_dim));
            for y in top.max(0.0) as usize + 1..end.min(h) as usize {
                let db = floor + (end - y as f32) / (end - top) * reach;
                pen.rect(right + 4.0, y as f32, 8.0, 1.0, rgb(color_of(db)));
            }
            let first = ((self.bottom - 13.0) / 10.0).ceil() as i32 + 1;
            for db in (first..first + 10).map(|n| n as f32 * 10.0) {
                let color = if (floor..=floor + reach).contains(&db) {
                    hue().text
                } else {
                    hue().text_faint
                };
                pen.text(
                    &format!("{db:.0}"),
                    right + 17.0,
                    y_of(db) + 4.0,
                    TextAlign::Left,
                    rgb(color),
                );
            }
        }

        // Receivers
        for mark in &look.marks {
            let x = x_of(mark.frequency).round();
            if !visible(x) {
                continue;
            }
            let color = match (mark.selected, look.transmitting) {
                (true, true) => hue().transmit,
                (true, false) => hue().text_strong,
                _ => hue().text_faint,
            };
            pen.rect(x, 0.0, 1.0, spectrum, rgb(color));
            let (from, to) = channel(mark.frequency, mark.edges, &x_of, right);
            if to - from > 5.0 {
                for edge in [from, to] {
                    pen.rect(edge.round(), 0.0, 1.0, spectrum, clear(color, 0x8c));
                }
            }
            pen.rect(x, below, 1.0, 7.0, rgb(color));
            pen.rect(x + 1.0, 0.0, 16.0, 15.0, rgb(color));
            pen.text(
                &mark.number.to_string(),
                x + 9.0,
                12.0,
                TextAlign::Center,
                rgb(theme().plot),
            );
        }

        // Names above the peaks, unless they would overlap.
        let mut used: Vec<(f32, f32)> = Vec::new();
        for (hz, name) in &look.names {
            let x = x_of(*hz);
            if x < GUTTER + 36.0 || x > right - 36.0 {
                continue;
            }
            let half = pen.width(name) / 2.0 + 4.0;
            if used.iter().any(|u| (u.0 - x).abs() < u.1 + half) {
                continue;
            }
            used.push((x, half));
            let column = (x - GUTTER) as usize;
            let around = &peaks[column.saturating_sub(4)..(column + 4).min(peaks.len())];
            let highest = around.iter().flatten().fold(spectrum, |m, y| m.min(*y));
            let y = (highest - 7.0).max(29.0);
            pen.rect(x - half, y - 11.0, half * 2.0, 14.0, rgb(theme().plot));
            pen.text(name, x, y, TextAlign::Center, rgb(hue().text_soft));
        }

        if let Some(pointer) = self.pointer {
            let (x, y) = (f32::from(pointer.x) - left, f32::from(pointer.y) - top);
            if visible(x) && (0.0..h).contains(&y) {
                if let Some(aim) = look.aim {
                    let (from, to) = channel(aim.frequency, aim.edges, &x_of, right);
                    // In the 3D view the waterfall has other places for the frequencies.
                    let deep = if look.relief { spectrum } else { h };
                    let light = |opacity| clear(hue().text_strong, opacity);
                    if to > from {
                        pen.rect(from, 0.0, to - from, deep, light(0x24));
                        for edge in [from, to - 1.0] {
                            pen.rect(edge.round(), 0.0, 1.0, deep, light(0xb0));
                        }
                    }
                }
                pen.rect(x.round(), 0.0, 1.0, h, rgb(hue().mark));
                let hz = self
                    .frequency_at(pointer, look.center, look.span)
                    .map_or(look.center, |f| f.0);
                let mut text = format!("{:.4}", (hz + offset) / 1e6);
                if y < spectrum {
                    text += &format!("   {:.0} {}", highest - y / spectrum * range, look.unit);
                } else if y > below && !look.relief {
                    text += &format!("   {:.0} s ago", (hidden + y - below) / second);
                }
                let wide = pen.width(&text) + 12.0;
                let from = if x + wide + 12.0 > right {
                    x - wide - 8.0
                } else {
                    x + 8.0
                };
                let y = (y - 24.0).min(h - 24.0).max(18.0);
                pen.rect(from, y, wide, 20.0, rgb(hue().popup));
                pen.text(
                    &text,
                    from + 6.0,
                    y + 14.0,
                    TextAlign::Left,
                    rgb(hue().text_strong),
                );
            }
        }
    }

    /// Brings the images up to date for the newest `height` rows.
    fn draw_tiles(&mut self, view: View, height: u64, window: &mut Window, cx: &mut App) {
        let mut old = Vec::new();
        if self.view != Some(view) {
            old.append(&mut self.tiles);
            self.view = Some(view);
        }
        let oldest = self.count - self.rows.len() as u64;
        let head = self.head();
        let from = oldest.max(head.saturating_sub(height));
        let mut tiles = Vec::new();
        if head > from {
            for number in (from / TILE_ROWS..=(head - 1) / TILE_ROWS).rev() {
                let first = (number * TILE_ROWS).max(oldest);
                let end = ((number + 1) * TILE_ROWS).min(head);
                let rows = end - number * TILE_ROWS;
                let kept = self
                    .tiles
                    .iter()
                    .position(|t| t.number == number && t.rows == rows)
                    .map(|i| self.tiles.swap_remove(i));
                tiles.push(kept.unwrap_or_else(|| Tile {
                    number,
                    rows,
                    image: self.draw_tile(&view, first, end, rows, oldest),
                }));
            }
        }
        old.append(&mut self.tiles);
        self.tiles = tiles;
        for tile in old {
            cx.drop_image(tile.image, Some(window));
        }
    }

    fn draw_tile(
        &self,
        view: &View,
        first: u64,
        end: u64,
        height: u64,
        oldest: u64,
    ) -> Arc<RenderImage> {
        let table = view.palette.table();
        let mut pixels = Vec::with_capacity((view.width as u64 * height * 4) as usize);
        for number in (first..end).rev() {
            let row = &self.rows[(number - oldest) as usize];
            let low = view.center - view.span / 2.0;
            let step = view.span / view.width as f64;
            for x in 0..view.width {
                let from = low + step * x as f64;
                let level = shown(&row.levels, (row.center, row.rate), from, from + step);
                // Black only where nothing was received.
                pixels.extend(
                    level.map_or(table[0], |l| table[(view.shade(row, l) * 255.0) as usize]),
                );
            }
        }
        // Rows that are already forgotten.
        pixels.resize((view.width as u64 * height * 4) as usize, 0);
        picture(view.width, height as u32, pixels)
    }

    /// Soft light from below, behind the glowing line.
    fn light(&mut self, window: &mut Window, cx: &mut App) -> Arc<RenderImage> {
        if let Some((_, image)) = self.glow_image.as_ref().filter(|g| g.0 == version()) {
            return image.clone();
        }
        let (w, h) = (160, 48);
        let (plot, glow) = (theme().plot, theme().glow);
        let pixels = (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                let away = (((x - 0.5) / 0.62).powi(2) + ((1.0 - y) / 1.25).powi(2)).sqrt();
                let light = (1.0 - away).clamp(0.0, 1.0);
                let [_, r, g, b] =
                    mix(plot, glow, light * light * (3.0 - 2.0 * light)).to_be_bytes();
                [b, g, r, 255]
            })
            .collect();
        let image = picture(w, h, pixels);
        if let Some((_, old)) = self.glow_image.replace((version(), image.clone())) {
            cx.drop_image(old, Some(window));
        }
        image
    }

    /// All rows of the ridges but the newest, which is drawn exactly: each one further back is higher up, narrower and
    /// hides what is behind it.
    fn draw_ridges(
        &mut self,
        key: RidgeKey,
        window: &mut Window,
        cx: &mut App,
    ) -> Arc<RenderImage> {
        if let Some((_, image)) = self.ridge_image.as_ref().filter(|r| r.0 == key) {
            return image.clone();
        }
        // As sharp as the screen.
        let sharp = window.scale_factor().clamp(1.0, 2.0);
        let (w, h) = (
            ((key.size.0 as f32 * sharp) as usize).max(1),
            ((key.size.1 as f32 * sharp) as usize).max(1),
        );
        let (lowest, highest, noise) = key.levels;
        let per_db = h as f32 / (highest - lowest);
        let ground = (highest - noise) * per_db;
        let count = if key.size.0 > 560 {
            RIDGES
        } else {
            RIDGES * 2 / 3
        };
        let points = (key.size.0 as usize / 2).clamp(2, 260);
        let colors = ridge_colors(key.color);
        let floats = |c: u32| [0, 8, 16].map(|shift| (c >> shift & 0xff) as f32);
        // A color for each height, from the ground to the top of the highest hill.
        let table: Vec<[f32; 3]> = (0..256)
            .map(|i| floats(blend(&colors, i as f32 / 255.0)))
            .collect();
        let plot = floats(theme().plot);
        // Blue, green and red times opacity, and opacity.
        let mut pixels = vec![[0.0f32; 4]; w * h];
        let (low, step) = (key.band.0 - key.band.1 / 2.0, key.band.1 / points as f64);
        let oldest = self.count - self.rows.len() as u64;
        for back in (1..count as u64).rev() {
            let number = (key.newest.saturating_sub(back)) * RIDGE_STEP;
            if number < oldest || key.newest < back {
                continue;
            }
            let Some(row) = self.rows.get((number - oldest) as usize) else {
                continue;
            };
            let near = 1.0 - back as f32 / count as f32;
            let narrow = RIDGE_WIDTH + (1.0 - RIDGE_WIDTH) * near;
            let foot = ground - (1.0 - near) * h as f32 * RIDGE_RISE;
            let line: Vec<f32> = (0..points)
                .map(|i| {
                    let from = low + step * i as f64;
                    shown(&row.levels, (row.center, row.rate), from, from + step)
                        .map_or(0.0, |l| (l - noise).max(-2.0) * per_db * narrow)
                })
                .collect();
            let middle = w as f32 / 2.0;
            let height_at = |x: f32| {
                let at = ((x - middle) / narrow / w as f32 + 0.5) * (points - 1) as f32;
                if at < 0.0 || at > (points - 1) as f32 {
                    return None;
                }
                let i = (at as usize).min(points - 2);
                Some(line[i] + (line[i + 1] - line[i]) * (at - i as f32))
            };
            let opacity = 0.2 + 0.8 * near * near;
            let thick = (0.8 + 0.8 * near) * sharp / 2.0;
            let top_of_colors = h as f32 * RIDGE_WIDTH * narrow;
            for x in 0..w {
                let ends = (height_at(x as f32), height_at(x as f32 + 1.0));
                let (Some(a), Some(b)) = ends else { continue };
                let (upper, lower) = (foot - a.max(b) - thick, foot - a.min(b) + thick);
                let from = upper.max(0.0) as usize;
                let to = ((foot + 8.0 * sharp).max(0.0) as usize).min(h);
                for y in from..to {
                    let (y0, pixel) = (y as f32, &mut pixels[y * w + x]);
                    let mut cover = |color: [f32; 3], part: f32| {
                        for (p, c) in pixel.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
                            *p = *p * (1.0 - part) + c * part;
                        }
                    };
                    // The part of this pixel below the line, then the part on it.
                    let below = (y0 + 1.0 - (upper + thick)).clamp(0.0, 1.0);
                    cover(plot, 0.88 * below);
                    let on = (lower.min(y0 + 1.0) - upper.max(y0)).clamp(0.0, 1.0);
                    if on > 0.0 {
                        let height = ((foot - y0) / top_of_colors).clamp(0.0, 1.0);
                        cover(table[(height * 255.0) as usize], on * opacity);
                    }
                }
            }
        }
        let bytes = pixels
            .iter()
            .flat_map(|[b, g, r, a]| {
                let c = |c: &f32| if *a > 0.0 { (c / a) as u8 } else { 0 };
                [c(b), c(g), c(r), (a * 255.0) as u8]
            })
            .collect();
        let image = picture(w as u32, h as u32, bytes);
        if let Some((_, old)) = self.ridge_image.replace((key, image.clone())) {
            cx.drop_image(old, Some(window));
        }
        image
    }

    /// The waterfall as a landscape: the newest row in front, strong signals as hills.
    fn draw_relief(
        &mut self,
        view: View,
        height: u32,
        window: &mut Window,
        cx: &mut App,
    ) -> Arc<RenderImage> {
        let head = self.head();
        if let Some((count, h, old, image)) = &self.relief_image
            && (*count, *h, *old) == (head, height, view)
        {
            return image.clone();
        }
        let (w, h) = (view.width as usize, height as f32);
        let table = view.palette.table();
        let mut pixels = [0, 0, 0, 255].repeat(w * height as usize);
        // Everything below this line is already covered by something nearer.
        let mut covered = vec![height as usize; w];
        let low = view.center - view.span / 2.0;
        let step = view.span / w as f64;
        for (r, row) in self
            .rows
            .iter()
            .rev()
            .skip((self.count - head) as usize)
            .take(DEPTH)
            .enumerate()
        {
            let depth = r as f32 / (DEPTH - 1) as f32;
            let far = 1.0 + (FAR - 1.0) * depth;
            // The inverse of `distance`.
            let near = (1.0 / far - 1.0 / FAR) / (1.0 - 1.0 / FAR);
            let ground = h * SKY + (h - 1.0 - h * SKY) * near;
            let heights: Vec<f32> = (0..w)
                .map(|x| {
                    let from = low + step * x as f64;
                    shown(&row.levels, (row.center, row.rate), from, from + step)
                        .map_or(0.0, |l| view.shade(row, l))
                })
                .collect();
            let middle = w as f32 / 2.0;
            for (x, covered) in covered.iter_mut().enumerate() {
                let u = middle + (x as f32 - middle) * far;
                if u < 0.0 || u >= w as f32 {
                    continue;
                }
                let u = u as usize;
                let level = heights[u];
                let top = (ground - h * 0.36 / far * level).max(0.0) as usize;
                if top >= *covered {
                    continue;
                }
                // Light from the left, and haze in the distance.
                let slope = level - heights[u.saturating_sub(2)];
                let light = (1.0 + slope * 1.6).clamp(0.55, 1.35) * (1.0 - 0.45 * depth);
                let color = table[(level * 255.0) as usize];
                let color = [0, 1, 2].map(|i| ((color[i] as f32 + 13.0) * light).min(255.0) as u8);
                for y in top..*covered {
                    let at = (y * w + x) * 4;
                    pixels[at..at + 3].copy_from_slice(&color);
                }
                *covered = top;
            }
        }
        let image = picture(view.width, height, pixels);
        if let Some((.., old)) =
            self.relief_image
                .replace((self.count, height, view, image.clone()))
        {
            cx.drop_image(old, Some(window));
        }
        image
    }
}

/// Colors of the ridges from the ground to the top.
fn ridge_colors(radio: u32) -> Vec<u32> {
    match &theme().gradient[..] {
        [] => vec![hue().mark, radio, radio, hue().text_strong],
        colors => colors.to_vec(),
    }
}

/// How far away the ground of the 3D view is at a height between 0 (top) and 1; 1 is the front.
fn distance(y: f32) -> f32 {
    let near = ((y - SKY) / (1.0 - SKY)).clamp(0.0, 1.0);
    1.0 / (1.0 / FAR + near * (1.0 - 1.0 / FAR))
}

fn picture(width: u32, height: u32, pixels: Vec<u8>) -> Arc<RenderImage> {
    let image = RgbaImage::from_raw(width, height, pixels).expect("size of the image");
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

/// Shows how often the curve was in each place; newer curves count more.
fn trace_image(
    lines: &[Vec<Option<f32>>],
    (w, h): (u32, u32),
    table: &[[u8; 4]],
) -> Arc<RenderImage> {
    let mut sums = vec![0.0f32; (w * h) as usize];
    let mut total = 0.0;
    for (i, line) in lines.iter().enumerate() {
        let weight = (i + 1) as f32 / lines.len() as f32;
        total += weight;
        let mut last = None;
        for (x, y) in line.iter().enumerate() {
            let y = y.map(|y| y.clamp(0.0, h as f32 - 1.0) as u32);
            if let Some(y) = y {
                let from = last.unwrap_or(y);
                for y in y.min(from)..=y.max(from) {
                    sums[(y * w) as usize + x] += weight;
                }
            }
            last = y;
        }
    }
    let pixels = sums
        .iter()
        .flat_map(|sum| {
            let part = (sum / total * 2.5).min(1.0).sqrt();
            let [b, g, r, _] = table[(40.0 + part * 215.0) as usize];
            [
                b,
                g,
                r,
                if *sum > 0.0 {
                    (70.0 + part * 185.0) as u8
                } else {
                    0
                },
            ]
        })
        .collect();
    picture(w, h, pixels)
}

/// Left and right edge of a channel on the screen, cut to the display.
fn channel(
    frequency: f64,
    edges: (f64, f64),
    x_of: &impl Fn(f64) -> f32,
    right: f32,
) -> (f32, f32) {
    let (from, to) = (x_of(frequency + edges.0), x_of(frequency + edges.1));
    let missing = ((3.0 - (to - from)) / 2.0).max(0.0);
    ((from - missing).max(GUTTER), (to + missing).min(right))
}

/// Strongest level between two frequencies; at least the nearest value. `None` outside the band.
fn strongest(levels: &[f32], (center, rate): (f64, f64), low: f64, high: f64) -> Option<f32> {
    let position = |hz: f64| ((hz - center) / rate + 0.5) * levels.len() as f64;
    let (from, to) = (position(low), position(high));
    if levels.is_empty() || to < 0.0 || from >= levels.len() as f64 {
        return None;
    }
    let from = from.max(0.0) as usize;
    let to = (to.max(0.0) as usize).clamp(from + 1, levels.len().max(from + 1));
    levels.get(from..to)?.iter().copied().reduce(f32::max)
}

/// Level to draw for a pixel: the strongest in it, or a smooth line where one value covers several pixels.
fn shown(levels: &[f32], band: (f64, f64), low: f64, high: f64) -> Option<f32> {
    let position = |hz: f64| ((hz - band.0) / band.1 + 0.5) * levels.len() as f64;
    if position(high) - position(low) >= 1.0 {
        return strongest(levels, band, low, high);
    }
    // The value of a bin belongs to its lower edge: bin n / 2 of n is exactly the center.
    let at = position((low + high) / 2.0);
    if at < 0.0 || at >= levels.len() as f64 {
        return None;
    }
    let (i, part) = (at as usize, at.fract() as f32);
    let next = levels.get(i + 1).unwrap_or(&levels[i]);
    Some(levels[i] + (next - levels[i]) * part)
}

/// Draws relative to the corner of the scope.
struct Pen<'a> {
    left: f32,
    top: f32,
    window: &'a mut Window,
    cx: &'a mut App,
}

impl Pen<'_> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: impl Into<Hsla>) {
        let bounds = Bounds {
            origin: point(px(self.left + x), px(self.top + y)),
            size: size(px(w), px(h)),
        };
        self.window.paint_quad(fill(bounds, color.into()));
    }

    fn curve(&mut self, ys: &[Option<f32>], width: f32, color: impl Into<Hsla>) {
        let color = color.into();
        for part in ys
            .iter()
            .enumerate()
            .collect::<Vec<_>>()
            .split(|p| p.1.is_none())
            .filter(|p| p.len() > 1)
        {
            let mut path = PathBuilder::stroke(px(width));
            for (i, (x, y)) in part.iter().enumerate() {
                let p = point(
                    px(self.left + GUTTER + *x as f32),
                    px(self.top + y.unwrap_or(0.0)),
                );
                if i == 0 {
                    path.move_to(p)
                } else {
                    path.line_to(p)
                }
            }
            if let Ok(path) = path.build() {
                self.window.paint_path(path, color);
            }
        }
    }

    /// Bars that stand on the ground, each as high as the strongest value above it.
    fn bars(&mut self, ys: &[Option<f32>], ground: f32, color: u32) {
        let wide = (ys.len() / 170).max(5);
        for (i, part) in ys.chunks(wide).enumerate() {
            let Some(top) = part.iter().flatten().copied().reduce(f32::min) else {
                continue;
            };
            let top = (top / 3.0).round() * 3.0;
            let x = GUTTER + (i * wide) as f32;
            let width = part.len().min(wide - 1) as f32;
            self.rect(x, top, width, ground - top, rgb(color));
        }
    }

    /// A curve whose color depends on its height; `part` is 0 at the first color and 1 at the last.
    fn graded(
        &mut self,
        ys: &[Option<f32>],
        width: f32,
        colors: &[u32],
        part: impl Fn(f32) -> f32,
    ) {
        const TONES: usize = 16;
        let mut paths: Vec<Option<PathBuilder>> = (0..TONES).map(|_| None).collect();
        let at = |x: usize, y: f32| point(px(self.left + GUTTER + x as f32), px(self.top + y));
        for (x, pair) in ys.windows(2).enumerate() {
            let [Some(a), Some(b)] = *pair else { continue };
            // A steep piece goes through several colors.
            let steps = ((a - b).abs() / 6.0).ceil().max(1.0) as usize;
            for step in 0..steps {
                let y = |n: usize| a + (b - a) * n as f32 / steps as f32;
                let (from, to) = (y(step), y(step + 1));
                let tone = part((from + to) / 2.0).clamp(0.0, 1.0) * (TONES - 1) as f32;
                let path = paths[tone.round() as usize]
                    .get_or_insert_with(|| PathBuilder::stroke(px(width)));
                let x_at = |n: usize| {
                    let p = at(x, 0.0);
                    p.x + px(n as f32 / steps as f32)
                };
                path.move_to(point(x_at(step), at(x, from).y));
                path.line_to(point(x_at(step + 1), at(x, to).y));
            }
        }
        for (i, path) in paths.into_iter().enumerate() {
            if let Some(path) = path.and_then(|p| p.build().ok()) {
                let color = blend(colors, i as f32 / (TONES - 1) as f32);
                self.window.paint_path(path, rgb(color));
            }
        }
    }

    /// Fills the space below a curve.
    fn area(&mut self, ys: &[Option<f32>], bottom: f32, color: Hsla) {
        let mut path = PathBuilder::fill();
        let at = |x: f32, y: f32| point(px(self.left + GUTTER + x), px(self.top + y));
        path.move_to(at(0.0, bottom));
        for (x, y) in ys.iter().enumerate() {
            path.line_to(at(x as f32, y.unwrap_or(bottom)));
        }
        path.line_to(at(ys.len().saturating_sub(1) as f32, bottom));
        path.close();
        if let Ok(path) = path.build() {
            self.window.paint_path(path, color);
        }
    }

    fn shape(&self, text: &str, color: Hsla) -> gpui::ShapedLine {
        let run = TextRun {
            len: text.len(),
            font: font(theme().font.clone()),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        self.window
            .text_system()
            .shape_line(text.to_string().into(), px(small()), &[run], None)
    }

    fn width(&self, text: &str) -> f32 {
        f32::from(self.shape(text, rgb(0).into()).width())
    }

    /// `y` is the line the letters stand on.
    fn text(&mut self, text: &str, x: f32, y: f32, align: TextAlign, color: impl Into<Hsla>) {
        let line = self.shape(text, color.into());
        let width = f32::from(line.width());
        let x = match align {
            TextAlign::Left => x,
            TextAlign::Center => x - width / 2.0,
            TextAlign::Right => x - width,
        };
        let origin = point(px(self.left + x), px(self.top + y - 12.0));
        let _ = line.paint(
            origin,
            px(16.0),
            TextAlign::Left,
            None,
            self.window,
            self.cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_strongest_level() {
        let levels: Vec<f32> = (0..10).map(|i| i as f32).collect();
        let band = (100.0, 10.0); // 95 to 105 Hz, one value per Hz
        assert_eq!(strongest(&levels, band, 95.0, 98.0), Some(2.0));
        assert_eq!(strongest(&levels, band, 96.2, 96.4), Some(1.0));
        assert_eq!(strongest(&levels, band, 90.0, 94.0), None);
        assert_eq!(strongest(&levels, band, 105.0, 106.0), None);
        assert_eq!(strongest(&levels, band, 104.0, 120.0), Some(9.0));
        assert_eq!(strongest(&[], band, 95.0, 98.0), None);
    }

    #[test]
    fn finds_the_middle_of_a_signal() {
        let mut levels = vec![-100.0; 4096];
        // Between two bins, and a stronger neighbor outside of the range.
        (levels[2100], levels[2101], levels[3000]) = (-60.0, -60.0, -20.0);
        let mut scope = Scope::new();
        for _ in 0..50 {
            scope.push(SpectrumFrame {
                center: 1e8,
                sample_rate: 2_048_000,
                levels: levels.clone(),
            });
        }
        // 500 Hz per bin, 2048 is the center.
        let wanted = 1e8 + 52.5 * 500.0;
        let (hz, above) = scope.middle(wanted - 5e3, wanted + 5e3).unwrap();
        assert!((hz - wanted).abs() < 10.0, "{hz}");
        assert!((35.0..=45.0).contains(&above), "{above}");
    }

    #[test]
    fn palettes_start_black_and_end_bright() {
        for palette in Palette::ALL.into_iter().skip(1) {
            let table = palette.table();
            assert_eq!(table[0], [0, 0, 0, 255], "{palette:?}");
            assert!(table[255].iter().take(3).any(|c| *c == 255));
        }
    }

    #[test]
    fn history_is_limited_and_the_scale_follows_the_noise() {
        let mut scope = Scope::new();
        for i in 0..MAX_ROWS as u64 + 100 {
            scope.push_row(crate::sample::frame(145_800_000.0, i % 50));
        }
        assert_eq!(scope.rows.len(), MAX_ROWS);
        assert_eq!(scope.bottom, -122.0);
        let (level, above) = scope.level(145_797_000.0, 145_803_000.0).unwrap();
        assert!(level > -70.0 && above > 40.0, "{level} {above}");
        let live = SpectrumFrame {
            center: 1e8,
            sample_rate: 960_000,
            levels: vec![-60.0; 4096],
        };
        for _ in 0..200 {
            scope.push(live.clone());
        }
        assert_eq!(scope.bottom, -72.0);
    }

    #[test]
    fn colors_fit_strong_and_weak_signals() {
        let sample = {
            let mut scope = Scope::new();
            (0..50).for_each(|i| scope.push_row(crate::sample::frame(145_800_000.0, i)));
            scope.colors(50.0, 50.0)
        };
        assert!(sample.1 > 30.0, "{sample:?}");
        // A station only 13 dB above the noise, as on a small antenna.
        let mut levels = vec![-63.0; 4096];
        levels[1500..2100].fill(-50.0);
        let mut scope = Scope::new();
        for _ in 0..100 {
            scope.push(SpectrumFrame {
                center: 1e8,
                sample_rate: 960_000,
                levels: levels.clone(),
            });
        }
        let (floor, reach) = scope.colors(50.0, 50.0);
        let shade = |level: f32| (level - floor) / reach;
        assert!(
            (0.1..0.3).contains(&shade(-63.0)) && shade(-50.0) > 0.7,
            "{floor} {reach}"
        );
        // A strong station beside the part on the screen changes nothing.
        levels[3500..3700].fill(-15.0);
        scope.seen = (1e8, 480_000.0);
        scope.push(SpectrumFrame {
            center: 1e8,
            sample_rate: 960_000,
            levels,
        });
        assert_eq!(scope.colors(50.0, 50.0), (floor, reach));
        assert!(scope.colors(50.0, 100.0).1 < reach && scope.colors(60.0, 50.0).0 < floor);
    }

    #[test]
    fn rows_keep_their_colors_when_the_radio_moves() {
        let mut scope = Scope::new();
        let frame = |center, level| {
            let mut levels = vec![-63.0; 4096];
            levels[1500..2100].fill(level);
            SpectrumFrame {
                center,
                sample_rate: 960_000,
                levels,
            }
        };
        (0..100).for_each(|_| scope.push_row(frame(99.7e6, -18.0)));
        let strong = scope.colors(50.0, 50.0);
        (0..100).for_each(|_| scope.push_row(frame(98.8e6, -45.0)));
        assert!(scope.colors(50.0, 50.0).1 < strong.1 - 10.0);
        assert!(
            scope
                .rows
                .iter()
                .take(100)
                .all(|r| r.colors == Some(strong))
        );
        assert!(scope.rows.iter().skip(100).all(|r| r.colors.is_none()));
    }

    #[test]
    fn a_new_resolution_leaves_no_bright_row() {
        let mut scope = Scope::new();
        let frame = |bins| SpectrumFrame {
            center: 1e8,
            sample_rate: 960_000,
            levels: vec![-60.0; bins],
        };
        for bins in [8192, 4096, 16384] {
            (0..3).for_each(|_| scope.push(frame(bins)));
            scope.push_row(frame(bins));
        }
        assert!(
            scope
                .rows
                .iter()
                .all(|r| r.levels.iter().all(|l| *l == -60.0))
        );
    }

    #[test]
    fn close_up_levels_are_a_smooth_line() {
        let band = (100.0, 10.0);
        let levels: Vec<f32> = (0..10).map(|i| i as f32).collect();
        assert_eq!(shown(&levels, band, 96.4, 96.6), Some(1.5));
        assert_eq!(shown(&levels, band, 95.0, 98.0), Some(2.0));
        assert_eq!(shown(&levels, band, 104.6, 104.8), Some(9.0));
        assert_eq!(shown(&levels, band, 105.1, 105.2), None);
        assert_eq!(distance(1.0), 1.0);
        assert!((distance(0.0) - FAR).abs() < 1e-5);
    }

    #[test]
    fn shows_the_past_and_finds_moments() {
        let mut scope = Scope::new();
        let frame = |level| SpectrumFrame {
            center: 1e8,
            sample_rate: 960_000,
            levels: vec![level; 4096],
        };
        let level = |scope: &Scope| scope.level(1e8, 1.001e8).unwrap().0;
        (0..100).for_each(|_| scope.push_row(frame(-60.0)));
        let start = Instant::now();
        // Rows as if they had come one second apart.
        for (i, row) in scope.rows.iter_mut().enumerate() {
            row.time = start - Duration::from_secs(100 - i as u64);
        }
        (0..100).for_each(|_| scope.push_row(frame(-30.0)));
        assert_eq!((scope.head(), scope.past()), (200, None));
        assert!((level(&scope) + 30.0).abs() < 1.0);

        let time = start - Duration::from_millis(49_500);
        scope.show_past(Some(time));
        assert_eq!((scope.head(), scope.past()), (51, Some(time)));
        assert_eq!(level(&scope), -60.0);
        // The sound that has not followed yet does not move it back.
        scope.follow_past(None);
        assert_eq!(scope.head(), 51);
        scope.bounds = Bounds {
            origin: point(px(10.0), px(20.0)),
            size: size(px(500.0), px(400.0)),
        };
        let below = 20.0 + (400.0 * SPECTRUM).round() + SCALE;
        let at = |x: f32, y: f32| point(px(x), px(below + y));
        assert_eq!(scope.time_at(at(200.0, 3.5)), Some(scope.rows[47].time));
        assert_eq!(scope.time_at(at(200.0, 51.5)), None);
        assert_eq!(scope.time_at(at(200.0, -5.0)), None);
        assert!(scope.on_time_scale(at(20.0, 5.0)) && !scope.on_time_scale(at(200.0, 5.0)));

        // Older than everything is the oldest row, and rows that are gone do no harm.
        scope.show_past(Some(start - Duration::from_secs(1000)));
        assert_eq!(scope.head(), 1);
        (0..MAX_ROWS).for_each(|_| scope.push_row(frame(-30.0)));
        assert_eq!(scope.head(), scope.count - MAX_ROWS as u64);
        scope.show_past(None);
        assert_eq!(scope.head(), scope.count);
        scope.keep(Duration::from_secs(120));
        assert_eq!(scope.max_rows, 1970);
    }
}
