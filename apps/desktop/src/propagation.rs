// SPDX-License-Identifier: MPL-2.0

//! The Propagation screen: is it worth listening on shortwave now, or is it the radio? The calculations are in
//! `perfect_sdr_propagation`, the files come from [`crate::propagation_data`].

use gpui::{Context, Div, TextAlign, div, prelude::*, px, rgb, rgba};
use perfect_sdr_propagation::beacons::{self, BEACONS, FREQUENCIES};
use perfect_sdr_propagation::reports::{
    BANDS, BROADCAST, Condition, HOURS, History, Openings, Reports,
};
use perfect_sdr_propagation::space::{self, Kp, Scales, Sun};
use perfect_sdr_propagation::{Point, distance, verdict, way};

use crate::borders::{Border, Part};
use crate::draw::{Brush, drawing, section};
use crate::orbit::{self, spot};
use crate::propagation_data::{self, Download, File};
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

const HOUR: f64 = 3600.0;
/// After a failure the sources are left alone for this long.
const PAUSE: f64 = 900.0;
/// Reports older than this say nothing about now.
const OLD: f64 = 3.0 * HOUR;

/// Pages for the browser. Their data must not be copied, or there is no way to load it.
pub const PAGES: [(&str, &str); 9] = [
    ("NOAA space weather", "https://www.swpc.noaa.gov"),
    ("SpaceWeatherLive", "https://www.spaceweatherlive.com"),
    ("Solarham", "https://www.solarham.com"),
    ("Australian forecast", "https://www.sws.bom.gov.au"),
    ("Web receivers", "http://rx.linkfanel.net"),
    ("Sporadic E, DXMaps", "https://www.dxmaps.com"),
    ("WSPR Rocks", "https://wspr.rocks"),
    ("Beacon project", "https://www.ncdxf.org/beacon/"),
    (
        "How shortwave travels",
        "https://www.qsl.net/4x4xm/HF-Propagation.htm",
    ),
];

/// What is known about the conditions.
pub struct Propagation {
    kp: Vec<Kp>,
    scales: Option<Scales>,
    sun: Vec<Sun>,
    reports: Reports,
    pub history: History,
    /// When each of [`File::ALL`] was loaded.
    loaded: [Option<f64>; 5],
    openings: Option<Openings>,
    home: Option<Point>,
    download: Option<Download>,
    /// When a download failed last.
    failed: f64,
    /// A page to open in the browser.
    pub open: Option<&'static str>,
}

impl Propagation {
    /// Starts with what was kept from the last time.
    pub fn new() -> Self {
        let mut new = Self {
            kp: Vec::new(),
            scales: None,
            sun: Vec::new(),
            reports: Reports::default(),
            history: History::default(),
            loaded: [None; 5],
            openings: None,
            home: None,
            download: None,
            failed: 0.0,
            open: None,
        };
        new.read();
        new
    }

    fn read(&mut self) {
        for (i, file) in File::ALL.into_iter().enumerate() {
            let Some((text, time)) = propagation_data::kept(file) else {
                continue;
            };
            if self.loaded[i] == Some(time) {
                continue;
            }
            self.loaded[i] = Some(time);
            match file {
                File::Kp => self.kp = space::read_kp(&text),
                File::Scales => self.scales = space::read_scales(&text),
                File::Sun => self.sun = space::read_sun(&text),
                File::Reports => {
                    self.reports = Reports::read(&text);
                    self.home = None;
                }
                File::History => self.history = History::read(&text),
            }
        }
    }

    /// Seconds since a file was loaded.
    fn age(&self, file: File, now: f64) -> f64 {
        let loaded = File::ALL.iter().position(|f| *f == file);
        let age = loaded.and_then(|i| self.loaded[i]).map(|time| now - time);
        // A file from the future says nothing about its age.
        age.filter(|a| *a >= 0.0).unwrap_or(f64::INFINITY)
    }

