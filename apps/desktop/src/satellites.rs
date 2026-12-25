// SPDX-License-Identifier: MPL-2.0

//! The Satellites screen: live map, the signal below it, and the coming passes. The orbits are in `orbit`.

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, Stateful, TextAlign, canvas, div, prelude::*, px,
    rgb, rgba,
};

use perfect_sdr_orbit::{Location, View};

use crate::borders::{Border, Part};
use crate::draw::{Brush, drawing, section};
use crate::orbit::{self, Outlook, Pass, SATELLITES};
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

pub fn minutes(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn grid(b: &mut Brush, line: f32) {
    let white = clear(hue().text_strong, 0x12);
    for i in 1..6 {
        b.rect(i as f32 * 60.0, 0.0, line / b.scale, 180.0, white);
        b.rect(0.0, i as f32 * 30.0, 360.0, line / b.scale, white);
    }
}

pub fn home(b: &mut Brush, place: Option<Location>) {
    let Some(place) = place else { return };
    let (x, y) = orbit::spot(place.latitude, place.longitude);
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

pub fn area(b: &mut Brush, parts: &[Vec<(f32, f32)>]) {
    b.shapes(parts, None, None, clear(hue().text_strong, 0x1a));
    b.shapes(parts, Some(1.4), None, rgb(hue().text_strong));
}

/// A text on a map.
fn sign(size: f32) -> Div {
    row()
        .absolute()
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(theme().radius))
        .bg(clear(hue().background, 0xd1))
        .whitespace_nowrap()
        .text_size(px(size))
        .line_height(px((size * 1.2).round()))
}

fn headline() -> Div {
    row()
        .flex_none()
        .h(px(tap(28.0)))
        .px(px(10.0))
        .gap(px(8.0))
        .bg(rgb(hue().header))
        .whitespace_nowrap()
}

fn right_text(text: impl Into<gpui::SharedString>) -> Div {
    row().justify_end().child(text.into())
}

/// What a button that helps is called, and what it does.
pub type Remedy = (&'static str, fn(&mut Station));

impl Station {
    /// Follows another satellite because somebody chose it. A radio that went to QO-100 goes back.
    pub fn track(&mut self, satellite: usize) {
        if !crate::qo100::is_it(satellite) {
            self.at(crate::choice::At::On(Screen::Satellites), Self::leave_qo100);
        }
        if self.went_to.as_ref().is_some_and(|w| w.0 != satellite) {
            self.come_from_satellite();
        }
        self.follow(satellite);
    }

    pub fn follow(&mut self, satellite: usize) {
        self.tracked = satellite;
        self.was_up = self.sky.is_up(satellite, now());
        if let Outlook::Pass(next) = self.sky.outlook(satellite, now()) {
            self.pass = next.number;
        }
    }

    pub fn passes_shown(&self) -> Vec<&Pass> {
        let now = now();
        let lowest = self
            .option("Lowest pass")
            .trim_end_matches('°')
            .parse()
            .unwrap_or(0.0);
        let group = self.option("Satellites shown");
        self.sky
            .passes(now)
            .filter(|p| p.rise < now + self.hours() * 3600.0 && p.highest >= lowest)
            .filter(|p| self.is_on(p.satellite().list))
            .filter(|p| group == "All" || (group == "Weather") == p.satellite().weather())
            .collect()
    }

    pub fn hours(&self) -> f64 {
        self.option("Hours ahead")
            .trim_end_matches(" h")
            .parse()
            .unwrap_or(6.0)
    }

    /// Where to send in Hz, so that one is heard where the receiver listens. The satellite's movement is taken into
    /// account the other way around than for receiving.
    pub fn send_frequency(&self) -> Option<f64> {
        let hz = SATELLITES[self.tracked].send_for(self.listened_mhz())? * 1e6;
        let view = self.sky.view(self.tracked, now());
        let shift = view.filter(|v| v.elevation > -5.0);
        Some(hz - shift.map_or(0.0, |v| v.doppler(hz)))
    }

    /// Where the orbit comes from, and whether something is wrong with it.
    pub fn orbit_note(&self, satellite: usize) -> String {
        match self.sky.epoch(satellite, now()) {
            _ if self.sky.is_loading() => "Loading orbit data".into(),
            None => "No orbit data yet".into(),
            Some((epoch, false)) => format!("Orbit data from {}", date_at(epoch)),
            Some((epoch, true)) => format!("Old orbit data from {}", date_at(epoch)),
        }
    }

    /// The left part: map, frequencies and signal.
    pub fn satellites(&self, cx: &mut Context<Self>) -> Div {
        let signal = self.is_on("Signal");
        if self.is_out(Module::Map) {
            let away = self.away(vec![Module::Map], cx);
            return if signal {
                column().flex_1().min_w_0().child(self.signal_row(cx))
            } else {
                away
            };
        }
        let map = self.live_map(cx);
        column()
            .flex_1()
            .min_w_0()
            .child(if signal {
                map.flex_none().h(px(self.extent(Part::Map)))
            } else {
                map.flex_1().min_h_0()
            })
            .when(signal, |d| {
                d.child(self.border(Border::Part(Part::Map), cx))
                    .child(self.signal_row(cx))
            })
    }

    fn signal_row(&self, cx: &mut Context<Self>) -> Div {
        row()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .when(!self.is_out(Module::Frequencies), |d| {
                d.child(self.frequencies(cx))
                    .child(self.border(Border::Part(Part::Frequencies), cx))
            })
            .child(self.panes(cx))
    }

    pub fn live_map(&self, cx: &mut Context<Self>) -> Div {
        let now = now();
        let index = self.tracked;
        let satellite = &SATELLITES[index];
        let at = self.sky.at(index, now);
        let view = self.sky.view(index, now);
        let up = view.is_some_and(|v| v.elevation > 0.0);
        let outlook = self.sky.outlook(index, now);
        let pass = match outlook {
            Outlook::Pass(pass) => Some(pass),
            _ => None,
        };
        // In its own window it is made to be read from far away.
        let tracker = self.inside.is_some() && self.window.0 > 700.0 && self.window.1 > 380.0;
        let large = match tracker {
            true => (self.window.0 / 1280.0).clamp(1.0, 1.6),
            false => 1.0,
        };
        let (count, time) = match outlook {
            Outlook::NoData => ("No orbit data", String::new()),
            Outlook::NoLocation => ("Enter your location", String::new()),
            Outlook::Fixed(true) => ("Always in view", String::new()),
            Outlook::Fixed(false) => ("Never in view", String::new()),
            Outlook::Never => ("No pass in ten days", String::new()),
            Outlook::Pass(p) if p.rise <= now => ("Sets in", minutes(p.set - now)),
            Outlook::Pass(p) => ("Rises in", minutes(p.rise - now)),
        };

        // Receivers hear a satellite that comes closer at a higher frequency.
        let tuned = self.listened_mhz();
        let frequency = match satellite.channel_at(tuned) {
            Some(_) => tuned,
            None => satellite.channels[0].down,
        };
        let minus = |text: String| text.replace('-', "\u{2212}");
        let seen =
            |text: &dyn Fn(View) -> String| view.map_or("Unknown".into(), |v| minus(text(v)));
        let facts = [
            ("Azimuth", seen(&|v| format!("{:.1}°", v.azimuth))),
            ("Elevation", seen(&|v| format!("{:.1}°", v.elevation))),
            ("Distance", seen(&|v| format!("{:.0} km", v.distance))),
            (
                "Height",
                at.map_or("Unknown".into(), |p| format!("{:.0} km", p.height)),
            ),
            (
                "Doppler",
                if up {
                    seen(&|v| format!("{:+.2} kHz", v.doppler(frequency) * 1e3))
                } else {
                    "Not in view".into()
                },
            ),
            ("Recording", self.pass_recording_words(index).into()),
        ];

        let [past, next] = self.sky.track(index, now);
        let foot = at
            .filter(|_| self.is_on("Footprint"))
            .map(|p| orbit::footprint(&p));
        let dark = self.is_on("Night").then(|| orbit::night(now));
        let names = self.is_on("Names");
        let others: Vec<(&'static str, (f32, f32))> = self
            .satellites_wanted()
            .into_iter()
            .filter(|i| *i != index)
            .filter_map(|i| {
                let place = self.sky.at(i, now)?;
                let spot = orbit::spot(place.latitude, place.longitude);
                Some((SATELLITES[i].name, spot))
            })
            .collect();
        let (name, dot) = (
            satellite.name,
            at.map(|p| orbit::spot(p.latitude, p.longitude)),
        );
        let station = self.sky.home();
        let map = section((0.0, 4.0, 360.0, 168.0), true, move |b| {
            b.land(theme().land, None);
            grid(b, 1.0);
            if let Some(dark) = dark {
                b.shape(&dark, None, rgba(0x0000006b));
            }
            b.shapes(&past, Some(1.3), Some(3.5), rgb(hue().mark));
            b.shapes(&next, Some(1.5), None, rgb(hue().text));
            if let Some(foot) = foot {
                area(b, &foot);
            }
            home(b, station);
            let mut taken: Vec<(f32, f32)> = dot.into_iter().collect();
            for (name, (x, y)) in others {
                b.circle((x, y), b.mark(1.5), None, rgb(hue().text_dim));
                let mut line = y;
                while taken
                    .iter()
                    .any(|t| (t.0 - x).abs() < b.mark(32.0) && (t.1 - line).abs() < b.mark(6.0))
                {
                    line += b.mark(6.0);
                }
                taken.push((x, line));
                if names {
                    let (at, align) = if x > 315.0 {
                        (x - b.mark(4.0), TextAlign::Right)
                    } else {
                        (x + b.mark(4.0), TextAlign::Left)
                    };
                    b.text(
                        name,
                        (at, line + b.mark(2.0)),
                        b.letters(),
                        align,
                        hue().text_dim,
                        Some(theme().sea),
                    );
                }
            }
            let Some(dot) = dot else { return };
            b.circle(dot, b.mark(2.4), None, rgb(hue().text_strong));
            if names {
                b.text(
                    name,
                    (dot.0 - b.mark(6.0), dot.1 - b.mark(4.0)),
                    b.letters(),
                    TextAlign::Right,
                    hue().text_strong,
                    Some(theme().sea),
                );
            }
        });

        let sky = self.is_on("Sky plot").then(|| {
            let way = |from: f64, to: f64| -> Vec<(f32, f32)> {
                (0..=40)
                    .filter_map(|i| {
                        let view = self.sky.view(index, from + (to - from) * i as f64 / 40.0)?;
                        Some(orbit::sky(&view, 74.0, 90.0))
                    })
                    .collect()
            };
            let whole = pass.map_or(Vec::new(), |p| way(p.rise, p.set));
            let done = pass
                .filter(|p| p.rise <= now)
                .map_or(Vec::new(), |p| way(p.rise, now));
            let dot = view.filter(|_| up).map(|v| orbit::sky(&v, 74.0, 90.0));
            div()
                .absolute()
                .left(px(8.0))
                .bottom(px(8.0))
                .size(px(188.0 * large))
                .child(drawing(180.0, move |b| {
                    let middle = (90.0, 90.0);
                    b.circle(middle, 89.0, None, clear(hue().background, 0xf2));
                    b.shape(&[(90.0, 16.0), (90.0, 164.0)], Some(1.0), rgb(hue().line));
                    b.shape(&[(16.0, 90.0), (164.0, 90.0)], Some(1.0), rgb(hue().line));
                    for (radius, color) in
                        [(49.0, hue().line), (25.0, hue().line), (74.0, hue().mark)]
                    {
                        b.circle(middle, radius, Some(1.0), rgb(color));
                    }
                    b.shape(&whole, Some(1.5), rgb(hue().text_dim));
                    b.shape(&done, Some(2.5), rgb(hue().text_strong));
                    if let Some(dot) = dot {
                        b.circle(dot, 4.5, None, rgb(hue().text_strong));
                    }
                    for (name, x, y) in [
                        ("N", 90.0, 13.0),
                        ("E", 171.0, 94.0),
                        ("S", 90.0, 176.0),
                        ("W", 9.0, 94.0),
                    ] {
                        b.text(
                            name,
                            (x, y),
                            12.0 * large,
                            TextAlign::Center,
                            hue().text_soft,
                            None,
                        );
                    }
                }))
        });
        let foot = if tracker {
            // Without a time the words are the news.
            let (label, time) = match time.is_empty() {
                true => ("Now", count),
                false => (count, time.as_str()),
            };
            self.tracker_bar(satellite.name, label, time, facts, cx)
        } else {
            headline()
                .gap(px(22.0))
                .map(|d| match phone() {
                    true => d.h_auto().flex_wrap().gap_y(px(4.0)).py(px(8.0)),
                    false => d.overflow_hidden(),
                })
                .children(facts.map(|(name, value)| {
                    row().flex_none().gap(px(4.0)).child(dim(name)).child(value)
                }))
                .children(self.info("Sky plot", cx))
                .child(div().flex_1())
                .children(self.out_button(Module::Map, cx))
        };
        column()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(rgb(theme().sea))
                    .child(map)
                    .children(sky)
                    .children((!tracker).then(|| {
                        sign(18.0)
                            .left(px(8.0))
                            .top(px(8.0))
                            .font_weight(MEDIUM)
                            .child(self.label(satellite.name, "Map", cx))
                    }))
                    .children((!tracker).then(|| {
                        row()
                            .absolute()
                            .top(px(8.0))
                            .w_full()
                            .justify_center()
                            .child(
                                sign(18.0)
                                    .relative()
                                    .font_weight(MEDIUM)
                                    .child(format!("{count} {time}").trim().to_string()),
                            )
                    }))
                    .child(
                        sign(18.0 * large)
                            .right(px(8.0))
                            .top(px(8.0))
                            .child(format!("{} UTC", clock())),
                    )
                    .child(
                        sign(12.0)
                            .right(px(8.0))
                            .bottom(px(8.0))
                            .text_color(rgb(hue().text_soft))
                            .child(self.orbit_note(index)),
                    ),
            )
            .child(foot)
    }

    /// Below the map in its own window: what one wants to know, large enough to read from across the room.
    fn tracker_bar(
        &self,
        name: &str,
        label: &str,
        time: &str,
        facts: [(&'static str, String); 6],
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = (self.window.0 / 1280.0).clamp(0.72, 1.6);
        let part = |label: gpui::SharedString, value: String, large: f32| {
            let size = large * scale;
            column()
                .flex_none()
                .child(
                    dim(label)
                        .text_size(px((14.0 * scale).max(small())))
                        .line_height(px(19.0 * scale)),
                )
                .child(
                    div()
                        .text_size(px(size))
                        .line_height(px((size * 1.18).round()))
                        .child(value),
                )
        };
        row()
            .flex_none()
            .gap(px(26.0 * scale))
            .px(px(18.0 * scale))
            .py(px(8.0 * scale))
            .bg(rgb(hue().panel))
            .border_t_1()
            .border_color(rgb(hue().line))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(
                div()
                    .text_size(px(30.0 * scale))
                    .line_height(px(40.0 * scale))
                    .font_weight(MEDIUM)
                    .child(name.to_string()),
            )
            .child(
                part(label.to_string().into(), time.to_string(), 42.0)
                    .font_weight(MEDIUM)
                    .text_color(rgb(hue().text_strong)),
            )
            .child(div().flex_1())
            .children(facts.map(|(name, value)| part(name.into(), value, 23.0)))
            .children(self.info("Sky plot", cx))
    }

    pub fn frequencies(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let satellite = &SATELLITES[self.tracked];
        let (tuned, converter) = (self.listened_mhz(), self.converter());
        // Behind a converter this is the frequency on the satellite, without the drift.
        let received = match converter {
            0.0 => self.receiver().map_or(0.0, |r| r.received() / 1e6),
            _ => tuned,
        };
        let current = satellite.channel_at(tuned);
        let line = |cells: [Div; 4]| {
            let [name, down, up, mode] = cells;
            row()
                .w_full()
                .h(px(tap(28.0)))
                .px(px(6.0))
                .whitespace_nowrap()
                .child(name.flex_1())
                .child(down.w(px(64.0)))
                .child(up.w(px(66.0)))
                .child(mode.w(px(48.0)))
        };
        let text = |t: &'static str| div().child(t);
        let rows: Vec<_> = satellite
            .channels
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let hz = (c.down * 1e6 - converter).round();
                let mode = c.receive_mode();
                line([
                    text(c.name),
                    right_text(format!("{:.3}", c.down)),
                    right_text(c.up),
                    right_text(c.mode),
                ])
                .id(("channel", i))
                .border_t_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .when(current == Some(i), |d| d.bg(rgb(hue().row_selected)))
                .on_click(Self::act(cx, move |s| s.jump_with(hz, mode)))
            })
            .collect();
        let listening = if current.is_some() {
            format!("{received:.4} MHz")
        } else {
            "Another frequency".into()
        };
        let sending = self.send_frequency().filter(|_| self.is_on("Follow send"));
        self.scrolls(
            "frequencies",
            column()
                .id("frequencies")
                .flex_none()
                .w(px(self.extent(Part::Frequencies)))
                .bg(rgb(hue().panel))
                .overflow_y_scroll()
                .child(
                    headline()
                        .child(self.title(
                            format!("{} frequencies", satellite.name),
                            "Frequencies",
                            cx,
                        ))
                        .child(div().flex_1())
                        .children(self.out_button(Module::Frequencies, cx)),
                )
                .child(
                    column()
                        .flex_none()
                        .px(px(10.0))
                        .pt(px(4.0))
                        .child(
                            line([
                                text("Use"),
                                right_text("Down"),
                                right_text("Up"),
                                right_text("Mode"),
                            ])
                            .text_color(rgb(hue().text_dim)),
                        )
                        .children(rows)
                        .child(
                            row()
                                .h(px(tap(28.0)))
                                .mt(px(4.0))
                                .px(px(6.0))
                                .justify_between()
                                .border_t_1()
                                .border_color(rgb(hue().line))
                                .child(dim("Listening on"))
                                .child(div().font_weight(MEDIUM).child(listening)),
                        )
                        .children(sending.map(|hz| {
                            row()
                                .h(px(tap(28.0)))
                                .px(px(6.0))
                                .justify_between()
                                .child(dim("Send on"))
                                .child(
                                    div()
                                        .font_weight(MEDIUM)
                                        .child(format!("{:.4} MHz", hz / 1e6)),
                                )
                        }))
                        .children(self.beacon_lines(cx)),
                ),
            cx,
        )
    }

    /// The right part: one pass on a map, all passes as hills and as a table.
    pub fn selected_pass(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.passes_shown();
        let selected = self.sky.pass(self.pass).filter(|p| p.set > now());
        let Some(pass) = selected.or(shown.first().copied()) else {
            return self.no_pass(cx);
        };
        let part = f64::from(self.value(Slider::PassTime)) / 100.0;
        let moment = pass.rise + (pass.set - pass.rise) * part;
        let (satellite, index) = (pass.satellite(), pass.satellite);
        let (at, view) = (self.sky.at(index, moment), self.sky.view(index, moment));
        let minute = |t: f64| clock_at(t)[..5].to_string();
        let tracked = self.tracked == index;

        let way = self.sky.ground(index, pass.rise - 900.0, pass.set + 1500.0);
        let seen = self.sky.ground(index, pass.rise, pass.set);
        let foot = at.map_or(Vec::new(), |p| orbit::footprint(&p));
        let dark = orbit::night(moment);
        let dot = at.map(|p| orbit::spot(p.latitude, p.longitude));
        let station = self.sky.home();
        let map = section((0.0, 9.0, 360.0, 143.0), true, move |b| {
            b.land(theme().land, None);
            grid(b, 1.0);
            b.shape(&dark, None, rgba(0x0000006b));
            b.shapes(&way, Some(1.0), None, rgb(hue().mark));
            b.shapes(&seen, Some(2.3), None, rgb(hue().text_strong));
            area(b, &foot);
            home(b, station);
            if let Some(dot) = dot {
                b.circle(dot, b.mark(2.4), None, rgb(hue().text_strong));
            }
        });
        let heights: Vec<f64> = (0..=40)
            .map(|i| {
                let time = pass.rise + (pass.set - pass.rise) * i as f64 / 40.0;
                self.sky.elevation(index, time)
            })
            .collect();
        let profile = drawing(1.0, move |b| {
            let (w, h) = b.size;
            b.scale = 1.0;
            let line: Vec<_> = heights
                .iter()
                .enumerate()
                .map(|(i, e)| (i as f32 / 40.0 * w, h - *e as f32 * 0.38))
                .collect();
            let mut hill = line.clone();
            hill.extend([(w, h), (0.0, h)]);
            b.shape(&hill, None, rgb(hue().button_lit));
            b.shape(&line, Some(1.0), rgb(hue().text_dim));
            b.rect(0.0, h - 1.0, w, 1.0, rgb(hue().text_dim));
            // The middle of the slider's thumb.
            b.rect(
                4.5 + (w - 9.0) * part as f32 - 0.75,
                0.0,
                1.5,
                h,
                rgb(hue().text_strong),
            );
        });

        let count = format!(
            "{} pass{}",
            shown.len(),
            if shown.len() == 1 { "" } else { "es" }
        );
        column()
            .flex_none()
            .w(px(self.extent(Part::Passes)))
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(
                headline()
                    .pr(px(4.0))
                    .when(!phone(), |d| {
                        d.child(self.title("Selected pass", "Selected pass", cx))
                    })
                    .child(div().text_color(rgb(hue().text_soft)).child(format!(
                        "{}, {} to {}",
                        satellite.name,
                        minute(pass.rise),
                        minute(pass.set)
                    )))
                    .child(div().flex_1())
                    .child(
                        flat(
                            "track",
                            if tracked {
                                "Tracking"
                            } else {
                                either("Track", "Track this satellite")
                            },
                        )
                        .on_click(Self::act(cx, move |s| s.track(index))),
                    )
                    .children(self.out_button(Module::Passes, cx)),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(px(self.extent(Part::PassMap)))
                    .overflow_hidden()
                    .bg(rgb(theme().sea))
                    .child(map)
                    .child(
                        sign(16.0)
                            .left(px(8.0))
                            .top(px(8.0))
                            .font_weight(MEDIUM)
                            .child(satellite.name),
                    )
                    .child(
                        sign(16.0)
                            .right(px(8.0))
                            .top(px(8.0))
                            .child(format!("{} UTC", clock_at(moment))),
                    )
                    .children(view.map(|v| {
                        sign(13.0).left(px(8.0)).bottom(px(8.0)).child(format!(
                            "Azimuth {:.0}°, elevation {:.0}°, {:.0} km",
                            v.azimuth,
                            v.elevation.max(0.0),
                            v.distance
                        ))
                    })),
            )
            .child(self.border(Border::Part(Part::PassMap), cx))
            .child(
                column()
                    .flex_none()
                    .h(px(62.0))
                    .mx(px(10.0))
                    .pt(px(4.0))
                    .child(div().h(px(36.0)).child(profile))
                    .child(row().h(px(20.0)).child(self.slider(Slider::PassTime, cx))),
            )
            .child(
                headline()
                    .justify_between()
                    .child(self.title(format!("Next {} hours", self.hours()), "Pass timeline", cx))
                    .child(div().text_color(rgb(hue().text_soft)).child(count)),
            )
            .child(self.timeline(&shown, cx))
            .child(self.pass_table(&shown, cx))
    }

    /// Why there are no passes, and what helps.
    pub fn why_no_pass(&self) -> (&'static str, Option<Remedy>) {
        let missing = self
            .satellites_wanted()
            .iter()
            .all(|s| matches!(self.sky.outlook(*s, now()), Outlook::NoData));
        if self.sky.is_loading() {
            ("Loading orbit data.", None)
        } else if missing {
            (
                "There is no orbit data yet. It is loaded from the internet once and then kept.",
                Some(("Update", |s| s.update_orbits())),
            )
        } else if self.sky.home().is_none() {
            (
                "Passes are calculated for the place of your station. Enter its grid locator, such as JO40 or JO40ab.",
                Some(("My location", |s| s.open_settings("Station"))),
            )
        } else {
            (
                either(
                    "No pass fits what is chosen under Options.",
                    "No pass fits what is chosen in the tab Passes.",
                ),
                None,
            )
        }
    }

    /// Takes the place of the passes while there are none, and says why.
    fn no_pass(&self, cx: &mut Context<Self>) -> Div {
        let (text, action) = self.why_no_pass();
        let action =
            action.map(|(name, run)| button(name, name, false).on_click(Self::act(cx, run)));
        column()
            .flex_none()
            .w(px(self.extent(Part::Passes)))
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(
                headline()
                    .pr(px(4.0))
                    .child(self.title("Selected pass", "Selected pass", cx))
                    .child(div().flex_1())
                    .children(self.out_button(Module::Passes, cx)),
            )
            .child(
                column()
                    .items_start()
                    .p(px(14.0))
                    .gap(px(10.0))
                    .child(text)
                    .children(action),
            )
    }

    /// Every pass as a hill; higher is better.
    fn timeline(&self, shown: &[&Pass], cx: &mut Context<Self>) -> Stateful<Div> {
        let (now, whole) = (now(), self.hours() * 3600.0);
        // Leaves room for a pass that is running.
        let start = now - whole * 0.04;
        let place = move |time: f64| ((time - start) / whole) as f32;
        let hills: Vec<_> = shown
            .iter()
            .map(|p| {
                let line: Vec<(f32, f32)> = (0..=20)
                    .map(|n| {
                        let t = p.rise + (p.set - p.rise) * n as f64 / 20.0;
                        (place(t), self.sky.elevation(p.satellite, t) as f32)
                    })
                    .collect();
                (p.number == self.pass, line)
            })
            .collect();
        let first = (start / 3600.0).ceil() * 3600.0;
        let hours: Vec<(f32, String)> = (0..6)
            .map(|i| first + i as f64 * 3600.0)
            .filter(|t| *t < start + whole - 300.0)
            .map(|t| (place(t), clock_at(t + 1.0)[..5].to_string()))
            .collect();
        let passes: Vec<(usize, f64, f64)> =
            shown.iter().map(|p| (p.number, p.rise, p.set)).collect();
        let places = self.places.clone();
        let picture = drawing(1.0, move |b| {
            let w = b.size.0;
            b.scale = 1.0;
            for (x, name) in &hours {
                b.rect(x * w, 0.0, 1.0, 56.0, rgb(hue().line));
                b.text(
                    name,
                    ((x * w).max(18.0), 71.0),
                    12.0,
                    TextAlign::Center,
                    hue().text_dim,
                    None,
                );
            }
            b.rect(0.0, 56.0, w, 1.0, rgb(hue().mark));
            for (chosen, hill) in hills {
                let line: Vec<_> = hill.iter().map(|(x, y)| (x * w, 56.0 - y * 0.55)).collect();
                b.shape(
                    &line,
                    None,
                    rgb(if chosen {
                        hue().selected
                    } else {
                        hue().button_lit
                    }),
                );
                b.shape(
                    &line,
                    Some(1.0),
                    rgb(if chosen {
                        hue().text_strong
                    } else {
                        hue().mark
                    }),
                );
            }
            b.rect(place(now) * w, 0.0, 2.0, 56.0, rgb(hue().text_strong));
        });
        div()
            .id("timeline")
            .relative()
            .flex_none()
            .h(px(74.0))
            .overflow_hidden()
            .cursor_pointer()
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Timeline, bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(picture)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let place = this.places.borrow().get(&Place::Timeline).copied();
                    let Some(place) = place else { return };
                    let part = (event.position.x - place.left()) / place.size.width;
                    let t = start + f64::from(part) * whole;
                    // A few pixels beside the hill still count.
                    let near = whole / 150.0;
                    if let Some((index, ..)) = passes
                        .iter()
                        .find(|p| (p.1 - near..=p.2 + near).contains(&t))
                    {
                        this.pass = *index;
                        cx.notify();
                    }
                }),
            )
    }

    fn pass_table(&self, shown: &[&Pass], cx: &mut Context<Self>) -> Stateful<Div> {
        let now = now();
        let line = |cells: [Div; 7]| {
            let [name, rise, wait, highest, length, path, record] = cells;
            if phone() {
                return row()
                    .w_full()
                    .flex_none()
                    .h(px(tap(28.0)))
                    .pl(px(2.0))
                    .whitespace_nowrap()
                    .child(name.flex_1().min_w_0().truncate())
                    .child(rise.w(px(56.0)))
                    .child(wait.w(px(76.0)))
                    .child(highest.w(px(62.0)))
                    .child(record.w(px(66.0)));
            }
            row()
                .w_full()
                .flex_none()
                .h(px(tap(28.0)))
                .px(px(6.0))
                .whitespace_nowrap()
                .child(name.w(px(131.0)))
                .child(rise.w(px(55.0)))
                .child(wait.w(px(86.0)))
                .child(highest.w(px(58.0)))
                .child(length.w(px(58.0)))
                .child(path.flex_1().pl(px(27.0)))
                .child(record.w(px(80.0)))
        };
        let text = |t: &str| div().child(t.to_string());
        let head = line([
            text("Satellite"),
            text("Rise"),
            text("In"),
            right_text("Highest"),
            right_text("Length"),
            text("Path"),
            row()
                .justify_end()
                .child(self.label("Record", "Record pass", cx)),
        ]);
        let rows: Vec<_> = shown
            .iter()
            .map(|p| {
                let i = p.number;
                let wait = p.rise - now;
                let minutes_left = (wait / 60.0) as u64;
                let wait = match minutes_left {
                    _ if wait <= 0.0 => "Now".into(),
                    m if m >= 60 => format!("{} h {:02}", m / 60, m % 60),
                    m => format!("{m} min"),
                };
                let on = self.will_record(p);
                let tick =
                    checkbox("record", on).on_click(Self::act(cx, move |s| s.toggle_pass(i)));
                let color = if wait == "Now" {
                    hue().text_strong
                } else {
                    hue().text_dim
                };
                let side = |time: f64| {
                    let view = self.sky.view(p.satellite, time);
                    view.map_or("", |v| orbit::compass(v.azimuth))
                };
                let path = format!("{} to {}", side(p.rise), side(p.set));
                line([
                    text(p.satellite().name).font_weight(MEDIUM),
                    text(&clock_at(p.rise)[..5]),
                    text(&wait).text_color(rgb(color)),
                    right_text(format!("{:.0}°", p.highest)),
                    right_text(minutes(p.set - p.rise)),
                    text(&path).text_color(rgb(hue().text_soft)),
                    row().justify_end().child(tick),
                ])
                .id(("pass", i))
                .border_t_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .when(i == self.pass, |d| d.bg(rgb(hue().row_selected)))
                .on_click(Self::act(cx, move |s| s.pass = i))
            })
            .collect();
        self.scrolls(
            "passes",
            column()
                .id("passes")
                .flex_1()
                .min_h_0()
                .px(px(10.0))
                .overflow_y_scroll()
                .child(head.text_color(rgb(hue().text_dim)))
                .children(rows),
            cx,
        )
    }
}
