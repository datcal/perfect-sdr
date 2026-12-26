// SPDX-License-Identifier: MPL-2.0

//! The screens for pictures, for the conditions on shortwave, and for tests of the transmitter.

use gpui::{Context, Div, Stateful, div, prelude::*, px, relative, rgb};
use perfect_sdr_propagation::beacons::{self, FREQUENCIES};
use perfect_sdr_propagation::reports::{BANDS, BROADCAST, Condition};
use perfect_sdr_propagation::space;

use super::*;
use crate::propagation::{PAGES, hours, kilometres, steps};
use crate::ribbon::PICTURES;
use crate::screen::mhz;
use crate::sstv;
use crate::transmit::{LONGEST, LOWER, SPEED, TEXT, is_ham};

/// The body of a screen with something narrow at its right side, or below if the iPad stands upright.
fn sides(upright: bool, left: Div, right: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .px(px(tight(12.0)))
        .pb(px(tight(12.0)))
        .gap(px(tight(10.0)))
        .when(upright, |d| d.flex_col())
        .child(left.flex_1().min_w_0().min_h_0().gap(px(tight(10.0))))
        .child(right)
        .into_any_element()
}

impl Station {
    // Pictures

    pub(super) fn sstv_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if desk() {
            return self.sstv_desk(cx);
        }
        let shown = self.shown_picture();
        let saved = self.is_picture_saved();
        let color = self.current().map_or(hue().text, Radio::color);
        let narrow = self.window.0 < wide(1250.0);
        let words = match shown.lines.is_empty() {
            true => shown.title,
            false => format!("{}, {}", shown.title, shown.lines),
        };
        let folder = match narrow {
            true => round("folder", "folder", false),
            false => pictured("folder", "folder", "Open in Files", false),
        };
        let head = self
            .head(Some("SSTV"), cx)
            .child(self.radio_button(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(color))
                    .child(words),
            )
            .child(
                pill("add", "Add to logbook", false).on_click(Self::act(cx, Self::start_contact)),
            )
            .child(folder.on_click(Self::act(cx, |s| s.open_recordings = true)))
            .child(
                pictured(
                    "save",
                    "save",
                    if saved { "Saved" } else { "Save picture" },
                    true,
                )
                .on_click(Self::act(cx, move |s| {
                    if !saved {
                        s.save_this_picture();
                    }
                })),
            );
        let progress = shown.progress;
        let picture = column()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(hue().well))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(tight(6.0)))
                    .child(shown.picture),
            )
            .child(
                div()
                    .flex_none()
                    .h(px(tight(4.0)))
                    .child(div().h_full().w(relative(progress)).bg(rgb(color))),
            )
            .child(rounded_off(tight(14.0), None));
        let left = column()
            .child(picture)
            .child(self.picture_strip(shown.note, cx));
        let upright = self.is_upright();
        let side = self.picture_side(upright, cx);
        vec![head.into_any_element(), sides(upright, left, side)]
    }

    /// The pictures that were saved, the newest first.
    pub(super) fn picture_tiles(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let today = date();
        self.pictures
            .saved
            .iter()
            .enumerate()
            .map(|(i, saved)| {
                let path = saved.path.clone();
                let open = self.pictures.open.as_ref().is_some_and(|o| o.0 == path);
                column()
                    .id(("saved", i))
                    .flex_none()
                    .w(px(wide(124.0)))
                    .gap(px(tight(4.0)))
                    .cursor_pointer()
                    .child(
                        div()
                            .h(px(tight(94.0)))
                            .rounded(px(tight(8.0)))
                            .bg(rgb(hue().well))
                            .border_2()
                            .border_color(rgb(if open { hue().text_strong } else { hue().panel }))
                            .overflow_hidden()
                            .children(saved.image.clone().map(sstv::fitted)),
                    )
                    .child(
                        dim(sstv::time_label(sstv::name(&saved.path), &today))
                            .text_size(px(small())),
                    )
                    .on_click(Self::act(cx, move |s| {
                        // Once more goes back to the present picture.
                        s.pictures.wanted = Some((!open).then(|| path.clone()));
                    }))
            })
            .collect()
    }

    fn picture_strip(&self, note: String, cx: &mut Context<Self>) -> Div {
        let all = self.picture_tiles(cx);
        let title = match all.len() {
            0 => "Saved pictures, none yet".to_string(),
            n => format!("Saved pictures, {n}"),
        };
        card()
            .flex_none()
            .p(px(tight(12.0)))
            .child(
                row()
                    .justify_between()
                    .gap(px(tight(12.0)))
                    .text_size(px(small()))
                    .child(
                        self.label(title, "Saved pictures", cx)
                            .flex_none()
                            .text_color(rgb(hue().text_dim)),
                    )
                    .child(dim(note).min_w_0().truncate()),
            )
            .when(!all.is_empty(), |d| {
                d.child(
                    div()
                        .id("saved pictures")
                        .flex()
                        .gap(px(tight(9.0)))
                        .overflow_x_scroll()
                        .children(all),
                )
            })
    }

    /// The frequencies on which pictures are sent.
    pub(super) fn picture_places(&self, cx: &mut Context<Self>) -> Div {
        let tuned = self.receiver().map(|r| r.frequency);
        let places = PICTURES.iter().map(|&(name, mhz, mode)| {
            let hz = (mhz * 1e6).round();
            let on = tuned.is_some_and(|t| (t - hz).abs() < 500.0);
            chip(name, format!("{name} {mhz:.3}"), on).on_click(Self::act(cx, move |s| {
                if s.has_radio() {
                    s.jump_with(hz, mode)
                }
            }))
        });
        wrap(places.collect::<Vec<_>>())
    }

    pub(super) fn picture_modes(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.choice("Picture mode");
        let all = crate::panels::choices("Picture mode").iter().enumerate();
        let all = all.map(|(i, name)| {
            chip(*name, *name, i == chosen)
                .on_click(Self::act(cx, move |s| s.set_choice("Picture mode", i)))
        });
        wrap(all.collect::<Vec<_>>())
    }

    fn picture_side(&self, upright: bool, cx: &mut Context<Self>) -> Div {
        let (places, picture_modes) = (self.picture_places(cx), self.picture_modes(cx));
        let volume = self.receiver().map_or(0.0, |r| r.volume);
        let controls = card()
            .id("picture controls")
            .pr(px(tight(18.0)))
            .flex_initial()
            .min_h_0()
            .overflow_y_scroll()
            .when(upright, |d| d.flex_1())
            .when(self.has_receiver_here(), |d| {
                d.child(self.large_digits(330.0, cx))
            })
            .child(above("Where pictures are sent"))
            .child(places)
            .child(above("Receiver mode"))
            .child(self.mode_segments(cx))
            .child(
                self.label("Picture mode", "Picture mode", cx)
                    .pt(px(tight(4.0)))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(picture_modes)
            .child(self.slide_row("Volume", Slider::Volume, format!("{volume:.0} %"), cx));
        let controls = self.scrolls("picture controls", controls, cx);
        div()
            .flex()
            .flex_none()
            .min_h_0()
            .gap(px(tight(10.0)))
            .map(|d| match upright {
                true => d.w_full().h(px(tight(470.0))),
                false => d.flex_col().w(px(wide(380.0))),
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    // The names in the spectrum need this much.
                    .min_h(px(tight(240.0)))
                    .child(self.panes(cx)),
            )
            .child(controls)
    }

    // Conditions

    pub(super) fn propagation_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if desk() {
            return self.propagation_desk(cx);
        }
        let upright = self.is_upright();
        let (chosen, narrow) = (self.map_band(), self.window.0 < wide(1250.0));
        let bands = BANDS.iter().enumerate().map(|(i, b)| {
            // The unit is once enough.
            let short = b.name.trim_end_matches(" m");
            (i, if i == chosen { b.name } else { short })
        });
        let bands = Self::segments("map band", bands, Some(chosen), cx, |s, i| {
            s.set_option("Map band", BANDS[i].name)
        });
        let open = self.tablet.sheet;
        let map_name = if narrow { "Map" } else { "On the map" };
        let pages_name = if narrow { "Web" } else { "Web pages" };
        let head = self
            .head(None, cx)
            .child(
                bold("Propagation")
                    .flex_none()
                    .mr(px(tight(6.0)))
                    .text_size(px(if upright { 20.0 } else { 26.0 }))
                    .line_height(px(wide(32.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .when(!upright, |d| d.child(bands))
            .child(div().flex_1())
            .child(self.sheet_button(
                "propagation map",
                Sheet::PropagationMap,
                pill(
                    "propagation map",
                    format!("{map_name} {DOWN}"),
                    open == Some(Sheet::PropagationMap),
                ),
                cx,
            ))
            .child(self.sheet_button(
                "web pages",
                Sheet::WebPages,
                pill(
                    "web pages",
                    format!("{pages_name} {DOWN}"),
                    open == Some(Sheet::WebPages),
                ),
                cx,
            ))
            .child(round("load", "loop", false).on_click(Self::act(cx, Self::update_propagation)));
        let second = upright.then(|| {
            let bands = BANDS.iter().enumerate().map(|(i, b)| (i, b.name));
            let bands = Self::segments("map band", bands, Some(chosen), cx, |s, i| {
                s.set_option("Map band", BANDS[i].name)
            });
            div()
                .flex_none()
                .px(px(tight(12.0)))
                .pb(px(tight(10.0)))
                .child(bands)
                .into_any_element()
        });
        let map = self.conditions_map(cx);
        let left = column().child(map).child(
            row()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .gap(px(tight(10.0)))
                .child(self.magnetic_card(cx))
                .child(self.beacon_list(cx)),
        );
        let (title, text) = self.conditions(now());
        let home = self.sky.home().is_some();
        let flux = match self.propagation.sun_now(now()).0 {
            Some(flux) if home => format!("{text} Solar flux {flux:.0}."),
            _ => text,
        };
        let verdict = card()
            .flex_none()
            .gap(px(tight(4.0)))
            .child(headline(title).text_size(px(letters(18.0))))
            .child(div().text_color(rgb(hue().text_dim)).child(flux))
            .when(!home, |d| {
                d.child(
                    chip("my location", "My location", false)
                        .on_click(Self::act(cx, |s| s.open_settings("Station"))),
                )
            });
        let right = column()
            .flex_none()
            .min_h_0()
            .gap(px(tight(10.0)))
            .map(|d| match upright {
                true => d.w_full().h(px(tight(420.0))),
                false => d.w(px(if narrow { 370.0 } else { 410.0 })),
            })
            .child(verdict)
            .child(self.band_card(cx));
        std::iter::once(head.into_any_element())
            .chain(second)
            .chain([sides(upright, left, right)])
            .collect()
    }

    pub(super) fn conditions_map(&mut self, cx: &mut Context<Self>) -> Div {
        let band = self.map_band();
        let time = now();
        let home = self.home_point();
        let (title, about) = match self.propagation.openings(time) {
            Some(o) => {
                let b = &o.bands[band];
                let condition = b.condition().label().to_lowercase();
                let far = b.farthest().map(kilometres);
                let far = far.map_or(String::new(), |f| format!(", farthest {f}"));
                (
                    format!("{} is {condition}", BANDS[band].name),
                    format!("{} reports in the last hour{far}", b.count),
                )
            }
            None if home.is_none() => (
                BANDS[band].name.to_string(),
                "Enter your location to see who is heard".into(),
            ),
            None if self.propagation.is_loading() => {
                (BANDS[band].name.to_string(), "Loading reports".into())
            }
            None => (BANDS[band].name.to_string(), "No recent reports".into()),
        };
        let paint = self.ways_heard(now(), None);
        let x = home.map_or(190.0, |h| h.1 as f32 + 180.0);
        let map = self.globe_view(((x, 80.0), 168.0), Vec::new(), |_, _| {}, paint, cx);
        column()
            .relative()
            .flex_grow(1.7)
            .flex_basis(px(0.0))
            .min_h_0()
            .overflow_hidden()
            .child(map)
            .child(rounded_off(tight(14.0), None))
            .child(
                column()
                    .absolute()
                    .left(px(tight(12.0)))
                    .bottom(px(tight(12.0)))
                    .px(px(tight(14.0)))
                    .py(px(tight(10.0)))
                    .rounded(px(tight(12.0)))
                    .bg(clear(hue().panel, 0xe6))
                    .child(bold(title).text_color(rgb(hue().text_strong)))
                    .child(dim(about).text_size(px(small())))
                    // An iPad has them in the list of bands.
                    .when(desk(), |d| {
                        d.child(
                            dim("Reports in the last 24 hours")
                                .pt(px(6.0))
                                .text_size(px(small())),
                        )
                        .child(
                            div()
                                .w(px(220.0))
                                .h(px(26.0))
                                .child(hours(self.band_bars(band, time))),
                        )
                    }),
            )
    }

    /// The magnetic field in words, and a blackout if there is one.
    pub(super) fn magnetic_words(&self) -> Div {
        let time = now();
        let about = match (
            self.propagation.kp_now(time),
            self.propagation.kp_ahead(time),
        ) {
            (Some(kp), Some(most)) => format!(
                "Kp {kp:.1}, {}. Up to {most:.1} in the next 24 hours.",
                space::field(kp).to_lowercase()
            ),
            (Some(kp), None) => format!("Kp {kp:.1}, {}.", space::field(kp).to_lowercase()),
            _ => "No recent values".into(),
        };
        let blackout = self.propagation.scales(time).filter(|s| s.blackout > 0);
        column()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(
                dim(about)
                    .text_size(px(small()))
                    .line_height(px(wide(18.0))),
            )
            .children(blackout.map(|s| {
                div()
                    .text_color(rgb(hue().transmit_text))
                    .child(format!("Radio blackout R{} of 5", s.blackout))
            }))
    }

    fn magnetic_card(&self, cx: &mut Context<Self>) -> Div {
        card()
            .flex_none()
            .w(px(wide(270.0)))
            .child(
                self.label("Magnetic field", "Magnetic field", cx)
                    .text_size(px(normal() + 2.0))
                    .font_weight(BOLD)
                    .text_color(rgb(hue().text_strong)),
            )
            .child(self.magnetic_words())
            .child(div().flex_1().min_h_0().child(self.magnetic_chart()))
    }

    /// The beacons that send at this moment.
    pub(super) fn beacon_rows(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let time = now();
        let rows = FREQUENCIES.iter().enumerate().map(|(i, (band, hz))| {
            let beacon = beacons::sending(i, time);
            let listening = self.receiver().is_some_and(|r| r.frequency == *hz);
            let reached = self.reaches(*hz);
            let place = match beacon.active {
                true => format!("{}, {}", beacon.call, beacon.place),
                false => format!("{}, silent", beacon.call),
            };
            line()
                .min_h(px(tight(43.0)))
                .py(px(2.0))
                .whitespace_nowrap()
                .child(
                    bold(*band)
                        .flex_none()
                        .w(px(wide(42.0)))
                        .text_color(rgb(hue().text_strong)),
                )
                .child(
                    dim(format!("{:.3}", hz / 1e6))
                        .flex_none()
                        .w(px(wide(54.0))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(!beacon.active, |d| d.text_color(rgb(hue().text_faint)))
                        .child(place),
                )
                .child(
                    chip(*band, if reached { "Listen" } else { "Too low" }, listening)
                        .h(px(tight(36.0)))
                        .when(!reached, |d| d.opacity(0.45))
                        .on_click(Self::act(cx, move |s| match s.listen_to_beacons(i) {
                            Ok(()) => s.show_with_receiver(Screen::Receive),
                            Err(e) => s.say(e),
                        })),
                )
        });
        rows.collect()
    }

    fn beacon_list(&self, cx: &mut Context<Self>) -> Div {
        let next = format!("Next in {:.0} s", beacons::remaining(now()).ceil());
        let rows = self.beacon_rows(cx);
        let list = column()
            .id("beacons")
            .pr(px(tight(12.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows);
        card()
            .flex_1()
            .min_w_0()
            .gap(px(tight(4.0)))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(
                        self.label("Beacons sending now", "Beacons", cx)
                            .text_size(px(normal() + 2.0))
                            .font_weight(BOLD)
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(dim(next).text_size(px(small()))),
            )
            .child(self.scrolls("beacons", list, cx))
    }

    /// What is open where broadcasters send.
    pub(super) fn broadcast_rows(&self) -> Vec<Div> {
        let openings = self.propagation.openings(now());
        let rows = BROADCAST.iter().map(|(name, low, high, band)| {
            let condition = openings.map(|o| o.bands[*band].condition());
            line()
                .px(px(tight(10.0)))
                .min_h(px(tight(39.0)))
                .py(px(2.0))
                .child(
                    bold(*name)
                        .flex_none()
                        .w(px(wide(46.0)))
                        .text_color(rgb(hue().text_strong)),
                )
                .child(div().flex_1().child(format!("{low:.2} to {high:.2}")))
                .child(dim(condition.map_or("Unknown", Condition::label)))
        });
        rows.collect()
    }

    fn band_card(&self, cx: &mut Context<Self>) -> Div {
        let time = now();
        let openings = self.propagation.openings(time);
        let chosen = self.map_band();
        let close = self.window.0 < wide(1250.0) && !self.is_upright();
        let rows = BANDS.iter().enumerate().map(|(i, band)| {
            let opening = openings.map(|o| &o.bands[i]);
            let condition = opening.map(|o| o.condition());
            let far = opening.and_then(|o| o.farthest()).map(kilometres);
            line()
                .id(band.name)
                .px(px(tight(10.0)))
                .min_h(px(tight(41.0)))
                .py(px(2.0))
                .gap(px(if close { 7.0 } else { 10.0 }))
                .whitespace_nowrap()
                .cursor_pointer()
                .when(i == chosen, |d| {
                    d.bg(rgb(hue().button)).rounded(px(tight(10.0)))
                })
                .child(
                    bold(band.name)
                        .flex_none()
                        .w(px(wide(46.0)))
                        .text_color(rgb(hue().text_strong)),
                )
                .child(steps(condition.unwrap_or(Condition::Closed)))
                .child(
                    div()
                        .flex_none()
                        .w(px(wide(74.0)))
                        .child(condition.map_or("Unknown", Condition::label)),
                )
                .child(
                    row()
                        .flex_1()
                        .justify_end()
                        .text_size(px(small()))
                        .text_color(rgb(hue().text_dim))
                        .children(far),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(if close { 48.0 } else { 62.0 }))
                        .h(px(tight(22.0)))
                        .child(hours(self.band_bars(i, time))),
                )
                .on_click(Self::act(cx, move |s| {
                    s.set_option("Map band", BANDS[i].name)
                }))
        });
        let broadcast = self.broadcast_rows();
        let list = column()
            .id("bands")
            .pr(px(tight(12.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows.collect::<Vec<_>>())
            .child(
                self.label("Shortwave broadcast", "Shortwave broadcast", cx)
                    .px(px(tight(10.0)))
                    .pt(px(tight(9.0)))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .children(broadcast);
        let name = openings.map_or(String::new(), |o| format!(", {}", o.name()));
        card()
            .flex_1()
            .min_h_0()
            .gap(px(tight(4.0)))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim))
                    .child(self.label(format!("Bands, last hour{name}"), "Bands", cx))
                    .child("24 hours"),
            )
            .child(self.scrolls("bands", list, cx))
    }

    pub(super) fn propagation_map_sheet(&self, cx: &mut Context<Self>) -> Div {
        let switches = ["Heard paths", "Beacons", "Night", "Names"]
            .map(|name| self.switch_row(name, name, cx));
        column()
            .child(headline("On the map"))
            .child(column().children(switches))
            .child(
                chip("center", "Center it again", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.tablet.sheet = None;
                        s.center_globe()
                    })),
            )
    }

    pub(super) fn pages_sheet(&self, cx: &mut Context<Self>) -> Div {
        let pages = PAGES.map(|(name, address)| {
            line()
                .id(name)
                .cursor_pointer()
                .child(div().flex_1().child(name))
                .child(dim(MORE))
                .on_click(Self::act(cx, move |s| {
                    s.propagation.open = Some(address);
                    s.tablet.sheet = None;
                }))
        });
        column()
            .child(headline("Web pages"))
            .child(column().children(pages))
    }

    // Tests of the transmitter

    pub(super) fn transmit_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self.head(Some("Transmit test"), cx).child(
            dim("Nothing goes on the air. The test is recorded, so you can hear how you would sound.")
                .min_w_0()
                .truncate(),
        );
        let place = self.sending_place();
        let verdict = match self.qo100_send() {
            Some(Err(why)) => why.to_string(),
            Some(Ok(_)) => "Allowed by the QO-100 band plan".into(),
            None if is_ham(place.hz) => "Inside a ham band".into(),
            None => "Outside the ham bands".into(),
        };
        let about = match self.has_receiver_here() {
            true => format!("{verdict}, as receiver {}", self.selected() + 1),
            false => verdict,
        };
        let digits = match self.has_receiver_here() {
            true => self.large_digits(250.0, cx),
            false => bold(format!("{} MHz", mhz(place.hz)))
                .text_size(px(letters(30.0)))
                .line_height(px(wide(40.0)))
                .text_color(rgb(hue().text_strong)),
        };
        let upright = self.is_upright();
        let tuned = card().flex_none().child(
            div()
                .flex()
                .items_center()
                .gap(px(tight(24.0)))
                .child(
                    column()
                        .flex_none()
                        .child(digits)
                        .child(dim(about).text_size(px(small()))),
                )
                .child(div().flex_1().min_w_0().child(self.mode_segments(cx))),
        );
        let left = column()
            .child(tuned)
            .child(self.last_test_line(cx))
            .child(div().flex().flex_1().min_h_0().child(self.panes(cx)));
        let level = self.test_now().filter(|_| self.is_speaking());
        let level = level.map_or(0.0, |t| {
            ((20.0 * t.1.max(1e-4).log10() + 40.0) / 40.0).clamp(0.0, 1.0)
        });
        let gain = self.value(Slider::Microphone);
        let microphone = line()
            .id("microphone")
            .cursor_pointer()
            .child(self.label("Microphone", "Microphone", cx).flex_1())
            .child(
                dim(format!("{} {MORE}", self.microphone_name()))
                    .min_w_0()
                    .truncate(),
            )
            .on_click(Self::act(cx, |s| s.open_settings("Transmit")));
        let voice = card()
            .flex_none()
            .gap(px(tight(4.0)))
            .child(headline("Voice"))
            .child(microphone)
            .child(self.slide_row("Mic gain", Slider::Microphone, format!("{gain:.0} %"), cx))
            .child(
                self.meter(level, level, hue().slider, 12.0)
                    .rounded(px(tight(3.0))),
            )
            .child(self.switch_row("Lower sound while speaking", LOWER, cx))
            .child(
                self.option_row("Longest transmission", LONGEST, cx)
                    .border_b_0(),
            );
        let morse = card()
            .flex_none()
            .child(headline("Morse"))
            .child(self.named_field("Text", TEXT, "CQ CQ DE YOURCALL K", cx))
            .child(self.option_segments(SPEED, cx))
            .child(
                chip("morse", "", false)
                    .h(px(tight(44.0)))
                    .gap(px(tight(8.0)))
                    .child(icon("key", wide(20.0), hue().text))
                    .child("Send as Morse")
                    .on_click(Self::act(cx, Self::send_morse)),
            );
        let right = column()
            .id("transmit")
            .flex_none()
            .min_h_0()
            .gap(px(tight(10.0)))
            .overflow_y_scroll()
            .map(|d| match upright {
                // Beside each other, so that the button is always in sight.
                true => d.w_full().child(
                    row()
                        .flex_none()
                        .items_stretch()
                        .gap(px(tight(10.0)))
                        .child(voice.flex_1().min_w_0())
                        .child(morse.flex_1().min_w_0()),
                ),
                false => {
                    let parts = d.w(px(wide(420.0))).child(voice).child(morse);
                    parts.child(div().flex_1())
                }
            })
            .child(self.speak_button(if self.window.1 < 900.0 { 104.0 } else { 150.0 }, cx));
        let right = self.scrolls("transmit", right, cx);
        vec![head.into_any_element(), sides(upright, left, right)]
    }

    fn last_test_line(&self, cx: &mut Context<Self>) -> Div {
        let test = self.last_test();
        let about = match &test {
            Some((_, seconds, place)) => {
                format!(
                    "{seconds:.0} s on {} MHz, {}",
                    mhz(place.hz),
                    place.mode.label()
                )
            }
            None => "None yet. Speak one or send Morse code.".into(),
        };
        card().flex_none().py(px(tight(8.0))).child(
            row()
                // As high as the buttons, which come later.
                .min_h(px(tight(46.0)))
                .gap(px(tight(10.0)))
                .child(two_lines("Last test", about))
                .when(test.is_some(), |d| {
                    d.child(
                        pictured("play", "play", "Listen", false)
                            .on_click(Self::act(cx, Self::hear_test)),
                    )
                    .child(
                        round("folder", "folder", false)
                            .on_click(Self::act(cx, |s| s.open_recordings = true)),
                    )
                }),
        )
    }
}