    pub fn is_loading(&self) -> bool {
        self.download.is_some()
    }

    /// Loads what is old by now. Returns whether there was anything.
    fn load(&mut self, now: f64) -> bool {
        let due: Vec<File> = File::ALL
            .into_iter()
            .filter(|f| self.age(*f, now) > f.lasts())
            .collect();
        if !due.is_empty() && self.download.is_none() {
            self.download = Some(Download::start(due));
        }
        self.download.is_some()
    }

    fn follow(&mut self, now: f64, wanted: bool) -> Option<Result<(), String>> {
        let news = self.download.as_ref().and_then(Download::finished);
        if let Some(result) = &news {
            self.download = None;
            self.read();
            if result.is_err() {
                self.failed = now;
            }
        }
        if wanted && !(0.0..PAUSE).contains(&(now - self.failed)) {
            self.load(now);
        }
        news
    }

    /// The bands around the user, unless nothing recent is known.
    pub fn openings(&self, now: f64) -> Option<&Openings> {
        self.openings
            .as_ref()
            .filter(|_| self.age(File::Reports, now) < OLD)
    }

    /// Disturbances, if they are recent.
    pub fn scales(&self, now: f64) -> Option<Scales> {
        self.scales.filter(|_| self.age(File::Scales, now) < OLD)
    }

    pub fn kp_now(&self, now: f64) -> Option<f64> {
        space::kp_at(&self.kp, now).map(|k| k.value)
    }

    /// The highest expected value of the next 24 hours.
    pub fn kp_ahead(&self, now: f64) -> Option<f64> {
        let ahead = |k: &&Kp| k.time > now && k.time < now + 24.0 * HOUR;
        let values = self.kp.iter().filter(ahead).map(|k| k.value);
        values.reduce(f64::max)
    }

    /// The last known radio flux and number of sunspots, if they are not older than a few days.
    pub fn sun_now(&self, now: f64) -> (Option<f64>, Option<f64>) {
        let recent = || {
            let days = self.sun.iter().rev();
            days.filter(|s| now - s.time < 5.0 * 24.0 * HOUR)
        };
        (
            recent().find_map(|s| s.flux),
            recent().find_map(|s| s.spots),
        )
    }

    /// When the reports and the values of NOAA were loaded.
    pub fn times(&self) -> [Option<f64>; 2] {
        [self.loaded[3], self.loaded[1].or(self.loaded[0])]
    }
}

fn head(title: Div, note: impl Into<gpui::SharedString>) -> Div {
    row()
        .flex_none()
        .h(px(28.0))
        .pl(px(10.0))
        .pr(px(4.0))
        .gap(px(8.0))
        .bg(rgb(hue().header))
        .whitespace_nowrap()
        .overflow_hidden()
        .child(title)
        .child(dim(note))
        .child(div().flex_1())
}

/// Four little boxes, more of them lit the better it is.
pub fn steps(condition: Condition) -> Div {
    row().gap(px(2.0)).children((0..4).map(|i| {
        let lit = i < condition as usize;
        div()
            .w(px(13.0))
            .h(px(8.0))
            .bg(rgb(if lit { hue().text } else { hue().line }))
    }))
}

fn right(width: f32, text: impl Into<gpui::SharedString>) -> Div {
    row().w(px(width)).justify_end().child(text.into())
}

/// 12 345 km
pub fn kilometres(km: f64) -> String {
    let km = (km / 10.0).round() as u32 * 10;
    match km / 1000 {
        0 => format!("{km} km"),
        thousands => format!("{thousands} {:03} km", km % 1000),
    }
}

fn line() -> Div {
    row()
        .flex_none()
        .h(px(tap(27.0)))
        .px(px(6.0))
        .gap(px(either(5.0, 8.0)))
        .whitespace_nowrap()
}

fn ruled(d: Div) -> Div {
    d.border_t_1().border_color(rgb(hue().line))
}

