// SPDX-License-Identifier: MPL-2.0

//! Propagation on a phone: first which bands are open, then the map and the rest, each on a page of its own.

use gpui::{AnyElement, Context, div, prelude::*, px, rgb};
use perfect_sdr_propagation::beacons::{self, FREQUENCIES};
use perfect_sdr_propagation::reports::{BANDS, BROADCAST, Condition};
use perfect_sdr_propagation::{distance, space};

use super::Page;
use super::kit::*;
use crate::orbit;
use crate::propagation::{PAGES, hours, kilometres};
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

/// How many degrees the map shows at first.
const WIDE: f32 = 120.0;

/// A line with the name of a band and how open it is.
fn open_line(
    name: &'static str,
    condition: Option<Condition>,
    right: String,
) -> gpui::Stateful<gpui::Div> {
    let part = condition.map_or(0.0, |c| c as usize as f32 / 4.0);
    let weak = condition.is_none_or(|c| c <= Condition::Poor);
    entry(name)
        .whitespace_nowrap()
        .child(bold(name).flex_none().w(px(58.0)).text_size(px(16.0)))
        .child(bar(part, hue().accent).flex_1().max_w(px(120.0)))
        .child(
            div()
                .flex_none()
                .w(px(76.0))
                .when(weak, |d| d.text_color(rgb(hue().text_dim)))
                .child(condition.map_or("Unknown", Condition::label)),
        )
        .child(div().flex_1())
        .child(dim(right).flex_none())
}

