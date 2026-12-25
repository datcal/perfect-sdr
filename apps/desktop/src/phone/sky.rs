// SPDX-License-Identifier: MPL-2.0

//! The satellites: what is overhead and what comes next, a page for each of them, the map, and QO-100, which stands still.

use gpui::{
    AnyElement, Context, Div, SharedString, Stateful, TextAlign, div, prelude::*, px, relative,
    rgb, rgba,
};

use super::Page;
use super::kit::*;
use crate::draw::drawing;
use crate::orbit::{self, Outlook, Pass, SATELLITES};
use crate::passes;
use crate::qo100;
use crate::satellites::{grid, home};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::{Inside, Module};

/// What is overhead now, and its way.
fn glow() -> u32 {
    theme().radios[0]
}

fn hour(time: f64) -> String {
    clock_at(time)[..5].to_string()
}

/// How long it takes, in words.
fn span(seconds: f64) -> String {
    let minutes = (seconds / 60.0).ceil().max(1.0) as u64;
    match minutes {
        0..=99 => format!("{minutes} min"),
        _ => format!("{} h", (minutes as f64 / 60.0).round()),
    }
}

/// Day and time, the day only if it is not today.
fn moment(time: f64) -> String {
    match date_at(time) == date_at(now()) {
        true => hour(time),
        false => format!("{} {}", &date_at(time)[5..], hour(time)),
    }
}

/// Passes in the list until somebody wants to see more, so that what is below them stays in reach.
const NEXT: usize = 6;
/// So many degrees are shown on the map until somebody changes it.
const WIDE: f32 = 78.0;

impl Station {
    fn qo100_index() -> Option<usize> {
        (0..SATELLITES.len()).find(|i| qo100::is_it(*i))
    }

    pub fn open_satellite(&mut self, satellite: usize) {
        self.track(satellite);
        self.open_page(Page::Satellite);
    }

    /// Tunes to a channel and shows what is heard there.
    fn hear_satellite(&mut self, satellite: usize, channel: usize) {
        if !self.has_receiver() {
            return;
        }
        self.track(satellite);
        let channel = &SATELLITES[satellite].channels[channel];
        let hz = (channel.down * 1e6 - self.converter()).round();
        self.jump_with(hz, channel.receive_mode());
        self.show_with_receiver(Screen::Receive);
    }