fn sign() -> Div {
    row()
        .absolute()
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(theme().radius))
        .bg(clear(hue().background, 0xd1))
        .whitespace_nowrap()
}

impl Station {
    pub fn home_point(&self) -> Option<Point> {
        self.sky.home().map(|h| (h.latitude, h.longitude))
    }

    /// Keeps the data up to date while somebody looks at it.
    pub fn follow_propagation(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.propagation.open.take() {
            cx.open_url(page);
        }
        if !self.ticks.is_multiple_of(20) {
            return;
        }
        let shown = self.screen == Screen::Propagation
            || Module::of(Screen::Propagation)
                .iter()
                .any(|m| self.is_out(*m));
        let wanted = shown && self.option("Propagation data") == "By itself";
        if let Some(Err(e)) = self.propagation.follow(now(), wanted) {
            log::warn!(target: "propagation", "{e}");
            self.say(format!("Propagation data: {e}"));
        }
        let home = self.home_point();
        if self.propagation.home != home {
            self.propagation.home = home;
            self.propagation.openings = self
                .sky
                .home()
                .filter(|_| !self.propagation.reports.is_empty())
                .map(|h| self.propagation.reports.around(&h));
        }
    }

    /// How old the newest data is.
    pub fn propagation_words(&self) -> String {
        let loaded = self.propagation.loaded.iter().flatten().copied();
        match loaded.reduce(f64::max) {
            Some(time) => crate::sync::ago(now() - time),
            None => "Not yet".into(),
        }
    }

    pub fn update_propagation(&mut self) {
        let text = if self.propagation.load(now()) {
            "Loading the propagation data"
        } else {
            "The propagation data is less than half an hour old"
        };
        self.notice = Some((text.into(), self.ticks));
    }

    /// Position of the band on the map in [`BANDS`].
    pub fn map_band(&self) -> usize {
        let chosen = self.option("Map band");
        BANDS.iter().position(|b| b.name == chosen).unwrap_or(4)
    }

    /// Whether the current radio gets there. One that has not said what it is may.
    pub fn reaches(&self, hz: f64) -> bool {
        let radio = self.current();
        radio.is_some_and(|r| {
            r.range()
                .is_none_or(|(low, high)| (low..=high).contains(&hz))
        })
    }

    pub fn listen_to_beacons(&mut self, frequency: usize) -> Result<(), String> {
        let hz = FREQUENCIES[frequency].1;
        if !self.reaches(hz) {
            return Err(format!("This radio does not reach {} MHz", hz / 1e6));
        }
        self.jump_with(hz, Mode::Cw);
        Ok(())
    }

    /// Title and text of the box at the top right.
    pub fn conditions(&self, now: f64) -> (&'static str, String) {
        if self.sky.home().is_none() {
            return (
                "Where are you?",
                "Enter your grid locator, such as JO40, to see which bands are open around you."
                    .into(),
            );
        }
        match self.propagation.openings(now) {
            Some(openings) => {
                let verdict = verdict(openings, self.propagation.scales(now));
                (verdict.title, verdict.text)
            }
            None if self.propagation.is_loading() => ("Loading", "Asking who hears whom.".into()),
            None => (
                "No recent reports",
                "Press Refresh to load them from the internet. The beacons work without it.".into(),
            ),
        }
    }