impl Station {
    pub fn air_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let time = now();
        let map = flat("open map", "Map").on_click(Self::act(cx, |s| s.open_page(Page::AirMap)));
        let title = self.small_title("Propagation", Some(map), cx);
        let (headline, text) = self.conditions(time);
        let p = &self.propagation;
        let kp = p
            .kp_now(time)
            .map(|kp| format!("Kp {kp:.1}, {}.", space::field(kp).to_lowercase()));
        let flux = p.sun_now(time).0.map(|f| format!("Solar flux {f:.0}."));
        let space: Vec<String> = kp.into_iter().chain(flux).collect();
        let openings = p.openings(time);
        // What helps if nothing can be said.
        let help: Option<(&'static str, fn(&mut Self))> = match openings {
            Some(_) => None,
            None if self.sky.home().is_none() => {
                Some(("Enter your place", |s| s.open_settings("Station")))
            }
            None if p.is_loading() => None,
            None => Some(("Load now", Self::update_propagation)),
        };
        let mut content = vec![
            card()
                .gap(px(3.0))
                .child(bold(headline).text_size(px(17.0)))
                .child(div().text_color(rgb(hue().text_soft)).child(text))
                .when(!space.is_empty(), |d| d.child(dim(space.join(" "))))
                .children(help.map(|(name, run)| {
                    row()
                        .pt(px(8.0))
                        .child(chip(name, name, true).on_click(Self::act(cx, run)))
                }))
                .into_any_element(),
        ];
        content.extend(BANDS.iter().enumerate().map(|(i, band)| {
            let opening = openings.map(|o| &o.bands[i]);
            let far = opening.and_then(|o| o.farthest());
            open_line(
                band.name,
                opening.map(|o| o.condition()),
                far.map_or(String::new(), kilometres),
            )
            .on_click(Self::act(cx, move |s| {
                s.set_option("Map band", BANDS[i].name);
                s.open_page(Page::AirBand);
            }))
            .into_any_element()
        }));
        let beacon = beacons::sending(0, time);
        let beacon = format!("{}, {:.3}", beacon.place, FREQUENCIES[0].1 / 1e6);
        content.push(self.page_line("Beacons on now", beacon, Page::AirBeacons, cx));
        content.push(self.page_line("Shortwave broadcast", "", Page::AirBroadcast, cx));
        content.push(self.page_line("Magnetic field and sun", "4 days", Page::AirSpace, cx));
        content.push(self.page_line("Web pages", "", Page::AirWeb, cx));
        content.push(
            self.deed_line("Update now", self.propagation_words(), cx, |s| {
                s.update_propagation()
            }),
        );
        content.push(self.deed_line("Settings", "", cx, |s| s.open_settings("Propagation")));
        self.rolls("propagation", title, content, cx)
    }

    /// One band: who is heard on it, and how it was during the last day.
    pub fn air_band(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let time = now();
        let i = self.map_band();
        let band = BANDS[i].name;
        let map = flat("open map", "Map").on_click(Self::act(cx, |s| s.open_page(Page::AirMap)));
        let title = self.small_title(band, Some(map), cx);
        let openings = self.propagation.openings(time);
        let opening = openings.map(|o| &o.bands[i]);
        let bars = openings.map_or(Vec::new(), |o| {
            let mut bars = self.propagation.history.around(o, i, time);
            bars.push(Some(o.bands[i].count));
            bars
        });
        let words = |value: Option<String>| value.unwrap_or_else(|| "Unknown".into());
        let far = opening.map(|o| o.farthest().map_or("Nobody".into(), kilometres));
        let mut content = vec![
            self.fact_line(
                "Condition",
                "Bands",
                words(opening.map(|o| o.condition().label().into())),
                cx,
            ),
            self.fact_line(
                "Reports in the last hour",
                "",
                words(opening.map(|o| o.count.to_string())),
                cx,
            ),
            self.fact_line("Farthest", "", words(far), cx),
            caption("Reports in the last 24 hours").into_any_element(),
            div()
                .flex_none()
                .mx(px(SIDES))
                .h(px(90.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(hours(bars))
                .into_any_element(),
        ];
        if let Some(beacon) = FREQUENCIES.iter().position(|f| f.0 == band) {
            content.push(caption("Beacon that sends now").into_any_element());
            content.push(self.beacon_line(beacon, cx));
        }
        if let Some(openings) = openings {
            let about = format!("The reports are those to and from {}.", openings.name());
            content.push(remark(about).into_any_element());
        }
        self.rolls("propagation band", title, content, cx)
    }

    pub fn air_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let time = now();
        let band = self.map_band();
        let paint = self.ways_heard(time, Some(14.0));
        let home = self.home_point().map(|h| orbit::spot(h.0, h.1));
        let usual = (home.unwrap_or((190.0, 60.0)), WIDE);
        let map = self.globe_view(usual, Vec::new(), |_, _| {}, paint, cx);
        let chips = BANDS
            .iter()
            .enumerate()
            .map(|(i, b)| {
                chip(b.name, b.name, i == band).on_click(Self::act(cx, move |s| {
                    s.set_option("Map band", BANDS[i].name)
                }))
            })
            .collect();
        let name = BANDS[band].name;
        let texts = match self.propagation.openings(time) {
            Some(openings) => {
                let opening = &openings.bands[band];
                let condition = opening.condition().label().to_lowercase();
                let far = opening
                    .farthest()
                    .map_or(String::new(), |km| format!(", farthest {}", kilometres(km)));
                let headline = format!("{name} is {condition}");
                (headline, format!("{} reports{far}", opening.count))
            }
            None => {
                let (headline, text) = self.conditions(time);
                (headline.to_string(), text)
            }
        };
        let night = self.is_on("Night");
        let buttons = vec![
            chip_icon("map options", "dsp", false)
                .on_click(Self::act(cx, |s| s.open_page(Page::AirOptions))),
            chip_icon("night", "moon", night).on_click(Self::act(cx, |s| s.toggle("Night"))),
        ];
        let open = |s: &mut Self| s.open_page(Page::AirBand);
        self.map_page(map, chips, buttons, texts, "Show", open, cx)
    }

    pub fn air_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("On the map", None, cx);
        let content = ["Heard paths", "Beacons", "Names", "Night"]
            .map(|name| self.switch_line(name, name, cx));
        self.rolls("map options", title, content, cx)
    }

    /// Which beacon sends on one of the frequencies now, and a button to listen.
    fn beacon_line(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let (band, hz) = FREQUENCIES[i];
        let beacon = beacons::sending(i, now());
        let far = self.home_point().map_or(String::new(), |h| {
            format!(", {}", kilometres(distance(h, beacon.at())))
        });
        let silent = if beacon.active { "" } else { ", silent" };
        let about = format!("{} {}{far}{silent}", beacon.call, beacon.place);
        let listening = self.receiver().is_some_and(|r| r.frequency == hz);
        let reached = self.reaches(hz);
        let label = if reached { "Listen" } else { "Too low" };
        entry(("beacon", i))
            .child(two_lines(format!("{band}, {:.3} MHz", hz / 1e6), about))
            .child(
                chip(("hear beacon", i), label, listening)
                    .when(!reached, |d| d.opacity(0.45))
                    .on_click(Self::act(cx, move |s| match s.listen_to_beacons(i) {
                        Ok(()) => s.say(format!("Listening to the beacons on {band}")),
                        Err(e) => s.say(e),
                    })),
            )
            .into_any_element()
    }

    pub fn air_beacons(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Beacons", None, cx);
        let next = beacons::remaining(now()).ceil();
        let mut content = vec![
            remark(format!(
                "Eighteen stations around the world send one after the other. The next one begins in {next:.0} s."
            ))
            .into_any_element(),
        ];
        content.extend((0..FREQUENCIES.len()).map(|i| self.beacon_line(i, cx)));
        content.extend(self.which_receiver(cx));
        self.rolls("beacons", title, content, cx)
    }

    pub fn air_broadcast(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Broadcast", None, cx);
        let openings = self.propagation.openings(now());
        let mut content = vec![
            remark("MHz. How open they are follows from the closest amateur band.")
                .into_any_element(),
        ];
        content.extend(BROADCAST.map(|(name, low, high, band)| {
            let condition = openings.map(|o| o.bands[band].condition());
            open_line(name, condition, format!("{low:.2} to {high:.2}"))
                .cursor_default()
                .into_any_element()
        }));
        self.rolls("broadcast", title, content, cx)
    }

    /// The magnetic field over some days, and the sun.
    pub fn air_space(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Magnetic field and sun", None, cx);
        let size = (area.0, 230.0);
        let chart = self.part_page(Module::Magnetic, size, cx);
        let mut content = vec![
            column()
                .flex_none()
                .h(px(size.1))
                .child(chart)
                .into_any_element(),
        ];
        let facts = self.space_facts();
        content.extend(facts.map(|(name, value)| self.fact_line(name, "", value, cx)));
        self.rolls("space weather", title, content, cx)
    }

    pub fn air_web(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Web pages", None, cx);
        let content: Vec<_> = PAGES
            .iter()
            .map(|(name, address)| {
                entry(*name)
                    .child(div().flex_1().child(*name))
                    .child(icon("own", 18.0, hue().text_dim))
                    .on_click(Self::act(cx, move |s| s.propagation.open = Some(address)))
                    .into_any_element()
            })
            .collect();
        self.rolls("web pages", title, content, cx)
    }
}
