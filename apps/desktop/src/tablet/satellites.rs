// SPDX-License-Identifier: MPL-2.0

//! The Satellites screen: the coming passes on the left, the map with the tracked satellite beside them, and QO-100.

use gpui::{Context, Div, Stateful, TextAlign, div, prelude::*, px, relative, rgb, rgba};

use super::*;
use crate::draw::{Brush, drawing};
use crate::orbit::{self, Outlook, Pass, SATELLITES};
use crate::passes;
use crate::qo100;
use crate::satellites::{grid, home};

pub(super) fn minute(time: f64) -> String {
    clock_at(time)[..5].to_string()
}

/// How long it takes, for people: "22 min", "1 h 30".
pub(super) fn wait(seconds: f64) -> String {
    match (seconds.max(0.0) / 60.0).ceil() as u64 {
        m if m >= 60 => format!("{} h {:02}", m / 60, m % 60),
        m => format!("{m} min"),
    }
}

/// Where the middle of the map is by itself: near the station, unless the satellite would not be on it.
fn middle(home: Option<(f32, f32)>, satellite: Option<(f32, f32)>) -> (f32, f32) {
    let near = |h: (f32, f32), s: (f32, f32)| (h.0 - s.0).abs() < 50.0 && (h.1 - s.1).abs() < 35.0;
    match (home, satellite) {
        (Some(h), Some(s)) if !near(h, s) => s,
        (Some(h), _) => h,
        (None, Some(s)) => s,
        (None, None) => (188.0, 46.0),
    }
}

impl Station {
    /// The color of what belongs to the radio of this screen.
    pub(super) fn mark_color(&self) -> u32 {
        self.current().map_or(hue().text_strong, Radio::color)
    }

    /// The pass that the list, the map and the numbers are about.
    pub fn pass_in_view(&self) -> Option<Pass> {
        let chosen = self.sky.pass(self.pass);
        let chosen = chosen.filter(|p| p.satellite == self.tracked && p.set > now());
        let next = match self.sky.outlook(self.tracked, now()) {
            Outlook::Pass(pass) => Some(pass),
            _ => None,
        };
        // Rather one that the list shows than one that is left out for being too low.
        let shown = self.passes_shown().into_iter();
        let listed = shown
            .filter(|p| p.satellite == self.tracked && p.set > now())
            .find(|_| desk());
        chosen.or(listed).or(next).copied()
    }

    /// Goes from QO-100 back to the satellites that come by.
    pub(super) fn to_the_passes(&mut self) {
        let to = self.tablet.before.take();
        let other = (0..SATELLITES.len()).find(|i| !qo100::is_it(*i));
        if let Some(i) = to.or(other) {
            self.track(i)
        }
    }

    /// The slider goes along with the time, until somebody moves it.
    pub(super) fn follow_moment(&mut self) {
        if !self.tablet.ahead {
            let part = self.pass_in_view().map_or(0.0, |p| {
                ((now() - p.rise) / (p.set - p.rise)).clamp(0.0, 1.0) * 100.0
            });
            self.set_value(Slider::PassTime, part as f32);
            self.tablet.ahead = false;
        }
    }