    pub fn propagation_screen(&self, cx: &mut Context<Self>) -> Div {
        let here = |m| !self.is_out(m);
        let (magnetic, beacons) = (here(Module::Magnetic), here(Module::Beacons));
        let (bands, broadcast) = (here(Module::Bands), here(Module::Broadcast));
        let map = if here(Module::PropagationMap) {
            self.propagation_map(cx).min_h_0()
        } else {
            self.away(vec![Module::PropagationMap], cx)
        };
        let below = (magnetic || beacons).then(|| {
            row()
                .items_stretch()
                .flex_none()
                .h(px(self.extent(Part::Space)))
                .when(magnetic, |d| {
                    let part = self.magnetic_field(cx);
                    d.child(match beacons {
                        true => part.flex_none().w(px(self.extent(Part::Magnetic))),
                        false => part.flex_1(),
                    })
                })
                .when(magnetic && beacons, |d| {
                    d.child(self.border(Border::Part(Part::Magnetic), cx))
                })
                .when(beacons, |d| d.child(self.beacon_table(cx)))
        });
        let left = column()
            .flex_1()
            .min_w_0()
            .child(map)
            .when(below.is_some(), |d| {
                d.child(self.border(Border::Part(Part::Space), cx))
            })
            .children(below);
        let right = column()
            .flex_none()
            .w(px(self.extent(Part::Bands)))
            .min_h_0()
            .gap(px(3.0))
            .child(self.condition_box(cx))
            .when(bands, |d| {
                let table = self.band_table(cx);
                d.child(if broadcast {
                    table.flex_none()
                } else {
                    table.flex_1()
                })
            })
            .when(broadcast, |d| d.child(self.broadcast_bands(cx)));
        row()
            .items_stretch()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(left)
            .child(self.border(Border::Part(Part::Bands), cx))
            .child(right)
    }

    fn condition_box(&self, cx: &mut Context<Self>) -> Div {
        let (title, text) = self.conditions(now());
        column()
            .flex_none()
            .px(px(14.0))
            .py(px(11.0))
            .gap(px(4.0))
            .bg(rgb(hue().panel))
            .child(
                div()
                    .text_size(px(18.0))
                    .line_height(px(24.0))
                    .font_weight(MEDIUM)
                    .child(title),
            )
            .child(div().text_color(rgb(hue().text_soft)).child(text))
            .when(self.sky.home().is_none(), |d| {
                d.child(
                    row().pt(px(4.0)).child(
                        button("my location", "My location", false)
                            .on_click(Self::act(cx, |s| s.open_settings("Station"))),
                    ),
                )
            })
    }

