// SPDX-License-Identifier: MPL-2.0

//! The Satellites screen: live map, the signal below it, and the coming passes. The orbits are made up, see `orbit`.

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, Stateful, TextAlign, canvas, div, prelude::*, px,
    rgb, rgba,
};

use crate::borders::{Border, Part};
use crate::draw::{Brush, drawing, section};
use crate::orbit::{self, Pass};
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

const SEA: u32 = 0x0c0c0c;
const LAND: u32 = 0x333333;
const LIGHT_SPEED: f64 = 299_792.458;

fn minutes(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn grid(b: &mut Brush, line: f32) {
    let white = rgba(0xffffff12);
    for i in 1..6 {
        b.rect(i as f32 * 60.0, 0.0, line / b.scale, 180.0, white);
        b.rect(0.0, i as f32 * 30.0, 360.0, line / b.scale, white);
    }
}

fn home(b: &mut Brush) {
    let (x, y) = orbit::spot(orbit::HOME.0, orbit::HOME.1);
    let arm = b.mark(3.0);
    b.shape(&[(x - arm, y), (x + arm, y)], Some(2.0), rgb(0xffffff));
    b.shape(&[(x, y - arm), (x, y + arm)], Some(2.0), rgb(0xffffff));
}

fn area(b: &mut Brush, parts: &[Vec<(f32, f32)>]) {
    b.shapes(parts, None, None, rgba(0xffffff1a));
    b.shapes(parts, Some(1.4), None, rgb(0xffffff));
}

/// A text on a map.
fn sign(size: f32) -> Div {
    row()
        .absolute()
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(2.0))
        .bg(rgba(0x121212d1))
        .whitespace_nowrap()
        .text_size(px(size))
        .line_height(px((size * 1.2).round()))
}

fn headline() -> Div {
    row()
        .flex_none()
        .h(px(28.0))
        .px(px(10.0))
        .gap(px(8.0))
        .bg(rgb(HEAD))
        .whitespace_nowrap()
}

fn right_text(text: impl Into<gpui::SharedString>) -> Div {
    row().justify_end().child(text.into())
}

impl Station {
    pub fn track(&mut self, satellite: usize) {
        self.tracked = satellite;
        let next = orbit::next(satellite, self.seconds());
        self.pass = orbit::passes()
            .iter()
            .position(|p| std::ptr::eq(p, next))
            .unwrap_or(0);
    }

    fn passes_shown(&self) -> Vec<(usize, &'static Pass)> {
        let now = self.seconds();
        let lowest = self
            .option("Lowest pass")
            .trim_end_matches('°')
            .parse()
            .unwrap_or(0.0);
        let group = self.option("Satellites shown");
        orbit::passes()
            .iter()
            .enumerate()
            .filter(|(_, p)| p.set > now && p.rise < self.hours() * 3600.0 && p.highest >= lowest)
            .filter(|(_, p)| group == "All" || (group == "Weather") == p.satellite().weather)
            .collect()
    }

    fn hours(&self) -> f64 {
        self.option("Hours ahead")
            .trim_end_matches(" h")
            .parse()
            .unwrap_or(6.0)
    }