    pub(super) fn satellite_screen(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.follow_moment();
        let hours = format!(
            "{}, above {} {DOWN}",
            self.option("Hours ahead"),
            self.option("Lowest pass")
        );
        let doppler = self.is_on("Doppler");
        let open = self.tablet.sheet;
        let head = self
            .head(Some("Satellites"), cx)
            .child(self.radio_button(cx))
            .child(div().flex_1())
            .child(self.sheet_button(
                "passes",
                Sheet::Passes,
                pill("passes", hours, open == Some(Sheet::Passes)),
                cx,
            ))
            .child(self.sheet_button(
                "on map",
                Sheet::OnMap,
                pill(
                    "on map",
                    format!("On the map {DOWN}"),
                    open == Some(Sheet::OnMap),
                ),
                cx,
            ))
            .child(
                pill("doppler", "Doppler", doppler)
                    .on_click(Self::act(cx, |s| s.toggle("Doppler"))),
            )
            .children(self.info("Doppler", cx));
        let upright = self.is_upright();
        let listening = self.tablet.listening && self.has_receiver_here();
        let list = self.pass_list(cx);
        let map = self.wide_map(listening, cx);
        let map = match listening {
            true => map.flex_grow(0.8).flex_basis(px(0.0)),
            false => map.flex_1(),
        };
        let signal = listening.then(|| div().flex().flex_1().min_h_0().child(self.panes(cx)));
        let bar = listening.then(|| self.channel_bar(cx));
        let main = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(10.0)))
            .child(map.min_h_0())
            .children(signal)
            .children(bar);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)));
        let body = match upright {
            true => body
                .flex_col()
                .child(main)
                .child(list.w_full().h(relative(0.36))),
            false => body
                .child(list.w(px(if self.window.0 < wide(1250.0) {
                    310.0
                } else {
                    350.0
                })))
                .child(main),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The tracked satellite, and below it the others that come by.
    pub(super) fn pass_list(&self, cx: &mut Context<Self>) -> Div {
        let now = now();
        let index = self.tracked;
        let listening = self.tablet.listening;
        let about = match (self.pass_in_view(), self.sky.outlook(index, now)) {
            (Some(p), _) if p.rise <= now => format!("Overhead now, {} left", wait(p.set - now)),
            (Some(p), _) => format!("Rises in {}, up to {:.0}°", wait(p.rise - now), p.highest),
            (_, Outlook::NoLocation) => "Your location is missing".into(),
            (_, Outlook::Fixed(true)) => "Always in view".into(),
            (_, Outlook::Fixed(false)) => "Never in view".into(),
            (_, Outlook::NoData) => self.orbit_note(index),
            _ => "No pass in ten days".into(),
        };
        let first = SATELLITES[index].channels.first();
        let top = card()
            .id("tracked")
            .flex_none()
            .p(px(tight(14.0)))
            .when(!listening, |d| {
                d.border_2()
                    .border_color(rgb(self.mark_color()))
                    .p(px(tight(12.0)))
            })
            .cursor_pointer()
            .child(
                row()
                    .gap(px(tight(10.0)))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(
                                bold(SATELLITES[index].name)
                                    .text_size(px(letters(19.0)))
                                    .line_height(px(wide(25.0)))
                                    .text_color(rgb(hue().text_strong)),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_color(rgb(self.mark_color()))
                                    .child(about),
                            ),
                    )
                    .children(first.map(|c| self.listen_chip(c, "Listen", listening, cx))),
            )
            .on_click(Self::act(cx, |s| {
                s.tablet.listening = false;
                s.tablet.ahead = false;
            }));
        let shown = self.passes_shown();
        let current = self.pass_in_view().map(|p| p.number);
        let rows: Vec<_> = shown
            .iter()
            .filter(|p| desk() || Some(p.number) != current)
            .map(|p| {
                let chosen = Some(p.number) == current;
                let (number, satellite) = (p.number, p.satellite);
                let left = match p.rise - now {
                    s if s <= 0.0 => "Now".to_string(),
                    s => wait(s),
                };
                let on = self.will_record(p);
                let about = format!(
                    "{}, up to {:.0}°, {}",
                    minute(p.rise),
                    p.highest,
                    wait(p.set - p.rise)
                );
                line()
                    .id(("pass", number))
                    .cursor_pointer()
                    .when(desk(), |d| d.px(px(9.0)))
                    .when(chosen, |d| d.bg(rgb(hue().button)).rounded(px(7.0)))
                    .child(two_lines(p.satellite().name, about))
                    .child(dim(left).flex_none())
                    .child(
                        self.record_mark(on)
                            .on_click(Self::act(cx, move |s| s.toggle_pass(number))),
                    )
                    .on_click(Self::act(cx, move |s| {
                        s.track(satellite);
                        s.pass = number;
                        s.tablet.ahead = false;
                    }))
            })
            .collect();
        let none = shown.is_empty().then(|| self.pass_help(cx));
        let always = self
            .satellites_wanted()
            .into_iter()
            .filter(|i| matches!(self.sky.outlook(*i, now), Outlook::Fixed(_)) || qo100::is_it(*i));
        let always: Vec<_> = always
            .map(|i| {
                let about = match self.sky.view(i, now) {
                    Some(v) => format!("Azimuth {:.1}°, elevation {:.1}°", v.azimuth, v.elevation),
                    None => "To talk through it".into(),
                };
                line()
                    .id(("always", i))
                    .cursor_pointer()
                    .child(two_lines(SATELLITES[i].name, minus(about)))
                    .child(dim(MORE).pr(px(tight(6.0))))
                    .on_click(Self::act(cx, move |s| match qo100::is_it(i) {
                        true => {
                            // Where it goes back to.
                            s.tablet.before = Some(s.tracked).filter(|t| !qo100::is_it(*t));
                            s.track(i)
                        }
                        false => s.track(i),
                    }))
            })
            .collect();
        let every = self.switch_row("Record every pass", passes::EVERY, cx);
        let list = column()
            .id("passes list")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows)
            .children(none)
            .when(!always.is_empty() && !desk(), |d| {
                d.child(above("Always there").pt(px(tight(9.0))))
                    .children(always)
            });
        column()
            .flex_none()
            .min_h_0()
            .gap(px(tight(10.0)))
            // On a computer it is a line like the others, and the numbers are below the map.
            .when(!desk(), |d| d.child(top))
            .child(
                card()
                    .flex_1()
                    .min_h_0()
                    .pt(px(tight(8.0)))
                    .pb(px(tight(4.0)))
                    .gap(px(0.0))
                    .child(
                        row()
                            .flex_none()
                            .justify_between()
                            .pb(px(tight(4.0)))
                            .child(above(format!("Next {} hours, UTC", self.hours())))
                            .child(
                                self.label("Record", "Record pass", cx)
                                    .text_size(px(small()))
                                    .text_color(rgb(hue().text_dim)),
                            ),
                    )
                    .child(self.scrolls("passes list", list, cx))
                    .when(!desk(), |d| d.child(every.border_b_0())),
            )
    }

    pub(super) fn pass_help(&self, cx: &mut Context<Self>) -> Div {
        let missing = self
            .satellites_wanted()
            .iter()
            .all(|s| matches!(self.sky.outlook(*s, now()), Outlook::NoData));
        let button = |label: &'static str, run: fn(&mut Self), cx: &mut Context<Self>| {
            chip(label, label, false).on_click(Self::act(cx, run))
        };
        let (text, action) = if self.sky.is_loading() {
            ("Loading orbit data.", None)
        } else if missing {
            (
                "There is no orbit data yet. It is loaded from the internet once and then kept.",
                Some(button("Update", Self::update_orbits, cx)),
            )
        } else if self.sky.home().is_none() {
            (
                "Passes are calculated for the place of your station. Enter its grid locator, such as JO40.",
                Some(button("My location", |s| s.open_settings("Station"), cx)),
            )
        } else {
            ("No pass fits what is chosen above.", None)
        };
        column()
            .items_start()
            .gap(px(tight(10.0)))
            .py(px(tight(8.0)))
            .child(dim(text).whitespace_normal())
            .children(action)
    }

    /// A ring that is red if the pass will be recorded.
    fn record_mark(&self, on: bool) -> Stateful<Div> {
        let color = if on {
            hue().transmit_text
        } else {
            hue().text_dim
        };
        row()
            .id("record")
            .flex_none()
            .justify_center()
            .size(px(tight(44.0)))
            .my(px(tight(-4.0)))
            .cursor_pointer()
            .child(icon("rec", wide(22.0), color))
    }

    /// The button that tunes to a frequency of the tracked satellite and shows its signal.
    pub(super) fn listen_chip(
        &self,
        channel: &'static orbit::Channel,
        label: &'static str,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        chip("listen", label, on)
            .h(px(tight(44.0)))
            .px(px(tight(15.0)))
            .rounded(px(tight(12.0)))
            .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                // The card around it would close it again.
                cx.stop_propagation();
                if s.tablet.listening && on {
                    s.tablet.listening = false;
                } else if s.has_radio() {
                    s.listen_to_channel(channel);
                }
                cx.notify();
            }))
    }

    pub fn listen_to_channel(&mut self, channel: &orbit::Channel) {
        let mut all = SATELLITES[self.tracked].channels.iter();
        self.tablet.signal = all.position(|c| std::ptr::eq(c, channel)).unwrap_or(0);
        if desk() && qo100::is_it(self.tracked) {
            // It knows how to come back, and where the transponder is in the band of the radio.
            self.open_qo100();
            self.tablet.listening = true;
            return;
        }
        let hz = (channel.down * 1e6 - self.converter()).round();
        match desk() {
            true => self.tune_to_signal(hz, channel.receive_mode()),
            false => self.jump_with(hz, channel.receive_mode()),
        }
        self.tablet.listening = true;
    }

    /// The pass that is shown, and now or another moment of it, if the slider was moved.
    pub(super) fn moment(&self) -> (Option<Pass>, f64) {
        let pass = self.pass_in_view();
        let moment = match pass {
            Some(p) if self.tablet.ahead => {
                p.rise + (p.set - p.rise) * f64::from(self.value(Slider::PassTime)) / 100.0
            }
            _ => now(),
        };
        (pass, moment)
    }

    pub(super) fn wide_map(&mut self, thumb: bool, cx: &mut Context<Self>) -> Div {
        let index = self.tracked;
        let (pass, moment) = self.moment();
        let color = self.mark_color();
        let at = self.sky.at(index, moment);
        let spot = |i: usize| {
            let p = self.sky.at(i, moment)?;
            Some(orbit::spot(p.latitude, p.longitude))
        };
        let dot = spot(index);
        let [past, next] = self.sky.track(index, moment);
        let foot = at
            .filter(|_| self.is_on("Footprint"))
            .map(|p| orbit::footprint(&p));
        let dark = self.is_on("Night").then(|| orbit::night(moment));
        let shade = if desk() { 0x00000050 } else { 0x0000006b };
        let names = self.is_on("Names");
        let wanted = self.satellites_wanted().into_iter();
        let others: Vec<_> = wanted
            .filter(|i| *i != index)
            .filter_map(|i| Some((SATELLITES[i].name, spot(i)?)))
            .collect();
        let station = self.sky.home();
        let mine = station.map(|p| orbit::spot(p.latitude, p.longitude));
        let name = SATELLITES[index].name;
        let (x, y) = middle(mine, dot);
        // The card with the numbers covers the lower part.
        let usual = match thumb {
            // The whole world, where everybody finds their own place.
            _ if desk() => ((180.0, 84.0), 360.0),
            true => ((x, y - 4.0), 52.0),
            false => ((x - 2.0, y + 16.0), 125.0),
        };
        let marks: Vec<_> = self
            .satellites_wanted()
            .into_iter()
            .filter_map(|i| Some((i, spot(i)?)))
            .collect();
        let paint = move |b: &mut Brush| {
            b.land(theme().land, None);
            grid(b, 1.0);
            if let Some(dark) = &dark {
                b.shape(dark, None, rgba(shade));
            }
            if let Some(foot) = &foot {
                b.shapes(foot, None, None, clear(color, 0x33));
                b.shapes(foot, Some(1.4), None, rgb(color));
            }
            b.shapes(&past, Some(1.3), Some(3.5), rgb(hue().text_dim));
            b.shapes(&next, Some(1.8), None, rgb(color));
            home(b, station);
            for (name, (x, y)) in &others {
                let (x, y) = (*x, *y);
                b.circle((x, y), 3.5 / b.scale, None, rgb(hue().text_soft));
                if names {
                    let at = (x + 7.0 / b.scale, y - 4.0 / b.scale);
                    let text = hue().text_soft;
                    b.text(name, at, 13.0, TextAlign::Left, text, Some(theme().sea));
                }
            }
            let Some(dot) = dot else { return };
            b.circle(dot, 7.0 / b.scale, None, rgb(color));
            if names {
                let at = (dot.0 + 11.0 / b.scale, dot.1 - 8.0 / b.scale);
                b.text(
                    name,
                    at,
                    15.0,
                    TextAlign::Left,
                    hue().text_strong,
                    Some(theme().sea),
                );
            }
        };
        let choose = |s: &mut Self, i: usize| {
            s.track(i);
            s.tablet.ahead = false;
        };
        self.tablet.globe(Screen::Satellites).covered = match thumb || desk() {
            true => 0.0,
            false => 236.0,
        };
        let map = self.globe_view(usual, marks, choose, paint, cx);
        let pane = column()
            .relative()
            .overflow_hidden()
            .child(map)
            .child(rounded_off(tight(14.0), None));
        if !thumb && desk() {
            return pane;
        }
        if !thumb {
            return pane.child(self.satellite_card(pass, moment, cx));
        }
        let view = self.sky.view(index, moment);
        let title = self.time_left(pass, moment);
        let about = match (view, at) {
            (Some(v), _) => minus(format!(
                "Azimuth {:.0}°, elevation {:.0}°, {:.0} km",
                v.azimuth, v.elevation, v.distance
            )),
            _ => self.orbit_note(index),
        };
        pane.when(self.is_on("Sky plot"), |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(tight(12.0)))
                    .bottom(px(tight(12.0)))
                    .size(px(tight(168.0)))
                    .rounded(px(tight(14.0)))
                    .bg(clear(hue().panel, 0xd9))
                    .child(self.sky_plot(pass, moment)),
            )
        })
        .child(
            column()
                .absolute()
                .right(px(tight(12.0)))
                .top(px(tight(12.0)))
                .px(px(tight(14.0)))
                .py(px(tight(10.0)))
                .rounded(px(tight(12.0)))
                .bg(clear(hue().panel, 0xe6))
                .child(bold(title).text_color(rgb(hue().text_strong)))
                .child(dim(about).text_size(px(small()))),
        )
    }

    /// The satellite and how long it can still be heard.
    pub(super) fn time_left(&self, pass: Option<Pass>, moment: f64) -> String {
        let name = SATELLITES[self.tracked].name;
        match pass {
            Some(_) if self.tablet.ahead => format!("{name}, {} UTC", minute(moment)),
            Some(p) if p.rise <= moment => format!("{name}, {} left", wait(p.set - moment)),
            Some(p) => format!("{name}, in {}", wait(p.rise - moment)),
            None => name.into(),
        }
    }

    /// The sky from below: the edge is the horizon.
    pub(super) fn sky_plot(&self, pass: Option<Pass>, moment: f64) -> impl IntoElement + use<> {
        let index = self.tracked;
        let place = |time: f64| {
            let view = self.sky.view(index, time)?;
            Some((view.elevation, orbit::sky(&view, 74.0, 90.0)))
        };
        let way: Vec<_> = pass.map_or(Vec::new(), |p| {
            (0..=40)
                .filter_map(|i| place(p.rise + (p.set - p.rise) * i as f64 / 40.0))
                .map(|p| p.1)
                .collect()
        });
        let dot = place(moment).filter(|p| p.0 > 0.0).map(|p| p.1);
        let color = self.mark_color();
        drawing(180.0, move |b| {
            let middle = (90.0, 90.0);
            b.shape(&[(90.0, 16.0), (90.0, 164.0)], Some(1.0), rgb(hue().mark));
            b.shape(&[(16.0, 90.0), (164.0, 90.0)], Some(1.0), rgb(hue().mark));
            for radius in [25.0, 49.0, 74.0] {
                b.circle(middle, radius, Some(1.0), rgb(hue().mark));
            }
            b.shape(&way, Some(2.0), rgb(color));
            if let Some(dot) = dot {
                b.circle(dot, 5.5, None, rgb(color));
            }
            for (name, x, y) in [
                ("N", 90.0, 12.0),
                ("E", 172.0, 94.0),
                ("S", 90.0, 178.0),
                ("W", 8.0, 94.0),
            ] {
                let text = hue().text_soft;
                b.text(name, (x, y), 12.0, TextAlign::Center, text, None);
            }
        })
    }

    /// Everything about the satellite, over the lower edge of the map.
    fn satellite_card(&self, pass: Option<Pass>, moment: f64, cx: &mut Context<Self>) -> Div {
        let index = self.tracked;
        let satellite = &SATELLITES[index];
        let (at, view) = (self.sky.at(index, moment), self.sky.view(index, moment));
        let unknown = || "Unknown".to_string();
        let side = |time: f64| {
            let view = self.sky.view(index, time);
            view.map_or("", |v| orbit::compass(v.azimuth))
        };
        let first = satellite.channels.first().map_or(0.0, |c| c.down);
        let tuned = self.listened_mhz();
        let current = satellite.channel_at(tuned);
        let about = if current.is_some() { tuned } else { first };
        let above_us = view.filter(|v| v.elevation > 0.0);
        let sets = match pass {
            Some(p) if p.rise > moment => {
                ("Rises", format!("{}, {}", minute(p.rise), side(p.rise)))
            }
            Some(p) => ("Sets", format!("{}, {}", minute(p.set), side(p.set))),
            None => {
                let note = self.orbit_note(index);
                let day = note
                    .replace("Orbit data from ", "")
                    .replace("Old orbit data from ", "Old, ");
                ("Orbit data", day)
            }
        };
        let facts = [
            (
                "Azimuth, elevation",
                view.map_or_else(unknown, |v| {
                    minus(format!("{:.0}°, {:.0}°", v.azimuth, v.elevation))
                }),
            ),
            (
                "Distance, height",
                match (view, at) {
                    (Some(v), Some(p)) => format!("{:.0} km, {:.0} km", v.distance, p.height),
                    (None, Some(p)) => format!("{:.0} km high", p.height),
                    _ => unknown(),
                },
            ),
            (
                "Doppler",
                above_us.map_or("Not in view".into(), |v| {
                    minus(format!("{:+.2} kHz", v.doppler(about) * 1e3))
                }),
            ),
            sets,
        ];
        let highest = pass.map(|p| {
            // The middle is close enough: a pass is as good as symmetrical.
            format!(
                "Highest {:.0}° at {}",
                p.highest,
                minute((p.rise + p.set) / 2.0)
            )
        });
        let ahead = self.tablet.ahead;
        let narrow = self.window.0 < wide(1250.0);
        let numbers = column()
            .flex_none()
            .justify_center()
            .gap(px(tight(4.0)))
            .w(px(wide(238.0)))
            .child(
                row()
                    .gap(px(tight(8.0)))
                    .child(
                        bold(self.time_left(pass, moment))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(letters(20.0)))
                            .line_height(px(wide(26.0)))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .when(ahead, |d| {
                        d.child(
                            chip("now", "Now", true)
                                .h(px(tight(30.0)))
                                .on_click(Self::act(cx, |s| s.tablet.ahead = false)),
                        )
                    })
                    .children(self.info("Sky plot", cx)),
            )
            .children(highest.map(|h| div().text_color(rgb(self.mark_color())).child(h)))
            .children(facts.map(|(name, value)| {
                row()
                    .py(px(2.0))
                    .justify_between()
                    .whitespace_nowrap()
                    .child(dim(name))
                    .child(value)
            }))
            .when(pass.is_some(), |d| {
                d.child(
                    row()
                        .h(px(tight(36.0)))
                        .child(self.slider(Slider::PassTime, cx)),
                )
            });
        let channels: Vec<_> = satellite
            .channels
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let shift =
                    above_us.map(|v| minus(format!(", now {:+.1} kHz", v.doppler(c.down) * 1e3)));
                let mut words = format!("{}{}", c.name, shift.unwrap_or_default());
                if !matches!(c.up, "" | "None" | "\u{2013}") {
                    words = format!("{words}, up {}", c.up);
                }
                line()
                    .id(("channel", i))
                    .gap(px(tight(8.0)))
                    .child(two_lines(format!("{:.4} MHz", c.down), words))
                    .child(self.listen_chip(c, "Listen", false, cx))
            })
            .collect();
        let sending = self.send_frequency().filter(|_| self.is_on("Follow send"));
        let channels = column()
            .id("channels")
            .flex_1()
            .min_w_0()
            .max_h(px(sized(212.0, 190.0)))
            .pr(px(tight(14.0)))
            .overflow_y_scroll()
            .children(sending.map(|hz| {
                line().child(two_lines(
                    format!("Send on {:.4} MHz", hz / 1e6),
                    "With Doppler",
                ))
            }))
            .children(channels);
        let size = if narrow {
            (wide(160.0), wide(176.0))
        } else {
            (wide(186.0), wide(196.0))
        };
        let first = row()
            .flex_none()
            .gap(px(tight(18.0)))
            .when(self.is_on("Sky plot"), |d| {
                d.child(
                    row()
                        .flex_none()
                        .w(px(size.0))
                        .h(px(size.0))
                        .child(self.sky_plot(pass, moment)),
                )
            })
            .child(numbers);
        let part = div()
            .id("satellite")
            .occlude()
            .absolute()
            .left(px(tight(12.0)))
            .right(px(tight(12.0)))
            .bottom(px(tight(12.0)))
            .flex()
            .gap(px(tight(18.0)))
            .items_center()
            .min_h(px(size.1 + 28.0))
            .p(px(tight(14.0)))
            .rounded(px(tight(14.0)))
            .bg(clear(hue().panel, 0xf0));
        div().absolute().top_0().left_0().size_full().child(
            part.child(first)
                .child(self.scrolls("channels", channels, cx)),
        )
    }

    /// How far the Doppler shift moves the receiver now.
    pub(super) fn doppler_words(&self) -> String {
        let tuned = self.listened_mhz();
        let received = self.receiver().map_or(tuned, |r| r.received() / 1e6);
        let shift = received - self.receiver().map_or(received, |r| r.frequency / 1e6);
        match shift.abs() > 1e-6 {
            true => format!(
                "{tuned:.4} {} {:.1} kHz Doppler",
                if shift > 0.0 { "plus" } else { "minus" },
                shift.abs() * 1e3
            ),
            false if self.is_on("Doppler") => "No Doppler now".into(),
            false => "Doppler is off".into(),
        }
    }

    /// Below the signal of a satellite: frequency, what else it sends, volume.
    fn channel_bar(&self, cx: &mut Context<Self>) -> Div {
        let satellite = &SATELLITES[self.tracked];
        let current = satellite.channel_at(self.listened_mhz());
        let about = self.doppler_words();
        let choices = satellite
            .channels
            .iter()
            .enumerate()
            .map(|(i, c)| (i, c.name));
        let segments = Self::segments("channels", choices, current, cx, |s, i| {
            s.listen_to_channel(&SATELLITES[s.tracked].channels[i])
        });
        let volume = self.receiver().map_or(0.0, |r| r.volume);
        let narrow = self.window.0 < wide(1250.0);
        let digits = column()
            .flex_none()
            .child(self.large_digits(if narrow { 215.0 } else { 250.0 }, cx))
            .child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(small()))
                    .text_color(rgb(self.mark_color()))
                    .child(about),
            );
        let sound = self.slide_row("", Slider::Volume, format!("{volume:.0} %"), cx);
        let bar = card().flex_none();
        if narrow {
            return bar
                .child(
                    row()
                        .gap(px(tight(14.0)))
                        .child(digits)
                        .child(sound.flex_1().min_w_0())
                        .child(self.audio_button(cx)),
                )
                .child(row().id("choices").overflow_x_scroll().child(segments));
        }
        bar.child(
            row()
                .gap(px(tight(16.0)))
                .child(digits)
                .child(
                    row()
                        .id("choices")
                        .max_w(px(wide(330.0)))
                        .overflow_x_scroll()
                        .child(segments),
                )
                .child(sound.flex_1().min_w_0())
                .child(self.audio_button(cx)),
        )
    }

    pub(super) fn passes_sheet(&self, cx: &mut Context<Self>) -> Div {
        let choose = |key: &'static str, all: &'static [&'static str], cx: &mut Context<Self>| {
            let chosen = Some(self.option(key));
            Self::segments(
                key,
                all.iter().map(|o| (*o, *o)),
                chosen,
                cx,
                move |s, o| s.set_option(key, o),
            )
            .bg(rgb(hue().panel))
        };
        let name = |name: &'static str, cx: &mut Context<Self>| {
            self.label(name, name, cx)
                .pt(px(tight(4.0)))
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim))
        };
        let update = line()
            .child(two_lines("Orbit data", self.orbit_note(self.tracked)))
            .child(chip("update", "Update", false).on_click(Self::act(cx, Self::update_orbits)))
            .border_b_0();
        let location = line()
            .id("my location")
            .cursor_pointer()
            .child(self.label("My location", "My location", cx).flex_1())
            .child(dim(format!("{} {MORE}", self.text("Grid locator"))).flex_none())
            .border_b_0()
            .on_click(Self::act(cx, |s| {
                s.tablet.sheet = None;
                s.open_settings("Station")
            }));
        let remind = self.option_row("Remind me before a pass", passes::REMIND, cx);
        // On a computer the rest has menus of its own.
        let rest = match desk() {
            true => column().child(remind).child(location),
            false => column()
                .child(self.switch_row("CubeSats too", orbit::CUBESATS, cx))
                .child(remind)
                .child(self.option_row("Record as", passes::RECORD_AS, cx))
                .child(self.switch_row("Radio follows when I receive", "Follow receive", cx))
                .child(self.switch_row("Radio follows when I send", "Follow send", cx))
                .child(update),
        };
        column()
            .child(self.sheet_head("Passes in the list", cx))
            .child(name("Hours ahead", cx))
            .child(choose("Hours ahead", &["2 h", "3 h", "4 h", "6 h"], cx))
            .child(name("Lowest pass", cx))
            .child(choose("Lowest pass", &["0°", "10°", "20°", "40°"], cx))
            .child(above("Satellites"))
            .child(choose(
                "Satellites shown",
                &["All", "Amateur", "Weather"],
                cx,
            ))
            .child(rest)
    }

    pub(super) fn on_map_sheet(&self, cx: &mut Context<Self>) -> Div {
        let switches =
            ["Footprint", "Sky plot", "Names", "Night"].map(|name| self.switch_row(name, name, cx));
        let (label, on) = match desk() {
            true => ("Show it above a signal too", self.tablet.both),
            false => ("Signal below the map", self.tablet.listening),
        };
        let signal = line()
            .id("line signal")
            .border_b_0()
            .child(self.label(label, "Signal", cx).flex_1())
            .child(
                checkbox("signal", on).on_click(Self::act(cx, move |s| match desk() {
                    true => s.tablet.both = !on,
                    false => s.tablet.listening = !on,
                })),
            );
        column()
            .child(headline("On the map"))
            .child(column().children(switches).child(signal))
    }

    // QO-100

    pub(super) fn qo100_wide(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let here = self.qo100_downlink().and_then(qo100::segment);
        let goals: Vec<_> = Self::qo100_goals();
        let current = goals
            .iter()
            .position(|g| here.is_some_and(|h| h.from == g.1.from));
        let parts = goals.iter().enumerate().map(|(i, g)| (i + 1, g.0));
        let parts = std::iter::once((0, "Whole")).chain(parts);
        let segments = Self::segments("parts", parts, current.map(|c| c + 1), cx, |s, i| {
            match i
                .checked_sub(1)
                .and_then(|i| Self::qo100_goals().get(i).copied())
            {
                Some((_, part)) => s.go_to_segment(part),
                None => s.show_transponder(),
            }
        });
        let back = pill("satellites", "\u{2039} Satellites", false)
            .on_click(Self::act(cx, Self::to_the_passes));
        let narrow = self.window.0 < wide(1250.0);
        let head = self
            .head(None, cx)
            .child(back)
            .child(
                bold("QO-100")
                    .mx(px(tight(8.0)))
                    .text_size(px(letters(26.0)))
                    .line_height(px(wide(32.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(self.radio_button(cx))
            .children(self.way_back().map(|before| {
                pill("back", qo100::back_words(&before), true)
                    .on_click(Self::act(cx, Self::to_the_passes))
            }))
            .child(div().flex_1())
            .when(!narrow, |d| d.child(segments));
        // On a smaller iPad they get a line of their own.
        let second = narrow.then(|| {
            let parts = ["Whole"].into_iter().chain(goals.iter().map(|g| g.0));
            let parts = Self::segments(
                "parts",
                parts.enumerate(),
                current.map(|c| c + 1),
                cx,
                |s, i| match i
                    .checked_sub(1)
                    .and_then(|i| Self::qo100_goals().get(i).copied())
                {
                    Some((_, part)) => s.go_to_segment(part),
                    None => s.show_transponder(),
                },
            );
            div()
                .flex_none()
                .px(px(tight(12.0)))
                .pb(px(tight(10.0)))
                .child(parts)
        });
        let body = self.qo100_body(cx);
        let mut parts = vec![head.into_any_element()];
        parts.extend(second.map(IntoElement::into_any_element));
        parts.push(body.into_any_element());
        parts
    }

    /// The transponder, the beacon, the dish and what one needs to talk.
    pub(super) fn qo100_body(&mut self, cx: &mut Context<Self>) -> Div {
        let upright = self.is_upright();
        let details = row()
            .items_stretch()
            .gap(px(tight(10.0)))
            .min_h_0()
            // Upright, all lines of the beacon need this much.
            .map(|d| match upright {
                _ if desk() => d
                    .flex_none()
                    .h(px((self.window.1 * 0.3).clamp(268.0, 330.0))),
                true => d.flex_none().h(px(tight(290.0))),
                false => d.flex_1().min_h(px(tight(290.0))),
            })
            .child(
                self.close_up(cx)
                    .relative()
                    .flex_grow(1.3)
                    .flex_basis(px(0.0))
                    .rounded(px(tight(14.0)))
                    .overflow_hidden()
                    .child(rounded_off(tight(14.0), None)),
            )
            .children(
                match desk() {
                    true => [self.dish_desk(cx), self.beacon_desk(cx)],
                    false => [self.beacon_card(cx), self.dish_card(cx)],
                }
                .map(|c| c.flex_1().min_w_0()),
            );
        let signal = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(tight(10.0)))
            .child(
                div()
                    .flex()
                    .flex_grow(1.7)
                    .flex_basis(px(0.0))
                    .min_h_0()
                    .child(self.panes(cx)),
            )
            .when(self.is_on("Details"), |d| d.child(details));
        let talk = self.talk_card(cx);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .when(upright, |d| d.flex_col())
            .child(signal)
            .child(match upright {
                true => {
                    // On a small iPad it scrolls, so that there is room for the spectrum.
                    let left = self.window.1 - 722.0;
                    talk.w_full().max_h(px(left.clamp(300.0, 570.0)))
                }
                false => talk.w(px(sized(wide(340.0), 340.0))),
            })
    }

    pub(super) fn fact(
        &self,
        name: &'static str,
        key: &'static str,
        value: String,
        cx: &mut Context<Self>,
    ) -> Div {
        line()
            .min_h(px(tight(40.0)))
            .py(px(2.0))
            .whitespace_nowrap()
            .child(
                self.label(name, key, cx)
                    .flex_1()
                    .text_color(rgb(hue().text_dim)),
            )
            .child(value)
    }

    fn beacon_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let lock = self.is_on(qo100::LOCK);
        let [state, drift, noise] = self.beacon_state();
        let converter = self
            .fact(
                "Converter",
                qo100::LNB,
                format!("{} MHz {MORE}", self.converter() / 1e6),
                cx,
            )
            .id("converter")
            .cursor_pointer()
            .on_click(Self::act(cx, |s| {
                s.open_settings("Satellites");
                s.edit(qo100::LNB);
            }));
        card()
            .id("beacon")
            .overflow_y_scroll()
            .gap(px(0.0))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(headline("Beacon"))
                    .child(
                        checkbox("lock", lock).on_click(Self::act(cx, |s| s.toggle(qo100::LOCK))),
                    ),
            )
            .child(self.fact("Lock", qo100::LOCK, state, cx))
            .child(self.fact("Drift", "Drift", drift, cx))
            .child(self.fact("Above noise", "Beacon above noise", noise, cx))
            .child(converter)
            .child(
                line()
                    .min_h(px(tight(44.0)))
                    .py(px(0.0))
                    .border_b_0()
                    .child(
                        self.label("Its level in the picture", "Beacon level", cx)
                            .flex_1(),
                    )
                    .child(
                        checkbox("level", self.is_on("Beacon level"))
                            .on_click(Self::act(cx, |s| s.toggle("Beacon level"))),
                    ),
            )
    }

    fn dish_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let title = self.label("Dish", "Dish", cx);
        let title = title
            .text_size(px(normal() + 2.0))
            .font_weight(BOLD)
            .text_color(rgb(hue().text_strong));
        let part = card()
            .id("dish")
            .overflow_y_scroll()
            .gap(px(0.0))
            .child(row().flex_none().h(px(tight(44.0))).child(title));
        let Some(place) = self.sky.home() else {
            return part
                .child(dim(
                    "Enter the grid locator of your station to see where the dish has to look.",
                ))
                .child(
                    chip("My location", "My location", false)
                        .mt(px(tight(10.0)))
                        .on_click(Self::act(cx, |s| s.open_settings("Station"))),
                );
        };
        let to = qo100::dish(&place);
        let turn = match to.skew {
            s if s.abs() < 0.5 => "Upright".to_string(),
            s if s > 0.0 => format!("{s:.1}° left"),
            s => format!("{:.1}° right", -s),
        };
        part.child(self.fact("Azimuth", "Dish", format!("{:.1}°", to.azimuth), cx))
            .child(match to.elevation > 0.0 {
                true => self.fact("Elevation", "Dish", format!("{:.1}°", to.elevation), cx),
                false => line().child("Below your horizon"),
            })
            .child(self.fact("Turn the LNB", "Dish", turn, cx))
            .child(div().flex_1().min_h(px(tight(8.0))))
            .child(
                chip(qo100::AIM, "", self.is_on(qo100::AIM))
                    .h(px(tight(44.0)))
                    .gap(px(tight(8.0)))
                    .child(icon(
                        "sound",
                        20.0,
                        match self.is_on(qo100::AIM) {
                            true => hue().selected_text,
                            false => hue().text,
                        },
                    ))
                    .child("Aim by sound")
                    .on_click(Self::act(cx, |s| s.toggle(qo100::AIM))),
            )
    }

    /// Receive, compare, send and log, in this order.
    fn talk_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let part = card().id("talk").flex_none().overflow_y_scroll();
        let Some(rx) = self.receiver() else {
            return part.child("There is no receiver.").child(
                chip("add", "Add a radio", false)
                    .on_click(Self::act(cx, |s| s.tablet.open(Sheet::Radios))),
            );
        };
        if self.qo100_downlink().is_none() {
            let words = format!(
                "The selected receiver is on {:.3} MHz, not on the transponder. A converter (LNB) at the dish brings \
                 QO-100 to {:.3} MHz at the radio.",
                rx.frequency / 1e6,
                (qo100::BEACON - self.converter()) / 1e6,
            );
            return part.child(words).child(
                chip("go", "Tune it to QO-100", true)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, Self::open_qo100)),
            );
        }
        let linked = self.is_on("Link send");
        let own = self.own_uplink().unwrap_or_default();
        let kinds = [
            (qo100::Kind::Voice, "USB"),
            (qo100::Kind::Cw, "CW"),
            (qo100::Kind::Digital, "Digital"),
        ];
        let send = line()
            .min_h(px(tight(44.0)))
            .py(px(0.0))
            .gap(px(tight(8.0)))
            .whitespace_nowrap()
            .child(
                self.label("You send on", "Send frequency", cx)
                    .text_color(rgb(hue().text_dim)),
            )
            .child(format!("{:.4}", own / 1e6))
            .child(div().flex_1())
            .child(dim("Linked").text_size(px(small())))
            .child(checkbox("link", linked).on_click(Self::act(cx, |s| s.toggle("Link send"))));
        let apart = (!linked).then(|| {
            columns(
                2,
                [("\u{2212}100 Hz", -100.0), ("+100 Hz", 100.0)].map(|(label, hz)| {
                    chip(label, label, false).on_click(Self::act(cx, move |s| s.send_apart(hz)))
                }),
            )
        });
        let verdict = match self.qo100_send() {
            Some(Err(why)) => Some(dim(why).text_size(px(small()))),
            _ => None,
        };
        let speaking = self.is_speaking();
        let logging = self.contact_lines(cx);
        let part = part
            .child(self.large_digits(308.0, cx))
            .child(send)
            .children(apart)
            .child(Self::segments(
                "kinds",
                kinds,
                self.sending_kind(),
                cx,
                Self::set_kind,
            ))
            .child(self.slide_row("Volume", Slider::Volume, format!("{:.0} %", rx.volume), cx))
            .child(self.against_card(cx))
            .child(
                self.label("Send, nothing goes on the air", "QO-100 send", cx)
                    .pt(px(tight(4.0)))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .children(verdict)
            .child(self.slide_row(
                "Mic gain",
                Slider::Microphone,
                format!("{:.0} %", self.value(Slider::Microphone)),
                cx,
            ))
            .child(self.speak_button(if speaking { 84.0 } else { 72.0 }, cx))
            .child(
                chip("hear", "Listen to the last test", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, Self::hear_test)),
            )
            .child(div().flex_1())
            .child(above("Log this contact"))
            .children(logging);
        self.scrolls("talk", part, cx)
    }

    /// The fields to log a contact with what is heard now.
    pub(super) fn contact_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.changing.is_some() {
            true => vec![
                chip("logbook", "Finish the change in the logbook first", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| s.show(Screen::Logbook)))
                    .into_any_element(),
            ],
            false => vec![
                self.named_field("Callsign", "Call", "", cx)
                    .into_any_element(),
                columns(
                    2,
                    [
                        self.named_field("Sent", "Sent", "", cx),
                        self.named_field("Received", "Received", "", cx),
                    ],
                )
                .into_any_element(),
                chip("log", "Log contact", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, Self::log_contact))
                    .into_any_element(),
            ],
        }
    }

    /// The station here against the beacon, which nobody may outdo.
    fn against_card(&self, cx: &mut Context<Self>) -> Div {
        let (over, siren) = self.against_beacon();
        let loud = siren || over.is_some_and(|o| o > 0.5);
        let value = over.map_or("Nothing heard".into(), |o| {
            minus(format!("{:+.0} dB", o.round() + 0.0))
        });
        // From 20 dB below the beacon to 10 above it.
        let place = |db: f32| ((db + 20.0) / 30.0).clamp(0.0, 1.0);
        let color = if loud { hue().transmit } else { hue().slider };
        column()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                row()
                    .justify_between()
                    .child(
                        self.label("Signal here", "Here against beacon", cx)
                            .font_weight(BOLD)
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(value),
            )
            .child(
                div()
                    .relative()
                    .h(px(tight(12.0)))
                    .rounded(px(tight(3.0)))
                    .bg(rgb(hue().well))
                    .children(over.map(|o| {
                        div()
                            .h_full()
                            .w(relative(place(o)))
                            .rounded(px(tight(3.0)))
                            .bg(rgb(color))
                    }))
                    .child(
                        div()
                            .absolute()
                            .left(relative(place(0.0)))
                            .top(px(tight(-4.0)))
                            .w(px(2.0))
                            .h(px(tight(20.0)))
                            .bg(rgb(hue().text_strong)),
                    ),
            )
            .child(
                dim(match (siren, loud, over) {
                    (true, ..) => "LEILA's siren sounds here: too strong.",
                    (_, true, _) => {
                        "Stronger than the beacon. This station has to turn down its power."
                    }
                    (.., Some(_)) => "Not stronger than the beacon.",
                    _ => "Needs the beacon and a signal where you listen.",
                })
                .text_size(px(small()))
                .when(loud, |d| d.text_color(rgb(hue().transmit_text))),
            )
    }

    /// Starts and stops the test with the microphone; it says how loud it is meanwhile.
    pub(super) fn speak_button(&self, height: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let state = self.test_now();
        let on = self.is_speaking();
        let (label, hint) = match state {
            Some((seconds, level)) if on => (
                format!("Stop, {:.0} s", seconds.floor()),
                match level {
                    l if l > 1.0 => "Too loud: turn the microphone down or step back",
                    l if l < 0.03 => "Nothing is heard. Is it the right microphone?",
                    _ => "Good",
                },
            ),
            _ => ("Speak a test".into(), ""),
        };
        column()
            .id("speak")
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(height))
            .rounded(px(if height > 100.0 { 18.0 } else { 14.0 }))
            .cursor_pointer()
            .bg(rgb(if on {
                hue().transmit
            } else {
                hue().transmit_ready
            }))
            .text_color(rgb(hue().text_strong))
            .child(
                bold(label)
                    .text_size(px(if height > 100.0 { 23.0 } else { 18.0 }))
                    .line_height(px(wide(28.0))),
            )
            .when(on, |d| d.child(div().text_size(px(small())).child(hint)))
            .on_click(Self::act(cx, Self::toggle_speaking))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long() {
        assert_eq!(wait(1300.0), "22 min");
        assert_eq!(wait(5400.0), "1 h 30");
        assert_eq!(wait(-3.0), "0 min");
    }

    #[test]
    fn the_map_goes_where_the_satellite_is() {
        let here = (188.0, 40.0);
        assert_eq!(middle(Some(here), Some((210.0, 30.0))), here);
        assert_eq!(middle(Some(here), Some((2.0, 90.0))), (2.0, 90.0));
        assert_eq!(middle(Some(here), None), here);
    }
}