    /// Draws the ways over which one is heard, and the beacons. `letters` is the size of names if they do not follow
    /// from the size of the map.
    pub fn ways_heard(
        &self,
        now: f64,
        letters: Option<f32>,
    ) -> impl Fn(&mut Brush) + 'static + use<> {
        let band = self.map_band();
        let openings = self.propagation.openings(now);
        let home = self.home_point();
        let heard = openings
            .filter(|_| self.is_on("Heard paths"))
            .map_or(Vec::new(), |o| o.bands[band].heard.clone());
        // A point for every field, brighter with more reports; the weakest first, below the others.
        let most = heard.first().map_or(1.0, |h| f64::from(h.count)).ln_1p();
        let ways: Vec<_> = heard
            .iter()
            .rev()
            .map(|h| {
                let strength = f64::from(h.count).ln_1p() / most;
                let points = home.map_or(Vec::new(), |home| way(home, h.at));
                let points = points.into_iter().map(|p| spot(p.0, p.1));
                (orbit::cut(points), spot(h.at.0, h.at.1), strength)
            })
            .collect();
        let on_band = FREQUENCIES.iter().position(|f| f.0 == BANDS[band].name);
        let sending = on_band.map(|f| beacons::sending(f, now).call);
        let shown = self.is_on("Beacons");
        let names = self.is_on("Names");
        let dark = self.is_on("Night").then(|| orbit::night(now));
        move |b: &mut Brush| {
            b.land(theme().land, None);
            let thin = 1.0 / b.scale;
            let white = clear(hue().text_strong, 0x12);
            for i in 1..6 {
                b.rect(i as f32 * 60.0, 0.0, thin, 180.0, white);
                b.rect(0.0, i as f32 * 30.0, 360.0, thin, white);
            }
            if let Some(dark) = &dark {
                b.shape(dark, None, rgba(0x0000006b));
            }
            for (parts, end, strength) in &ways {
                let opacity = 0x28 + (strength * 160.0) as u32;
                b.shapes(parts, Some(1.3), None, clear(hue().text_strong, opacity));
                b.circle(*end, b.mark(1.1), None, rgb(hue().text));
            }
            for beacon in BEACONS.iter().filter(|_| shown) {
                let (x, y) = spot(beacon.at().0, beacon.at().1);
                let turn = sending == Some(beacon.call) && beacon.active;
                let (fill, edge) = match (turn, beacon.active) {
                    (true, _) => (hue().text_strong, hue().text_strong),
                    (_, true) => (theme().sea, hue().text_soft),
                    _ => (theme().sea, hue().mark),
                };
                let r = b.mark(if turn { 2.2 } else { 1.7 });
                let corners = [(x, y - r), (x + r, y), (x, y + r), (x - r, y), (x, y - r)];
                b.shape(&corners, None, rgb(fill));
                b.shape(&corners, Some(1.2), rgb(edge));
                if names {
                    let (at, align) = if x > 315.0 {
                        (x - b.mark(3.0), TextAlign::Right)
                    } else {
                        (x + b.mark(3.0), TextAlign::Left)
                    };
                    let color = match (turn, beacon.active) {
                        (true, _) => hue().text_strong,
                        (_, true) => hue().text_dim,
                        _ => hue().mark,
                    };
                    b.text(
                        beacon.call,
                        (at, y + b.mark(1.7)),
                        letters.unwrap_or(b.letters() * 0.92),
                        align,
                        color,
                        Some(theme().sea),
                    );
                }
            }
            if let Some((latitude, longitude)) = home {
                let (x, y) = spot(latitude, longitude);
                let arm = b.mark(3.0);
                b.shape(
                    &[(x - arm, y), (x + arm, y)],
                    Some(2.0),
                    rgb(hue().text_strong),
                );
                b.shape(
                    &[(x, y - arm), (x, y + arm)],
                    Some(2.0),
                    rgb(hue().text_strong),
                );
            }
        }
    }

    pub fn propagation_map(&self, cx: &mut Context<Self>) -> Div {
        let now = now();
        let band = self.map_band();
        let openings = self.propagation.openings(now);
        let home = self.home_point();
        let map = section((0.0, 6.0, 360.0, 160.0), false, self.ways_heard(now, None));
        let note = match openings {
            Some(o) => {
                let (count, field) = (o.bands[band].count, o.name());
                let until = self.propagation.times()[0]
                    .map_or(String::new(), |t| clock_at(t)[..5].to_string());
                match phone() {
                    true => format!("{count} reports, {field}, hour before {until} UTC"),
                    false => format!(
                        "{count} reports to and from {field} in the hour before {until} UTC"
                    ),
                }
            }
            None if home.is_none() => "Enter your location to see who is heard".into(),
            None if self.propagation.is_loading() => "Loading reports".into(),
            None => "No recent reports".into(),
        };
        column()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(rgb(theme().sea))
                    .child(map)
                    .child(
                        sign()
                            .left(px(8.0))
                            .top(px(8.0))
                            .text_size(px(18.0))
                            .line_height(px(22.0))
                            .font_weight(MEDIUM)
                            .child(BANDS[band].name),
                    )
                    .child(
                        sign()
                            .left(px(8.0))
                            .bottom(px(8.0))
                            .text_color(rgb(hue().text_soft))
                            .child(note),
                    ),
            )
            .child(self.space_strip(cx))
    }

    /// Below the map: sun and magnetic field in short.
    /// The sun and the magnetic field in a few numbers.
    pub fn space_facts(&self) -> [(&'static str, String); 6] {
        let time = now();
        let p = &self.propagation;
        let (flux, spots) = p.sun_now(time);
        let unknown = || "Unknown".to_string();
        let whole = |v: Option<f64>| v.map_or_else(unknown, |v| format!("{v:.0}"));
        let one = |v: Option<f64>| v.map_or_else(unknown, |v| format!("{v:.1}"));
        let kp = p.kp_now(time);
        let blackout = p.scales(time).map_or_else(unknown, |s| match s.blackout {
            0 => "None".into(),
            n => format!("R{n} of 5"),
        });
        [
            ("Solar flux", whole(flux)),
            ("Sunspots", whole(spots)),
            ("Kp", one(kp)),
            (
                "Magnetic field",
                kp.map_or_else(unknown, |k| space::field(k).into()),
            ),
            ("Next 24 h up to", one(p.kp_ahead(time))),
            ("Radio blackout", blackout),
        ]
    }

    fn space_strip(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.propagation;
        let facts = self.space_facts();
        // The day only if it was not today.
        let source = p.times()[1].map(|t| match date_at(t) == date() {
            true => format!("NOAA, {} UTC", &clock_at(t)[..5]),
            false => format!("NOAA, {}", date_at(t)),
        });
        row()
            .flex_none()
            .map(|d| match phone() {
                true => d.flex_wrap().py(px(5.0)),
                false => d.h(px(28.0)),
            })
            .pl(px(10.0))
            .pr(px(4.0))
            .gap_x(px(either(14.0, 20.0)))
            .bg(rgb(hue().header))
            .whitespace_nowrap()
            .overflow_hidden()
            .children(
                facts.map(|(name, value)| {
                    row().flex_none().gap(px(4.0)).child(dim(name)).child(value)
                }),
            )
            .children((!phone()).then(|| div().flex_1()))
            .children(source.map(|s| dim(s).flex_none()))
            .children(self.out_button(Module::PropagationMap, cx))
    }

    /// Reports on a band for every hour of the last day, the last one is now.
    pub fn band_bars(&self, band: usize, now: f64) -> Vec<Option<u32>> {
        self.propagation.openings(now).map_or(Vec::new(), |o| {
            let mut bars = self.propagation.history.around(o, band, now);
            bars.push(Some(o.bands[band].count));
            bars
        })
    }

    pub fn band_table(&self, cx: &mut Context<Self>) -> Div {
        let now = now();
        let openings = self.propagation.openings(now);
        let chosen = self.map_band();
        let rows: Vec<_> = BANDS
            .iter()
            .enumerate()
            .map(|(i, band)| {
                let opening = openings.map(|o| &o.bands[i]);
                let condition = opening.map(|o| o.condition());
                let bars = self.band_bars(i, now);
                let weak = condition.is_none_or(|c| c <= Condition::Poor);
                ruled(line())
                    .id(band.name)
                    .cursor_pointer()
                    .when(i == chosen, |d| d.bg(rgb(hue().row_selected)))
                    .child(div().w(px(46.0)).font_weight(MEDIUM).child(band.name))
                    .child(steps(condition.unwrap_or(Condition::Closed)))
                    .child(
                        div()
                            .w(px(either(54.0, 66.0)))
                            .when(weak, |d| d.text_color(rgb(hue().text_dim)))
                            .child(condition.map_or("Unknown", Condition::label)),
                    )
                    .child(right(
                        56.0,
                        opening.map_or(String::new(), |o| o.count.to_string()),
                    ))
                    .child(right(
                        74.0,
                        opening
                            .and_then(|o| o.farthest())
                            .map_or(String::new(), kilometres),
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_none()
                            .w(px(either(40.0, 120.0)))
                            .h(px(18.0))
                            .child(hours(bars)),
                    )
                    .on_click(Self::act(cx, move |s| {
                        s.set_option("Map band", BANDS[i].name)
                    }))
            })
            .collect();
        let note = openings.map_or(String::new(), |o| format!("last hour, {}", o.name()));
        column()
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(
                head(self.title("Bands", "Bands", cx), note)
                    .children(self.out_button(Module::Bands, cx)),
            )
            .child(
                column()
                    .px(px(6.0))
                    .pb(px(2.0))
                    .overflow_hidden()
                    .child(
                        line()
                            .text_color(rgb(hue().text_dim))
                            .child(div().w(px(46.0)).child("Band"))
                            .child(div().w(px(either(117.0, 132.0))).child("Condition"))
                            .child(right(56.0, "Reports"))
                            .child(right(74.0, "Farthest"))
                            .child(div().flex_1())
                            .child(either(right(40.0, "24 h"), right(120.0, "Last 24 hours"))),
                    )
                    .children(rows),
            )
    }

    pub fn broadcast_bands(&self, cx: &mut Context<Self>) -> Div {
        let openings = self.propagation.openings(now());
        let rows = BROADCAST.map(|(name, low, high, band)| {
            let condition = openings.map(|o| o.bands[band].condition());
            ruled(line())
                .child(div().w(px(46.0)).font_weight(MEDIUM).child(name))
                .child(dim(format!("{low:.2} to {high:.2}")).w(px(110.0)))
                .child(steps(condition.unwrap_or(Condition::Closed)))
                .child(condition.map_or("Unknown", Condition::label))
        });
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(
                head(
                    self.title("Shortwave broadcast", "Shortwave broadcast", cx),
                    "MHz, from the closest amateur band",
                )
                .children(self.out_button(Module::Broadcast, cx)),
            )
            .child(
                self.scrolls(
                    "broadcast",
                    column()
                        .id("broadcast")
                        .flex_1()
                        .min_h_0()
                        .px(px(6.0))
                        .overflow_y_scroll()
                        .children(rows),
                    cx,
                ),
            )
    }

    pub fn magnetic_field(&self, cx: &mut Context<Self>) -> Div {
        let note = match self.kp_shown(now()).is_empty() {
            true => "No recent values",
            false => "Kp, outlined: forecast",
        };
        column()
            .min_w_0()
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(
                head(self.title("Magnetic field", "Magnetic field", cx), note)
                    .children(self.out_button(Module::Magnetic, cx)),
            )
            .child(div().flex_1().min_h_0().child(self.magnetic_chart()))
    }

    /// The values of some days with the forecast.
    fn kp_shown(&self, time: f64) -> Vec<Kp> {
        let kp = self.propagation.kp.iter();
        kp.filter(|k| k.time > time - 60.0 * HOUR && k.time < time + 48.0 * HOUR)
            .copied()
            .collect()
    }

    pub fn magnetic_chart(&self) -> impl IntoElement + use<> {
        let time = now();
        let shown = self.kp_shown(time);
        drawing(1.0, move |b| {
            b.scale = 1.0;
            let (w, h) = b.size;
            let (left, bottom) = (26.0, h - 22.0);
            let unit = (bottom - 8.0) / 9.0;
            for value in [0u8, 3, 5, 9] {
                let y = bottom - f32::from(value) * unit;
                b.rect(left, y, w - left - 8.0, 1.0, rgb(hue().line));
                b.text(
                    &value.to_string(),
                    (left - 6.0, y + 4.0),
                    11.0,
                    TextAlign::Right,
                    hue().text_dim,
                    None,
                );
            }
            let Some(first) = shown.first() else { return };
            let step = (w - left - 10.0) / shown.len() as f32;
            for (i, k) in shown.iter().enumerate() {
                let x = left + 2.0 + i as f32 * step;
                let (wide, high) = ((step - 2.0).max(1.0), (k.value as f32 * unit).max(1.0));
                let present = (k.time..k.time + 3.0 * HOUR).contains(&time);
                let color = if present {
                    hue().text_strong
                } else {
                    hue().slider
                };
                if k.forecast && !present {
                    let (top, end) = (bottom - high, x + wide);
                    let edge = [(x, bottom), (x, top), (end, top), (end, bottom)];
                    b.shape(&edge, Some(1.0), rgb(color));
                } else {
                    b.rect(x, bottom - high, wide, high, rgb(color));
                }
                if k.time % (24.0 * HOUR) == 0.0 || k == first {
                    // The first one only if the next day leaves room for it.
                    let next = (24.0 - (k.time / HOUR) % 24.0) / 3.0;
                    if next as f32 * step > 44.0 && x + 40.0 < w {
                        b.text(
                            &date_at(k.time)[5..],
                            (x, h - 6.0),
                            11.0,
                            TextAlign::Left,
                            hue().text_dim,
                            None,
                        );
                    }
                }
            }
        })
    }

    pub fn beacon_table(&self, cx: &mut Context<Self>) -> Div {
        let time = now();
        let home = self.home_point();
        let rows: Vec<_> = FREQUENCIES
            .iter()
            .enumerate()
            .map(|(i, (band, hz))| {
                let beacon = beacons::sending(i, time);
                let faint =
                    |d: Div| d.when(!beacon.active, |d| d.text_color(rgb(hue().text_faint)));
                let place = match beacon.active {
                    true => beacon.place.to_string(),
                    false => format!("{}, silent", beacon.place),
                };
                let far = home.map_or(String::new(), |h| kilometres(distance(h, beacon.at())));
                let listening = self.receiver().is_some_and(|r| r.frequency == *hz);
                let reached = self.reaches(*hz);
                let listen = button(*band, if reached { "Listen" } else { "Too low" }, listening)
                    .h(px(tap(21.0)))
                    .w(px(62.0))
                    .when(!reached, |d| d.opacity(0.45))
                    .on_click(Self::act(cx, move |s| {
                        if let Err(e) = s.listen_to_beacons(i) {
                            s.notice = Some((e, s.ticks));
                        }
                    }));
                ruled(line())
                    .child(div().w(px(36.0)).font_weight(MEDIUM).child(*band))
                    .child(right(50.0, format!("{:.3}", hz / 1e6)))
                    .child(faint(
                        div().w(px(62.0)).font_weight(MEDIUM).child(beacon.call),
                    ))
                    .child(faint(div().flex_1().min_w_0().truncate().child(place)))
                    .child(right(72.0, far).text_color(rgb(hue().text_dim)))
                    .child(listen)
            })
            .collect();
        let next = format!("Next in {:.0} s", beacons::remaining(time).ceil());
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(
                head(self.title("Beacons", "Beacons", cx), "sending now")
                    .child(next)
                    .children(self.out_button(Module::Beacons, cx)),
            )
            .child(
                self.scrolls(
                    "beacons",
                    column()
                        .id("beacons")
                        .flex_1()
                        .min_h_0()
                        .px(px(6.0))
                        .overflow_y_scroll()
                        .child(
                            line()
                                .text_color(rgb(hue().text_dim))
                                .child(div().w(px(36.0)).child("Band"))
                                .child(right(50.0, "MHz"))
                                .child(div().w(px(62.0)).child("Callsign"))
                                .child(div().flex_1().child("Place"))
                                .child(right(72.0, "Distance"))
                                .child(div().w(px(62.0))),
                        )
                        .children(rows),
                    cx,
                ),
            )
    }
}

/// A bar for every hour, the last one is now. Hours that are not known stay empty.
pub fn hours(bars: Vec<Option<u32>>) -> impl IntoElement {
    drawing(1.0, move |b| {
        b.scale = 1.0;
        let (w, h) = b.size;
        let most = bars.iter().flatten().max().copied().unwrap_or(0).max(1) as f32;
        let step = w / (HOURS + 1) as f32;
        for (i, count) in bars.iter().enumerate() {
            let Some(count) = count else { continue };
            let high = (*count as f32 / most * (h - 1.0)).max(1.0);
            let color = if i == HOURS {
                hue().text_strong
            } else {
                hue().mark
            };
            b.rect(i as f32 * step, h - high, step - 1.0, high, rgb(color));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_distances() {
        assert_eq!(kilometres(84.0), "80 km");
        assert_eq!(kilometres(2968.0), "2 970 km");
        assert_eq!(kilometres(16_004.0), "16 000 km");
    }
}