    pub fn sky_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let now = now();
        let passes = self.passes_shown();
        let (up, next): (Vec<&Pass>, Vec<&Pass>) = passes.into_iter().partition(|p| p.rise <= now);
        let title = self.large_title(
            "Satellites",
            [
                chip("map", "Map", false)
                    .on_click(Self::act(cx, |s| s.open_page(Page::SatelliteMap))),
                chip("options", "Options", false)
                    .on_click(Self::act(cx, |s| s.open_page(Page::SkyOptions))),
            ],
            cx,
        );
        let mut content: Vec<AnyElement> = Vec::new();
        for pass in &up {
            let index = pass.satellite;
            content.push(
                card()
                    .id(("overhead", index))
                    .mb(px(8.0))
                    .border_1()
                    .border_color(rgb(glow()))
                    .cursor_pointer()
                    .child(
                        row()
                            .gap(px(10.0))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.0))
                                    .child(bold(pass.satellite().name).text_size(px(18.0)))
                                    .child(div().text_color(rgb(glow())).child(format!(
                                        "Overhead now, {} left",
                                        span(pass.set - now)
                                    ))),
                            )
                            .child(
                                chip("listen", "Listen", false)
                                    .on_click(Self::act(cx, move |s| s.hear_satellite(index, 0))),
                            ),
                    )
                    .on_click(Self::act(cx, move |s| s.open_satellite(index)))
                    .into_any_element(),
            );
        }
        if up.is_empty() && next.is_empty() {
            let (text, action) = self.why_no_pass();
            content.push(
                column()
                    .items_start()
                    .gap(px(4.0))
                    .child(remark(text))
                    .children(action.map(|(name, run)| {
                        chip(name, name, true)
                            .ml(px(SIDES))
                            .on_click(Self::act(cx, run))
                    }))
                    .into_any_element(),
            );
        }
        if !next.is_empty() {
            content.push(caption("Next passes, UTC").into_any_element());
        }
        let first = match self.phone.all_passes {
            true => next.len(),
            false => NEXT,
        };
        content.extend(next.iter().take(first).map(|p| {
            let (index, records) = (p.satellite, self.will_record(p));
            entry(("pass", p.number))
                .child(two_lines(
                    p.satellite().name,
                    format!(
                        "{}, up to {:.0}°, {}",
                        hour(p.rise),
                        p.highest,
                        span(p.set - p.rise)
                    ),
                ))
                .children(records.then(|| {
                    div()
                        .flex_none()
                        .size(px(9.0))
                        .rounded(px(4.5))
                        .bg(rgb(hue().transmit))
                }))
                .child(more(format!("in {}", span(p.rise - now))))
                .on_click(Self::act(cx, move |s| s.open_satellite(index)))
                .into_any_element()
        }));
        if next.len() > first {
            let words = format!("Show all {} passes", next.len());
            content.push(
                entry("all passes")
                    .child(words)
                    .on_click(Self::act(cx, |s| s.phone.all_passes = true))
                    .into_any_element(),
            );
        }
        if let Some(index) = Self::qo100_index() {
            let place = self.sky.home().map(|h| qo100::dish(&h));
            let about = match place {
                None => "Enter your grid locator to see where it stands".into(),
                Some(to) if to.elevation <= 0.0 => "Below your horizon".to_string(),
                Some(to) => format!("Azimuth {:.1}°, elevation {:.1}°", to.azimuth, to.elevation),
            };
            content.push(caption("Always there").into_any_element());
            content.push(
                entry("qo100")
                    .child(two_lines("QO-100", about))
                    .child(more(""))
                    .on_click(Self::act(cx, move |s| s.open_satellite(index)))
                    .into_any_element(),
            );
        }
        self.rolls("satellites", title, content, cx)
    }

    /// Everything about one satellite.
    pub fn satellite_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        if self.shows_qo100() {
            return self.qo100_page(area, cx);
        }
        let index = self.tracked;
        let satellite = &SATELLITES[index];
        let now = now();
        let map = flat("map", "Map").on_click(Self::act(cx, |s| s.open_page(Page::SatelliteMap)));
        let title = self.small_title(satellite.name, Some(map), cx);
        let mut content = vec![self.sky_card(cx).into_any_element()];
        content.push(caption("Frequencies").into_any_element());
        let up = self.sky.is_up(index, now);
        let view = self.sky.view(index, now).filter(|_| up);
        content.extend(satellite.channels.iter().enumerate().map(|(i, c)| {
            let mode = c.receive_mode().label();
            let mut about = c.name.to_string();
            if let Some(view) = view {
                let shift = view.doppler(c.down) * 1e3;
                about += &format!(", now {shift:+.1} kHz").replace('-', "\u{2212}");
            }
            if !c.up.is_empty() && c.up.starts_with(|c: char| c.is_ascii_digit()) {
                about += &format!(". Send on {}", c.up);
            }
            entry(("channel", i))
                .child(two_lines(format!("{} {mode}", mhz(c.down * 1e6)), about))
                .child(
                    chip(("hear", i), "Listen", false)
                        .on_click(Self::act(cx, move |s| s.hear_satellite(index, i))),
                )
                .into_any_element()
        }));
        content.push(self.switch_line("Follow Doppler", "Doppler", cx));
        if let Some(hz) = self.send_frequency().filter(|_| self.is_on("Follow send")) {
            let value = format!("{:.4} MHz", hz / 1e6);
            content.push(self.fact_line("Send on", "Send frequency", value, cx));
        }
        content.push(caption("This and later passes").into_any_element());
        content.push(self.switch_line("Record every pass", passes::EVERY, cx));
        content.push(self.option_line("Remind me before a pass", passes::REMIND, cx));
        let later: Vec<String> = self
            .sky
            .passes(now)
            .filter(|p| p.satellite == index && p.rise > now)
            .take(2)
            .map(|p| moment(p.rise))
            .collect();
        content.push(match later.is_empty() {
            true => remark("No later pass is known.").into_any_element(),
            false => self.page_line("Later passes", later.join(", "), Page::Passes, cx),
        });
        content.push(remark(format!("{}.", self.orbit_note(index))).into_any_element());
        self.rolls("satellite", title, content, cx)
    }

    /// Where the satellite is in the sky, and where the pass leads it.
    fn sky_card(&self, _cx: &mut Context<Self>) -> Div {
        let (index, now) = (self.tracked, now());
        let view = self.sky.view(index, now);
        let up = view.is_some_and(|v| v.elevation > 0.0);
        let pass = match self.sky.outlook(index, now) {
            Outlook::Pass(pass) => Some(pass),
            _ => None,
        };
        let way = |from: f64, to: f64| -> Vec<(f32, f32)> {
            (0..=40)
                .filter_map(|i| {
                    let view = self.sky.view(index, from + (to - from) * i as f64 / 40.0)?;
                    Some(orbit::sky(&view, 74.0, 90.0))
                })
                .collect()
        };
        let whole = pass.map_or(Vec::new(), |p| way(p.rise, p.set));
        let dot = view.filter(|_| up).map(|v| orbit::sky(&v, 74.0, 90.0));
        let plot = drawing(180.0, move |b| {
            let middle = (90.0, 90.0);
            for radius in [25.0, 49.0, 74.0] {
                b.circle(middle, radius, Some(1.0), rgb(hue().mark));
            }
            b.shape(&[(90.0, 16.0), (90.0, 164.0)], Some(1.0), rgb(hue().line));
            b.shape(&[(16.0, 90.0), (164.0, 90.0)], Some(1.0), rgb(hue().line));
            b.shape(&whole, Some(2.2), rgb(glow()));
            if let Some(dot) = dot {
                b.circle(dot, 6.5, None, rgb(glow()));
            }
            for (name, x, y) in [
                ("N", 90.0, 12.0),
                ("E", 172.0, 95.0),
                ("S", 90.0, 178.0),
                ("W", 8.0, 95.0),
            ] {
                b.text(name, (x, y), 12.0, TextAlign::Center, hue().text_dim, None);
            }
        });
        let headline = match self.sky.outlook(index, now) {
            Outlook::NoData => "No orbit data yet".to_string(),
            Outlook::NoLocation => "Enter your grid locator in the settings".into(),
            Outlook::Fixed(true) => "Always in view".into(),
            Outlook::Fixed(false) => "Never in view".into(),
            Outlook::Never => "No pass in ten days".into(),
            Outlook::Pass(p) if p.rise <= now => format!("{} left", span(p.set - now)),
            Outlook::Pass(p) => format!("Rises in {}", span(p.rise - now)),
        };
        let mut facts: Vec<String> = Vec::new();
        if let Some(p) = pass {
            let highest = (0..=60)
                .map(|i| p.rise + (p.set - p.rise) * i as f64 / 60.0)
                .max_by(|a, b| {
                    let up = |t: &f64| self.sky.elevation(index, *t);
                    up(a).total_cmp(&up(b))
                });
            let time = highest.map_or(String::new(), |t| format!(" at {}", hour(t)));
            facts.push(format!("{} to {} UTC", moment(p.rise), hour(p.set)));
            facts.push(format!("Highest {:.0}°{time}", p.highest));
        }
        if let Some(view) = view.filter(|_| up) {
            facts.push(format!("Azimuth {:.0}°", view.azimuth));
            facts.push(format!("Elevation {:.0}°", view.elevation));
            facts.push(format!("{:.0} km away", view.distance));
        } else if let Some(p) = pass {
            let side = |time: f64| {
                let view = self.sky.view(index, time);
                view.map_or("", |v| orbit::compass(v.azimuth))
            };
            facts.push(format!("From {} to {}", side(p.rise), side(p.set)));
        }
        card().child(
            row()
                .gap(px(16.0))
                .child(div().flex_none().size(px(152.0)).child(plot))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.0))
                        .child(bold(headline).text_size(px(18.0)).line_height(px(24.0)))
                        .children(
                            facts
                                .into_iter()
                                .map(|f| div().text_color(rgb(hue().text_soft)).child(f)),
                        ),
                ),
        )
    }

    /// The coming passes of one satellite. Each can be recorded.
    pub fn passes_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (index, now) = (self.tracked, now());
        let title = self.small_title("Passes", None, cx);
        let mut day = String::new();
        let mut content = Vec::new();
        let passes: Vec<&Pass> = self
            .sky
            .passes(now)
            .filter(|p| p.satellite == index)
            .collect();
        for p in passes {
            let (number, records) = (p.number, self.will_record(p));
            if date_at(p.rise) != day {
                day = date_at(p.rise);
                content.push(caption(format!("{day}, UTC")).into_any_element());
            }
            content.push(
                entry(("later", number))
                    .child(two_lines(
                        format!("{} to {}", hour(p.rise), hour(p.set)),
                        format!("Up to {:.0}°", p.highest),
                    ))
                    .child(dim("Record").flex_none())
                    .child(toggle(records))
                    .on_click(Self::act(cx, move |s| s.toggle_pass(number)))
                    .into_any_element(),
            );
        }
        self.rolls("passes", title, content, cx)
    }

    /// Which passes are listed, what the radio does by itself, and what the map shows.
    pub fn sky_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Options", None, cx);
        let content = vec![
            caption("Passes in the list").into_any_element(),
            self.option_line("Hours ahead", "Hours ahead", cx),
            self.option_line("Lowest pass", "Lowest pass", cx),
            self.option_line("Satellites", "Satellites shown", cx),
            self.switch_line("Amateur satellites", "List of amateur satellites", cx),
            self.switch_line("CubeSats", "List of CubeSats", cx),
            self.switch_line("Weather satellites", "List of weather satellites", cx),
            self.switch_line("Space stations", "List of space stations", cx),
            caption("The radio follows").into_any_element(),
            self.switch_line("Doppler", "Doppler", cx),
            self.switch_line("Receive frequency", "Follow receive", cx),
            self.switch_line("Send frequency", "Follow send", cx),
            caption("Recording").into_any_element(),
            self.switch_line("Record every pass", passes::EVERY, cx),
            self.option_line("Record as", passes::RECORD_AS, cx),
            self.option_line("Remind me before a pass", passes::REMIND, cx),
            caption("On the map").into_any_element(),
            self.switch_line("Footprint", "Footprint", cx),
            self.switch_line("Names", "Names", cx),
            self.switch_line("Night", "Night", cx),
            caption("Data").into_any_element(),
            self.deed_line("Update the orbit data", "", cx, |s| s.update_orbits()),
            self.deed_line(
                "My location",
                self.text("Grid locator").to_string(),
                cx,
                |s| s.open_settings("Station"),
            ),
            self.deed_line("More settings", "", cx, |s| s.open_settings("Satellites")),
        ];
        self.rolls("sky options", title, content, cx)
    }

    /// The whole earth. What is chosen above is followed below.
    pub fn satellite_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (now, index) = (now(), self.tracked);
        let at = self.sky.at(index, now);
        let spot =
            |place: &perfect_sdr_orbit::Position| orbit::spot(place.latitude, place.longitude);
        let dot = at.as_ref().map(spot);
        let places: Vec<(usize, (f32, f32))> = self
            .satellites_wanted()
            .into_iter()
            .filter_map(|i| Some((i, spot(&self.sky.at(i, now)?))))
            .collect();
        let [past, next] = self.sky.track(index, now);
        let foot = at
            .as_ref()
            .filter(|_| self.is_on("Footprint"))
            .map(orbit::footprint);
        let dark = self.is_on("Night").then(|| orbit::night(now));
        let names = self.is_on("Names");
        let station = self.sky.home();
        let marks = places.clone();
        let paint = move |b: &mut crate::draw::Brush| {
            b.land(theme().land, None);
            grid(b, 1.0);
            if let Some(dark) = &dark {
                b.shape(dark, None, rgba(0x0000006b));
            }
            if let Some(foot) = &foot {
                b.shapes(foot, None, None, clear(glow(), 0x24));
                b.shapes(foot, Some(1.4), None, rgb(glow()));
            }
            b.shapes(&past, Some(1.4), Some(3.5), rgb(hue().text_dim));
            b.shapes(&next, Some(2.0), None, rgb(glow()));
            home(b, station);
            let pixels = |b: &crate::draw::Brush, n: f32| n / b.scale;
            for (i, (x, y)) in marks.iter().filter(|m| m.0 != index) {
                b.circle((*x, *y), pixels(b, 4.0), None, rgb(hue().text_soft));
                if names {
                    let at = (*x + pixels(b, 8.0), *y + pixels(b, 4.0));
                    let name = SATELLITES[*i].name;
                    b.text(
                        name,
                        at,
                        13.0,
                        TextAlign::Left,
                        hue().text_soft,
                        Some(theme().sea),
                    );
                }
            }
            if let Some(dot) = dot {
                b.circle(dot, pixels(b, 7.0), None, rgb(glow()));
                let at = (dot.0 + pixels(b, 12.0), dot.1 - pixels(b, 6.0));
                let name = SATELLITES[index].name;
                let color = hue().text_strong;
                b.text(name, at, 16.0, TextAlign::Left, color, Some(theme().sea));
            }
        };
        let middle = dot.or(station.map(|h| orbit::spot(h.latitude, h.longitude)));
        let usual = (middle.unwrap_or((180.0, 60.0)), WIDE);
        let map = self.globe_view(usual, places, |s, i| s.track(i), paint, cx);
        let chips = self
            .satellites_wanted()
            .into_iter()
            .chain(Self::qo100_index())
            .fold(Vec::new(), |mut all: Vec<usize>, i| {
                if !all.contains(&i) {
                    all.push(i);
                }
                all
            })
            .into_iter()
            .map(|i| {
                chip(("satellite", i), SATELLITES[i].name, i == index).on_click(Self::act(
                    cx,
                    move |s| {
                        s.track(i);
                        s.center_globe();
                    },
                ))
            })
            .collect();
        let view = self.sky.view(index, now);
        let (name, elevation) = (SATELLITES[index].name, view.map(|v| v.elevation));
        let headline = match elevation {
            Some(e) if e > 0.0 => format!("{name}, elevation {e:.0}°"),
            _ => name.to_string(),
        };
        let away = view.map_or(String::new(), |v| format!(", {:.0} km away", v.distance));
        let about = match self.sky.outlook(index, now) {
            Outlook::NoData => "No orbit data yet".to_string(),
            Outlook::NoLocation => "Enter your grid locator in the settings".into(),
            Outlook::Fixed(true) => format!("Always in view{away}"),
            Outlook::Fixed(false) => "Never in view".into(),
            Outlook::Never => "No pass in ten days".into(),
            Outlook::Pass(p) if p.rise <= now => format!("Sets at {}{away}", hour(p.set)),
            Outlook::Pass(p) => format!("Rises at {}{away}", moment(p.rise)),
        };
        let open = |s: &mut Self| s.open_page(Page::Satellite);
        let night = self.is_on("Night");
        let buttons =
            vec![chip_icon("night", "moon", night).on_click(Self::act(cx, |s| s.toggle("Night")))];
        self.map_page(map, chips, buttons, (headline, about), "Details", open, cx)
    }

    /// A map with chips above it, buttons at the right, and at the bottom what is chosen.
    #[allow(clippy::too_many_arguments)]
    pub fn map_page(
        &self,
        map: Stateful<Div>,
        chips: Vec<Stateful<Div>>,
        buttons: Vec<Stateful<Div>>,
        (headline, about): (String, String),
        open: &'static str,
        run: fn(&mut Self),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let back = chip_icon("map back", "before", false).on_click(Self::act(cx, Self::go_back));
        let center =
            chip_icon("center", "center", false).on_click(Self::act(cx, Self::center_globe));
        let size = px(HIGH);
        let buttons = buttons
            .into_iter()
            .chain([center])
            .map(|b| b.w(size).shadow_md().child(Self::stays(cx)))
            .collect::<Vec<_>>();
        column()
            .flex_1()
            .min_h_0()
            .child(
                map.child(
                    row()
                        .absolute()
                        .top(px(4.0))
                        .left_0()
                        .w_full()
                        .pl(px(12.0))
                        .child(back.w(size).child(Self::stays(cx)))
                        .child(strip("map chips", chips).flex_1().min_w_0()),
                )
                .child(
                    column()
                        .absolute()
                        .bottom(px(12.0))
                        .left_0()
                        .w_full()
                        .gap(px(10.0))
                        .child(
                            column()
                                .items_end()
                                .px(px(12.0))
                                .gap(px(8.0))
                                .children(buttons),
                        )
                        .child(
                            card().occlude().shadow_md().child(
                                row()
                                    .relative()
                                    .child(Self::stays(cx))
                                    .gap(px(10.0))
                                    .child(two_lines(headline, about))
                                    .child(chip("open", open, false).on_click(Self::act(cx, run))),
                            ),
                        ),
                ),
            )
            .into_any_element()
    }

    /// The transponder: what is received on top, below it what one needs every day.
    fn qo100_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let dish = flat("dish", "Dish").on_click(Self::act(cx, |s| s.open_page(Page::Dish)));
        let title = self.small_title("QO-100", Some(dish), cx);
        if self.qo100_downlink().is_none() {
            let words = match self.receiver() {
                None => "Connect a radio with a converter (LNB) at the dish first.".to_string(),
                Some(_) => format!(
                    "Your receiver is somewhere else. A converter (LNB) at the dish brings QO-100 to {:.3} MHz at the radio.",
                    (qo100::BEACON - self.converter()) / 1e6
                ),
            };
            let go: (&str, fn(&mut Self)) = match self.receiver() {
                None => ("Add a radio", |s| s.dialog = Some(Dialog::Radios)),
                Some(_) => ("Listen to QO-100", Self::open_qo100),
            };
            let content = vec![
                remark(words).text_color(rgb(hue().text)).into_any_element(),
                row()
                    .px(px(SIDES))
                    .child(chip("go", go.0, true).on_click(Self::act(cx, go.1)))
                    .into_any_element(),
                caption("Setup").into_any_element(),
                self.deed_line(
                    "Converter (LNB)",
                    format!("{} MHz", self.converter() / 1e6),
                    cx,
                    |s| s.open_settings("Satellites"),
                ),
                self.page_line("Dish", "", Page::Dish, cx),
            ];
            return self.rolls("qo100", title, content, cx);
        }
        let lies = area.0 > area.1;
        let width = if lies { area.0 / 2.0 } else { area.0 };
        // Eleven digits, and the three spaces between their groups.
        let scale = ((width - 2.0 * SIDES) / 288.0).clamp(0.8, 1.35);
        let inside = Inside {
            module: Module::CloseUp,
            bare: true,
        };
        let height = (area.1 * 0.36).max(180.0);
        let picture = self.within_area(inside, (width, height), |s| s.close_up(cx));
        let picture = row()
            .items_stretch()
            .flex_none()
            .when(!lies, |d| d.h(px(height)))
            .when(lies, |d| d.flex_1().min_h_0())
            .child(picture);
        let above =
            column()
                .flex_none()
                .px(px(SIDES))
                .child(self.digits(self.selected(), scale, cx));
        let mut lines = vec![
            strip(
                "places",
                self.qo100_places(cx).into_iter().map(|b| {
                    b.flex_none()
                        .h(px(HIGH - 2.0))
                        .px(px(14.0))
                        .rounded(px(10.0))
                }),
            )
            .into_any_element(),
            self.switch_line("Beacon lock", qo100::LOCK, cx),
        ];
        let level = self.selected_report().and_then(|r| r.beacon_db);
        lines.push(self.page_line(
            "Beacon above noise",
            level.map_or("Not heard".into(), |l| format!("{l:.0} dB")),
            Page::Beacon,
            cx,
        ));
        let own = self
            .own_uplink()
            .map_or(String::new(), |hz| format!("{} MHz", mhz(hz)));
        lines.push(self.page_line("You send on", own, Page::Talk, cx));
        lines.push(self.switch_line("Link send to receive", "Link send", cx));
        lines.push(self.switch_line("Beacon level in the picture", "Beacon level", cx));
        lines.push(self.switch_line("Band plan in the picture", "Band plan", cx));
        let list = self.scrolls(
            "qo100 lines",
            column()
                .id("qo100 lines")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(lines),
            cx,
        );
        if lies {
            return column()
                .flex_1()
                .min_h_0()
                .child(title)
                .child(
                    row()
                        .items_stretch()
                        .flex_1()
                        .min_h_0()
                        .child(
                            column()
                                .w(relative(0.5))
                                .min_h_0()
                                .child(above)
                                .child(picture),
                        )
                        .child(column().w(relative(0.5)).min_h_0().child(list)),
                )
                .into_any_element();
        }
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(above)
            .child(picture)
            .child(list)
            .into_any_element()
    }

    /// Dish, beacon and the way to talk have a page each, with what a larger screen shows in a part of the window.
    pub fn qo100_part(
        &mut self,
        name: &'static str,
        module: Module,
        area: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self.small_title(SharedString::from(name), None, cx);
        let part = self.part_page(module, (area.0, area.1 - 50.0), cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(part)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::span;

    #[test]
    fn says_how_long_it_takes() {
        assert_eq!(span(10.0), "1 min");
        assert_eq!(span(22.0 * 60.0), "22 min");
        assert_eq!(span(3.1 * 3600.0), "3 h");
    }
}