    /// Clock time of a moment of the sample passes.
    fn time_of(&self, seconds: f64) -> f64 {
        now() - self.seconds() + seconds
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
        let now = self.seconds();
        let pass = orbit::next(self.tracked, now);
        let (satellite, at) = (pass.satellite(), pass.at(now));
        let up = (pass.rise..=pass.set).contains(&now);
        let count = if up {
            format!("Sets in {}", minutes(pass.set - now))
        } else {
            format!("Rises in {}", minutes(pass.rise - now))
        };

        // Receivers hear a satellite that comes closer at a higher frequency.
        let tuned = self.receiver().map_or(0.0, |r| r.frequency / 1e6);
        let channel = satellite
            .channels
            .iter()
            .find(|c| (c.down - tuned).abs() < 0.02)
            .unwrap_or(&satellite.channels[0]);
        let doppler = -pass.speed(now) / LIGHT_SPEED * channel.down * 1e3;
        let minus = |text: String| text.replace('-', "\u{2212}");
        let facts = [
            ("Azimuth", format!("{:.1}°", at.azimuth)),
            ("Elevation", minus(format!("{:.1}°", at.elevation))),
            ("Distance", format!("{:.0} km", at.distance)),
            ("Height", format!("{:.0} km", satellite.height)),
            (
                "Doppler",
                if up {
                    minus(format!("{doppler:+.2} kHz"))
                } else {
                    "Not in view".into()
                },
            ),
            (
                "Recording",
                if self.is_on("Automatic") {
                    "By itself".into()
                } else {
                    "Off".into()
                },
            ),
        ];

        let period = pass.period();
        let past = orbit::ground(pass, now - period * 0.45, now);
        let next = orbit::ground(pass, now, now + period * 1.5);
        let foot = self
            .is_on("Footprint")
            .then(|| orbit::footprint(&at, satellite.height));
        let dark = self
            .is_on("Night")
            .then(|| orbit::night(crate::station::now()));
        let names = self.is_on("Names");
        let mut others: Vec<(&'static str, (f32, f32))> = Vec::new();
        for (i, other) in orbit::SATELLITES
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.tracked)
        {
            let place = orbit::next(i, now).at(now);
            others.push((other.name, orbit::spot(place.latitude, place.longitude)));
        }
        let (name, dot) = (satellite.name, orbit::spot(at.latitude, at.longitude));
        let map = section((0.0, 4.0, 360.0, 168.0), true, move |b| {
            b.land(LAND, None);
            grid(b, 1.0);
            if let Some(dark) = dark {
                b.shape(&dark, None, rgba(0x0000006b));
            }
            b.shapes(&past, Some(1.3), Some(3.5), rgb(0x8a8a8a));
            b.shapes(&next, Some(1.5), None, rgb(TEXT));
            if let Some(foot) = foot {
                area(b, &foot);
            }
            home(b);
            let mut taken: Vec<(f32, f32)> = vec![dot];
            for (name, (x, y)) in others {
                b.circle((x, y), b.mark(1.5), None, rgb(0xb0b0b0));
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
                        12.5,
                        align,
                        0xb0b0b0,
                        Some(SEA),
                    );
                }
            }
            b.circle(dot, b.mark(2.4), None, rgb(0xffffff));
            if names {
                b.text(
                    name,
                    (dot.0 - b.mark(6.0), dot.1 - b.mark(4.0)),
                    12.5,
                    TextAlign::Right,
                    0xffffff,
                    Some(SEA),
                );
            }
        });

        let sky = self.is_on("Sky plot").then(|| {
            let way = |to: f64| -> Vec<(f32, f32)> {
                (0..=40)
                    .map(|i| {
                        orbit::sky(
                            &pass.at(pass.rise + (to - pass.rise) * i as f64 / 40.0),
                            74.0,
                            90.0,
                        )
                    })
                    .collect()
            };
            let (whole, done) = (way(pass.set), if up { way(now) } else { Vec::new() });
            let dot = orbit::sky(&at, 74.0, 90.0);
            div()
                .absolute()
                .left(px(8.0))
                .bottom(px(8.0))
                .size(px(188.0))
                .child(drawing(180.0, move |b| {
                    let middle = (90.0, 90.0);
                    b.circle(middle, 89.0, None, rgba(0x121212f2));
                    b.shape(&[(90.0, 16.0), (90.0, 164.0)], Some(1.0), rgb(0x404040));
                    b.shape(&[(16.0, 90.0), (164.0, 90.0)], Some(1.0), rgb(0x404040));
                    for (radius, color) in [(49.0, 0x404040), (25.0, 0x404040), (74.0, 0x7a7a7a)] {
                        b.circle(middle, radius, Some(1.0), rgb(color));
                    }
                    b.shape(&whole, Some(1.5), rgb(DIM));
                    b.shape(&done, Some(2.5), rgb(0xffffff));
                    if up {
                        b.circle(dot, 4.5, None, rgb(0xffffff));
                    }
                    for (name, x, y) in [
                        ("N", 90.0, 13.0),
                        ("E", 171.0, 94.0),
                        ("S", 90.0, 176.0),
                        ("W", 9.0, 94.0),
                    ] {
                        b.text(name, (x, y), 12.0, TextAlign::Center, VALUE, None);
                    }
                }))
        });
        column()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(rgb(SEA))
                    .child(map)
                    .children(sky)
                    .child(
                        sign(18.0)
                            .left(px(8.0))
                            .top(px(8.0))
                            .font_weight(MEDIUM)
                            .child(self.label(satellite.name, "Map", cx)),
                    )
                    .child(
                        row()
                            .absolute()
                            .top(px(8.0))
                            .w_full()
                            .justify_center()
                            .child(sign(18.0).relative().font_weight(MEDIUM).child(count)),
                    )
                    .child(
                        sign(18.0)
                            .right(px(8.0))
                            .top(px(8.0))
                            .child(format!("{} UTC", clock())),
                    )
                    .child(
                        sign(12.0)
                            .right(px(8.0))
                            .bottom(px(8.0))
                            .text_color(rgb(VALUE))
                            .child("Sample orbits"),
                    ),
            )
            .child(
                headline()
                    .gap(px(22.0))
                    .overflow_hidden()
                    .children(facts.map(|(name, value)| {
                        row().flex_none().gap(px(4.0)).child(dim(name)).child(value)
                    }))
                    .children(self.info("Sky plot", cx))
                    .child(div().flex_1())
                    .children(self.out_button(Module::Map, cx)),
            )
    }

    pub fn frequencies(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let now = self.seconds();
        let pass = orbit::next(self.tracked, now);
        let satellite = pass.satellite();
        let tuned = self.receiver().map_or(0.0, |r| r.frequency / 1e6);
        let current = satellite
            .channels
            .iter()
            .position(|c| (c.down - tuned).abs() < 0.003);
        let up = (pass.rise..=pass.set).contains(&now);
        // The radio itself does not follow yet, so a real one gets its true frequency here.
        let sample = self.current().is_some_and(Radio::is_sample);
        let shift = if sample && up && self.is_on("Doppler") {
            -pass.speed(now) / LIGHT_SPEED * tuned
        } else {
            0.0
        };
        let line = |cells: [Div; 4]| {
            let [name, down, up, mode] = cells;
            row()
                .w_full()
                .h(px(28.0))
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
                let (hz, mode) = (
                    (c.down * 1e6).round(),
                    match c.mode {
                        "USB" => Mode::Usb,
                        "CW" => Mode::Cw,
                        _ => Mode::Nfm,
                    },
                );
                line([
                    text(c.name),
                    right_text(format!("{:.3}", c.down)),
                    right_text(c.up),
                    right_text(c.mode),
                ])
                .id(("channel", i))
                .border_t_1()
                .border_color(rgb(LINE))
                .cursor_pointer()
                .when(current == Some(i), |d| d.bg(rgb(ROW)))
                .on_click(Self::act(cx, move |s| s.jump_with(hz, mode)))
            })
            .collect();
        let listening = if current.is_some() {
            format!("{:.4} MHz", tuned + shift)
        } else {
            "Another frequency".into()
        };
        column()
            .id("frequencies")
            .flex_none()
            .w(px(self.extent(Part::Frequencies)))
            .bg(rgb(PANEL))
            .overflow_y_scroll()
            .child(
                headline()
                    .child(self.title(format!("{} frequencies", satellite.name), "Frequencies", cx))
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
                        .text_color(rgb(DIM)),
                    )
                    .children(rows)
                    .child(
                        row()
                            .h(px(28.0))
                            .mt(px(4.0))
                            .px(px(6.0))
                            .justify_between()
                            .border_t_1()
                            .border_color(rgb(LINE))
                            .child(dim("Listening on"))
                            .child(div().font_weight(MEDIUM).child(listening)),
                    ),
            )
    }

    /// The right part: one pass on a map, all passes as hills and as a table.
    pub fn selected_pass(&self, cx: &mut Context<Self>) -> Div {
        let pass = &orbit::passes()[self.pass];
        let part = f64::from(self.value(Slider::PassTime)) / 100.0;
        let moment = pass.rise + (pass.set - pass.rise) * part;
        let (satellite, at) = (pass.satellite(), pass.at(moment));
        let minute = |t: f64| clock_at(self.time_of(t))[..5].to_string();
        let tracked = self.tracked == pass.satellite;
        let index = pass.satellite;

        let way = orbit::ground(pass, pass.rise - 900.0, pass.set + 1500.0);
        let seen = orbit::ground(pass, pass.rise, pass.set);
        let foot = orbit::footprint(&at, satellite.height);
        let dark = orbit::night(self.time_of(moment));
        let dot = orbit::spot(at.latitude, at.longitude);
        let map = section((0.0, 9.0, 360.0, 143.0), true, move |b| {
            b.land(LAND, None);
            grid(b, 1.0);
            b.shape(&dark, None, rgba(0x0000006b));
            b.shapes(&way, Some(1.0), None, rgb(0x8a8a8a));
            b.shapes(&seen, Some(2.3), None, rgb(0xffffff));
            area(b, &foot);
            home(b);
            b.circle(dot, b.mark(2.4), None, rgb(0xffffff));
        });
        let heights: Vec<f64> = (0..=40)
            .map(|i| {
                pass.at(pass.rise + (pass.set - pass.rise) * i as f64 / 40.0)
                    .elevation
                    .max(0.0)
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
            b.shape(&hill, None, rgb(0x484848));
            b.shape(&line, Some(1.0), rgb(DIM));
            b.rect(0.0, h - 1.0, w, 1.0, rgb(DIM));
            // The middle of the slider's thumb.
            b.rect(
                4.5 + (w - 9.0) * part as f32 - 0.75,
                0.0,
                1.5,
                h,
                rgb(0xffffff),
            );
        });

        let shown = self.passes_shown();
        let count = format!(
            "{} sample pass{}",
            shown.len(),
            if shown.len() == 1 { "" } else { "es" }
        );
        column()
            .flex_none()
            .w(px(self.extent(Part::Passes)))
            .min_h_0()
            .bg(rgb(PANEL))
            .child(
                headline()
                    .pr(px(4.0))
                    .child(self.title("Selected pass", "Selected pass", cx))
                    .child(div().text_color(rgb(0xb8b8b8)).child(format!(
                        "{}, {} to {}, sample",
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
                                "Track this satellite"
                            },
                        )
                        .on_click(Self::act(cx, move |s| s.tracked = index)),
                    )
                    .children(self.out_button(Module::Passes, cx)),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(px(self.extent(Part::PassMap)))
                    .overflow_hidden()
                    .bg(rgb(SEA))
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
                            .child(format!("{} UTC", clock_at(self.time_of(moment)))),
                    )
                    .child(sign(13.0).left(px(8.0)).bottom(px(8.0)).child(format!(
                        "Azimuth {:.0}°, elevation {:.0}°, {:.0} km",
                        at.azimuth,
                        at.elevation.max(0.0),
                        at.distance
                    ))),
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
                    .child(div().text_color(rgb(0xb8b8b8)).child(count)),
            )
            .child(self.timeline(&shown, cx))
            .child(self.pass_table(&shown, cx))
    }

    /// Every pass as a hill; higher is better.
    fn timeline(&self, shown: &[(usize, &'static Pass)], cx: &mut Context<Self>) -> Stateful<Div> {
        let (now, whole) = (self.seconds(), self.hours() * 3600.0);
        let hills: Vec<_> = shown
            .iter()
            .map(|(i, p)| {
                let line: Vec<(f32, f32)> = (0..=20)
                    .map(|n| {
                        let t = p.rise + (p.set - p.rise) * n as f64 / 20.0;
                        ((t / whole) as f32, p.at(t).elevation.max(0.0) as f32)
                    })
                    .collect();
                (*i == self.pass, line)
            })
            .collect();
        let start = self.time_of(0.0);
        let first = 3600.0 - start.rem_euclid(3600.0);
        let hours: Vec<(f32, String)> = (0..6)
            .map(|i| first + i as f64 * 3600.0)
            .filter(|t| *t < whole - 300.0)
            .map(|t| {
                (
                    (t / whole) as f32,
                    clock_at(start + t + 1.0)[..5].to_string(),
                )
            })
            .collect();
        let passes: Vec<(usize, f64, f64)> =
            shown.iter().map(|(i, p)| (*i, p.rise, p.set)).collect();
        let places = self.places.clone();
        let picture = drawing(1.0, move |b| {
            let w = b.size.0;
            b.scale = 1.0;
            for (x, name) in &hours {
                b.rect(x * w, 0.0, 1.0, 56.0, rgb(LINE));
                b.text(
                    name,
                    ((x * w).max(18.0), 71.0),
                    12.0,
                    TextAlign::Center,
                    DIM,
                    None,
                );
            }
            b.rect(0.0, 56.0, w, 1.0, rgb(0x5a5a5a));
            for (chosen, hill) in hills {
                let line: Vec<_> = hill.iter().map(|(x, y)| (x * w, 56.0 - y * 0.55)).collect();
                b.shape(&line, None, rgb(if chosen { SELECTED } else { 0x4a4a4a }));
                b.shape(
                    &line,
                    Some(1.0),
                    rgb(if chosen { 0xffffff } else { 0x8a8a8a }),
                );
            }
            b.rect((now / whole) as f32 * w, 0.0, 2.0, 56.0, rgb(0xffffff));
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
                    let t = f64::from((event.position.x - place.left()) / place.size.width) * whole;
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

    fn pass_table(
        &self,
        shown: &[(usize, &'static Pass)],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let now = self.seconds();
        let line = |cells: [Div; 7]| {
            let [name, rise, wait, highest, length, path, record] = cells;
            row()
                .w_full()
                .flex_none()
                .h(px(28.0))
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
            .map(|&(i, p)| {
                let wait = p.rise - now;
                let minutes_left = (wait / 60.0) as u64;
                let wait = match minutes_left {
                    _ if wait <= 0.0 => "Now".into(),
                    m if m >= 60 => format!("{} h {:02}", m / 60, m % 60),
                    m => format!("{m} min"),
                };
                let on = self.recorded.contains(&i);
                let tick = checkbox("record", on).on_click(Self::act(cx, move |s| {
                    if !s.recorded.remove(&i) {
                        s.recorded.insert(i);
                    }
                }));
                let color = if wait == "Now" { 0xffffff } else { DIM };
                let path = format!(
                    "{} to {}",
                    orbit::compass(p.at(p.rise).azimuth),
                    orbit::compass(p.at(p.set).azimuth)
                );
                line([
                    text(p.satellite().name).font_weight(MEDIUM),
                    text(&clock_at(self.time_of(p.rise))[..5]),
                    text(&wait).text_color(rgb(color)),
                    right_text(format!("{:.0}°", p.highest)),
                    right_text(minutes(p.set - p.rise)),
                    text(&path).text_color(rgb(0xb8b8b8)),
                    row().justify_end().child(tick),
                ])
                .id(("pass", i))
                .border_t_1()
                .border_color(rgb(LINE))
                .cursor_pointer()
                .when(i == self.pass, |d| d.bg(rgb(ROW)))
                .on_click(Self::act(cx, move |s| s.pass = i))
            })
            .collect();
        column()
            .id("passes")
            .flex_1()
            .min_h_0()
            .px(px(10.0))
            .overflow_y_scroll()
            .child(head.text_color(rgb(DIM)))
            .children(rows)
    }
}
