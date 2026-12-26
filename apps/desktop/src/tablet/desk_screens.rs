// SPDX-License-Identifier: MPL-2.0

//! Satellites, logbook, pictures and propagation as a computer shows them: one thing at a time, and the rest one click
//! away. What they are made of is the same as on an iPad.

use gpui::{Context, Div, div, prelude::*, px, relative, rgb};
use perfect_sdr_propagation::reports::{BANDS, Condition};

use super::desk::in_corner;
use super::satellites::{minute, wait};
use super::*;
use crate::orbit::{Pass, SATELLITES};
use crate::phone::log::joined;
use crate::propagation::steps;
use crate::windows::{Inside, Module};

/// Width of what is at the left of a map.
const LIST: f32 = 320.0;
/// Width of what is at the right of a picture or a list.
const SIDE: f32 = 372.0;

/// Where to look, in words.
fn toward(azimuth: f64) -> &'static str {
    const NAMES: [&str; 8] = [
        "north",
        "north-east",
        "east",
        "south-east",
        "south",
        "south-west",
        "west",
        "north-west",
    ];
    NAMES[(azimuth / 45.0).round() as usize % 8]
}

fn body() -> Div {
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .px(px(10.0))
        .pb(px(10.0))
        .gap(px(8.0))
}

impl Station {
    // Satellites

    pub(super) fn satellite_desk(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let listening = self.tablet.listening && self.has_receiver_here();
        let both = self.tablet.both;
        let open = self.tablet.sheet;
        let head = self.head(Some("Satellites"), cx);
        let head = match listening {
            true => {
                let left = self.time_left(self.pass_in_view(), now());
                head.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .mr(px(8.0))
                        .text_color(rgb(self.mark_color()))
                        .child(left),
                )
                .child(self.radio_button(cx))
                .child(div().flex_1())
                .child(self.audio_button(cx))
                .child(
                    pill("map too", "Show the map too", both)
                        .on_click(Self::act(cx, |s| s.tablet.both = !s.tablet.both)),
                )
                .child(
                    pill("back to the map", "Back to the passes", false)
                        .on_click(Self::act(cx, |s| s.tablet.listening = false)),
                )
            }
            false => {
                let hours = format!(
                    "Passes: {}, above {} {DOWN}",
                    self.option("Hours ahead"),
                    self.option("Lowest pass")
                );
                let map = format!("On the map {DOWN}");
                head.child(self.radio_button(cx))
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
                        pill("on map", map, open == Some(Sheet::OnMap)),
                        cx,
                    ))
            }
        };
        let list = match listening {
            true => self.or_away(
                Module::Frequencies,
                |s, cx| s.satellite_receiver(cx).into_any_element(),
                cx,
            ),
            false => self.pass_list(cx).size_full().into_any_element(),
        };
        let map = (!listening || both).then(|| match self.is_out(Module::Map) {
            true => self.away(vec![Module::Map], cx),
            false => {
                let corner = in_corner(self.out_button(Module::Map, cx));
                self.wide_map(listening, cx).children(corner)
            }
        });
        let signal = listening.then(|| div().flex().flex_1().min_h_0().child(self.panes(cx)));
        let body = body()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(LIST))
                    .min_h_0()
                    .child(list),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap(px(8.0))
                    .children(map.map(|m| m.flex_1().min_h_0()))
                    .children(signal),
            );
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// Where the satellite is, in the corner of the map.
    pub(super) fn short_card(
        &self,
        pass: Option<Pass>,
        moment: f64,
        cx: &mut Context<Self>,
    ) -> Div {
        let index = self.tracked;
        let view = self.sky.view(index, moment);
        let look = match (view, pass) {
            (Some(v), _) if v.elevation > 0.0 => {
                format!("Look {}, {:.0}° high", toward(v.azimuth), v.elevation)
            }
            (_, Some(p)) => {
                let side = self.sky.view(index, p.rise);
                let side = side.map_or(String::new(), |v| format!(" in the {}", toward(v.azimuth)));
                format!("Rises at {} UTC{side}", minute(p.rise))
            }
            _ => self.orbit_note(index),
        };
        let more = match (view, pass) {
            (Some(v), _) if v.elevation > 0.0 => format!("{:.0} km away", v.distance),
            (_, Some(p)) => format!("Up to {:.0}° high, {}", p.highest, wait(p.set - p.rise)),
            _ => String::new(),
        };
        let first = SATELLITES[index].channels.first();
        div()
            .id("satellite")
            .occlude()
            .absolute()
            .left(px(10.0))
            .bottom(px(10.0))
            .flex()
            .gap(px(14.0))
            .items_center()
            .p(px(12.0))
            .rounded(px(9.0))
            .bg(clear(hue().panel, 0xf0))
            .when(self.is_on("Sky plot"), |d| {
                d.child(
                    div()
                        .flex_none()
                        .size(px(128.0))
                        .child(self.sky_plot(pass, moment)),
                )
            })
            .child(
                column()
                    .gap(px(5.0))
                    .pr(px(8.0))
                    .child(
                        row()
                            .gap(px(4.0))
                            .child(headline(self.time_left(pass, moment)))
                            .children(self.info("Sky plot", cx)),
                    )
                    .child(look)
                    .child(dim(more))
                    .child(
                        row()
                            .pt(px(4.0))
                            .gap(px(7.0))
                            .children(first.map(|c| {
                                let label = format!("Listen on {:.3}", c.down);
                                self.listen_chip(c, "Listen", false, cx)
                                    .child(dim(label.trim_start_matches("Listen ").to_string()))
                                    .gap(px(5.0))
                            }))
                            .child(
                                chip("details", "Details", false)
                                    .h(px(33.0))
                                    .rounded(px(9.0))
                                    .on_click(Self::act(cx, |s| s.tablet.details = true)),
                            ),
                    ),
            )
            .map(|d| div().absolute().top_0().left_0().size_full().child(d))
    }

    /// The receiver while it follows a satellite, and what else can be heard from there.
    fn satellite_receiver(&self, cx: &mut Context<Self>) -> Div {
        let satellite = &SATELLITES[self.tracked];
        let current = satellite.channel_at(self.listened_mhz());
        let volume = self.receiver().map_or(0.0, |r| r.volume);
        let muted = self.receiver().is_some_and(|r| r.muted);
        let (time, pass) = (now(), self.pass_in_view());
        let view = self.sky.view(self.tracked, time);
        let up = view.filter(|v| v.elevation > 0.0);
        let channels = satellite.channels.iter().enumerate().map(|(i, c)| {
            let up = match c.up {
                "" | "None" | "\u{2013}" => String::new(),
                up => format!("Send on {up}"),
            };
            line()
                .id(("channel", i))
                .px(px(9.0))
                .cursor_pointer()
                .when(current == Some(i), |d| {
                    d.bg(rgb(hue().button)).rounded(px(7.0))
                })
                .child(match up.is_empty() {
                    true => div().flex_1().min_w_0().truncate().child(c.name),
                    false => two_lines(c.name, up),
                })
                .child(dim(format!("{:.4}", c.down)).flex_none())
                .on_click(Self::act(cx, move |s| {
                    if s.has_radio() {
                        s.listen_to_channel(&SATELLITES[s.tracked].channels[i])
                    }
                }))
        });
        let sending = self
            .send_frequency()
            .filter(|_| self.is_on("Follow send"))
            .map(|hz| {
                line().child(two_lines(
                    format!("Send on {:.4} MHz", hz / 1e6),
                    "With Doppler",
                ))
            });
        let list = column()
            .id("channels")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(channels)
            .children(sending);
        card()
            .size_full()
            .min_h_0()
            .gap(px(8.0))
            .child(
                row()
                    .child(headline(satellite.name).flex_1())
                    .children(self.out_button(Module::Frequencies, cx)),
            )
            .child(self.large_digits(LIST - 30.0, cx))
            .child(
                div()
                    .text_size(px(small()))
                    .text_color(rgb(self.mark_color()))
                    .child(self.doppler_words()),
            )
            .child(self.level_bar())
            .child(
                row()
                    .gap(px(10.0))
                    .child(
                        round("mute", if muted { "mute" } else { "sound" }, muted)
                            .on_click(Self::act(cx, Self::toggle_mute)),
                    )
                    .child(
                        self.slide_row("", Slider::Volume, format!("{volume:.0} %"), cx)
                            .flex_1()
                            .min_w_0(),
                    ),
            )
            .child(self.switch_row("Follow the Doppler shift", "Doppler", cx))
            .child(above("What to listen to"))
            .child(self.scrolls("channels", list, cx))
            .when(self.is_on("Sky plot"), |d| {
                d.child(
                    row()
                        .flex_none()
                        .gap(px(14.0))
                        .child(
                            div()
                                .flex_none()
                                .size(px(128.0))
                                .child(self.sky_plot(pass, time)),
                        )
                        .children(up.map(|v| {
                            column()
                                .child(
                                    bold(format!("Look {}", toward(v.azimuth)))
                                        .text_color(rgb(hue().text_strong)),
                                )
                                .child(format!("{:.0}° high", v.elevation))
                                .child(dim(format!("{:.0} km away", v.distance)))
                        })),
                )
            })
    }

    // Logbook

    pub(super) fn log_desk_head(&self, cx: &mut Context<Self>) -> Div {
        let chosen = ["Band", "Contact mode", "Card state"].map(|key| self.option(key));
        let chosen: Vec<_> = chosen.into_iter().filter(|o| *o != "All").collect();
        let filter = match chosen.is_empty() {
            true => format!("Filter {DOWN}"),
            false => format!("Filter: {} {DOWN}", chosen.join(", ")),
        };
        let sheet = self.tablet.sheet;
        let lit = sheet == Some(Sheet::Filter) || !chosen.is_empty();
        self.head(Some("Logbook"), cx)
            .child(self.log_search(true, cx).w(px(240.0)))
            .child(self.sheet_button("filter", Sheet::Filter, pill("filter", filter, lit), cx))
            .child(div().flex_1())
            .child(self.sheet_button(
                "log more",
                Sheet::LogMore,
                pill(
                    "log more",
                    format!("More {DOWN}"),
                    sheet == Some(Sheet::LogMore),
                ),
                cx,
            ))
            .child(
                pictured("new", "plus", "New contact", true)
                    .on_click(Self::act(cx, Self::start_contact)),
            )
    }

    /// The chosen contact: who, the card, and the place on the map.
    pub(super) fn contact_desk(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let frame = column().flex_none().min_h_0().gap(px(8.0)).w(px(SIDE));
        let Some(c) = self.contacts.get(self.contact).cloned() else {
            return frame
                .child(
                    card()
                        .flex_1()
                        .child(dim("The chosen contact is shown here.")),
                )
                .into_any_element();
        };
        let who = joined([c.name.clone(), c.grid.clone(), self.how_far(&c.grid)]);
        let place = match c.satellite.as_str() {
            "" => format!("{} MHz {}", c.mhz, c.mode),
            satellite => format!("{} MHz {} by {satellite}", c.mhz, c.mode),
        };
        let reports = joined([
            match c.sent.as_str() {
                "" => String::new(),
                sent => format!("Sent {sent}"),
            },
            match c.received.as_str() {
                "" => String::new(),
                received => format!("received {received}"),
            },
            c.comment.clone(),
        ]);
        let details = column()
            .flex_none()
            .children((!who.is_empty()).then(|| div().child(who)))
            .child(dim(place))
            .children((!reports.is_empty()).then(|| dim(reports)));
        let out = self.is_out(Module::Card);
        let inside = Inside {
            module: Module::Card,
            bare: true,
        };
        // The card is drawn 12 pixels away from each side.
        let width = SIDE - 22.0 + 24.0;
        let picture =
            (!out).then(|| self.within_area(inside, (width, width * 2.0), |s| s.card_picture(&c)));
        let picture =
            match picture {
                Some(picture) => div().relative().flex_none().child(picture).child(corners(
                    7.0,
                    hue().panel,
                    None,
                )),
                None => self.away(vec![Module::Card], cx).flex_none().h(px(90.0)),
            };
        let buttons = [
            chip("save card", "", false)
                .gap(px(7.0))
                .child(icon("save", 16.0, hue().text))
                .child("Save as picture")
                .on_click(Self::act(cx, Self::save_selected_card)),
            chip("print card", "", false)
                .gap(px(7.0))
                .child(icon("print", 16.0, hue().text))
                .child("Print")
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.print_selected_card(cx);
                    cx.notify();
                })),
        ];
        let (sent, received) = (c.card_sent, c.card == "Received");
        let content = (self.tablet.line == Some("Card")).then(|| {
            let (id, same) = (c.id.clone(), c.id.clone());
            let designs = crate::panels::choices("Card design").iter().copied();
            let designs = Self::segments(
                "designs",
                designs.enumerate(),
                Some(self.choice("Card design")),
                cx,
                |s, i| s.set_choice("Card design", i),
            );
            column().gap(px(8.0)).child(designs).child(
                row()
                    .gap(px(10.0))
                    .child(self.label("Sent", "Card actions", cx))
                    .child(checkbox("sent", sent).on_click(Self::act(cx, move |s| {
                        s.alter(&id, |c, today| c.set_card_sent(!sent, today))
                    })))
                    .child(div().pl(px(14.0)).child("Received"))
                    .child(
                        checkbox("received", received).on_click(Self::act(cx, move |s| {
                            s.alter(&same, |c, today| c.set_card_received(!received, today))
                        })),
                    ),
            )
        });
        let state = match (sent, received) {
            (_, true) => "Received",
            (true, _) => "Sent",
            _ => "Not sent",
        };
        let card_line = self.value_line("Card", "Card design", state, content, cx);
        let card = card()
            .id("card")
            .flex_none()
            .p(px(0.0))
            .gap(px(0.0))
            .child(
                column()
                    .p(px(11.0))
                    .gap(px(8.0))
                    .child(
                        row()
                            .flex_none()
                            .gap(px(6.0))
                            .child(headline(c.call.clone()).flex_1())
                            .child(chip("change", "Change", false).on_click(Self::act(cx, |s| {
                                s.change_contact();
                                s.tablet.writing = true;
                            })))
                            .children(self.out_button(Module::Card, cx)),
                    )
                    .child(details)
                    .child(picture)
                    .child(columns(2, buttons)),
            )
            .child(card_line);
        let map = match self.is_out(Module::ContactMap) {
            true => self.away(vec![Module::ContactMap], cx),
            false => {
                let map = self.contact_globe(cx).0;
                let corner = in_corner(self.out_button(Module::ContactMap, cx));
                column()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .child(map)
                    .child(rounded_off(tight(14.0), None))
                    .child(
                        chip("open map", "Larger map", false)
                            .absolute()
                            .left(px(8.0))
                            .bottom(px(8.0))
                            .bg(clear(hue().panel, 0xe6))
                            .on_click(Self::act(cx, |s| {
                                s.tablet.contact_map = true;
                                s.editing = None;
                            })),
                    )
                    .children(corner)
            }
        };
        frame.child(card).child(map).into_any_element()
    }

    // Pictures

    pub(super) fn sstv_desk(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.shown_picture();
        let saved = self.is_picture_saved();
        let color = self.current().map_or(hue().text, Radio::color);
        let head = self
            .head(Some("SSTV"), cx)
            .child(self.radio_button(cx))
            .child(div().flex_1())
            .child(
                pill("add", "Add to logbook", false).on_click(Self::act(cx, Self::start_contact)),
            )
            .child(
                pictured(
                    "save",
                    "save",
                    if saved { "Saved" } else { "Save picture" },
                    !saved,
                )
                .on_click(Self::act(cx, move |s| {
                    if !saved {
                        s.save_this_picture();
                    }
                })),
            );
        let progress = shown.progress;
        let picture = match self.is_out(Module::Picture) {
            true => self.away(vec![Module::Picture], cx),
            false => {
                let corner = in_corner(self.out_button(Module::Picture, cx));
                column()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(rgb(hue().well))
                    .child(div().flex_1().min_h_0().p(px(6.0)).child(shown.picture))
                    .child(
                        div()
                            .flex_none()
                            .h(px(4.0))
                            .child(div().h_full().w(relative(progress)).bg(rgb(color))),
                    )
                    .child(rounded_off(tight(14.0), None))
                    .children(corner)
            }
        };
        let words = row()
            .flex_none()
            .h(px(30.0))
            .px(px(4.0))
            .gap(px(12.0))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(bold(shown.title).text_color(rgb(hue().text_strong)))
            .child(dim(shown.lines))
            .child(div().flex_1())
            .child(dim(shown.note).min_w_0().truncate());
        let side = self.picture_desk(cx);
        let body = body()
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap(px(4.0))
                    .child(picture)
                    .child(words),
            )
            .child(side);
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn picture_desk(&self, cx: &mut Context<Self>) -> Div {
        let open = self.tablet.line;
        let volume = self.receiver().map_or(0.0, |r| r.volume);
        let place = self.receiver().map_or("No receiver".into(), |r| {
            format!("{:.4} MHz", r.frequency / 1e6)
        });
        let mode = self.receiver().map_or("", |r| r.mode.label());
        let picture_mode = crate::panels::choices("Picture mode")
            .get(self.choice("Picture mode"))
            .copied()
            .unwrap_or_default();
        let frequency = (open == Some("Frequency")).then(|| {
            column()
                .gap(px(8.0))
                .when(self.has_receiver_here(), |d| {
                    d.child(self.large_digits(290.0, cx))
                })
                .child(self.picture_places(cx))
        });
        let picture_modes = (open == Some("Picture mode")).then(|| self.picture_modes(cx));
        let modes = (open == Some("Receiver mode"))
            .then(|| row().child(self.mode_segments(cx).flex_1().min_w_0()));
        let controls = card()
            .flex_none()
            .p(px(0.0))
            .gap(px(0.0))
            .child(
                self.slide_row("Volume", Slider::Volume, format!("{volume:.0} %"), cx)
                    .px(px(12.0)),
            )
            .child(self.value_line("Frequency", "Frequency", place, frequency, cx))
            .child(self.value_line(
                "Picture mode",
                "Picture mode",
                picture_mode,
                picture_modes,
                cx,
            ))
            .child(self.value_line("Receiver mode", "Mode", mode, modes, cx));
        let mut pictures = self.picture_tiles(cx);
        let count = pictures.len();
        let all = open == Some("Saved pictures");
        if !all {
            pictures.truncate(3);
        }
        let grid = columns(3, pictures);
        let saved = card()
            .flex_none()
            .child(
                row()
                    .gap(px(8.0))
                    .child(
                        self.label("Saved pictures", "Saved pictures", cx)
                            .flex_1()
                            .font_weight(BOLD)
                            .text_color(rgb(hue().text_strong)),
                    )
                    .when(count > 3, |d| {
                        let label = match all {
                            true => "Show fewer".to_string(),
                            false => format!("Show all {count}"),
                        };
                        d.child(chip("all pictures", label, false).on_click(Self::act(
                            cx,
                            move |s| {
                                s.tablet.line = (!all).then_some("Saved pictures");
                            },
                        )))
                    })
                    .child(
                        chip("folder", "Open folder", false)
                            .on_click(Self::act(cx, |s| s.open_recordings = true)),
                    ),
            )
            .child(match count {
                0 => dim("Pictures you save are shown here."),
                _ => {
                    let list = div()
                        .id("saved pictures")
                        .max_h(px(300.0))
                        .overflow_y_scroll()
                        .child(grid);
                    div().child(list)
                }
            });
        column()
            .flex_none()
            .w(px(SIDE))
            .min_h_0()
            .gap(px(8.0))
            .child(div().flex().flex_1().min_h(px(200.0)).child(self.panes(cx)))
            .child(controls)
            .child(saved)
    }

    // Conditions

    pub(super) fn propagation_desk(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = self.tablet.sheet;
        let list = |key: &'static str, name: &str, sheet: Sheet, cx: &mut Context<Self>| {
            let button = pill(key, format!("{name} {DOWN}"), open == Some(sheet));
            self.sheet_button(key, sheet, button, cx)
        };
        let head = self
            .head(Some("Propagation"), cx)
            .child(div().flex_1())
            .child(
                pill("load", "Load again", false).on_click(Self::act(cx, Self::update_propagation)),
            )
            .child(list(
                "propagation map",
                "On the map",
                Sheet::PropagationMap,
                cx,
            ))
            .child(list("web pages", "Web pages", Sheet::WebPages, cx));
        let map = match self.is_out(Module::PropagationMap) {
            true => self.away(vec![Module::PropagationMap], cx),
            false => {
                let corner = in_corner(self.out_button(Module::PropagationMap, cx));
                self.conditions_map(cx).children(corner)
            }
        };
        let body = body().child(self.conditions_card(cx)).child(map);
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The result first, then each band, then what it comes from.
    fn conditions_card(&self, cx: &mut Context<Self>) -> Div {
        let time = now();
        let (title, text) = self.conditions(time);
        let home = self.sky.home().is_some();
        let flux = match self.propagation.sun_now(time).0 {
            Some(flux) if home => format!("{text} Solar flux {flux:.0}."),
            _ => text,
        };
        let openings = self.propagation.openings(time);
        let chosen = self.map_band();
        let bands = BANDS.iter().enumerate().map(|(i, band)| {
            let condition = openings.map(|o| o.bands[i].condition());
            line()
                .id(band.name)
                .min_h(px(33.0))
                .py(px(0.0))
                .mx(px(5.0))
                .px(px(7.0))
                .whitespace_nowrap()
                .cursor_pointer()
                .when(i == chosen, |d| d.bg(rgb(hue().button)).rounded(px(7.0)))
                .child(
                    bold(band.name)
                        .flex_none()
                        .w(px(46.0))
                        .text_color(rgb(hue().text_strong)),
                )
                .child(steps(condition.unwrap_or(Condition::Closed)))
                .child(div().flex_1())
                .child(condition.map_or("Unknown", Condition::label))
                .on_click(Self::act(cx, move |s| {
                    s.set_option("Map band", BANDS[i].name)
                }))
        });
        let bands: Vec<_> = bands.collect();
        let open = self.tablet.line;
        let part = |name: &'static str, module, content: fn(&Self, &mut Context<Self>) -> Div| {
            (name, module, content)
        };
        let parts = [
            part("Beacons", Module::Beacons, |s, cx| {
                column().children(s.beacon_rows(cx))
            }),
            part("Broadcast bands", Module::Broadcast, |s, _| {
                column().children(s.broadcast_rows())
            }),
            part("Sun and magnetic field", Module::Magnetic, |s, _| {
                column()
                    .gap(px(8.0))
                    .child(s.magnetic_words())
                    .child(div().h(px(130.0)).child(s.magnetic_chart()))
            }),
        ];
        let parts: Vec<_> = parts
            .into_iter()
            .map(|(name, module, content)| {
                let help = match module {
                    Module::Beacons => "Beacons",
                    Module::Broadcast => "Shortwave broadcast",
                    _ => "Magnetic field",
                };
                let content = (open == Some(name)).then(|| {
                    if self.is_out(module) {
                        return self.away(vec![module], cx).h(px(90.0));
                    }
                    let out = self.out_button(module, cx);
                    let out = out.map(|b| row().justify_end().child(b));
                    column().gap(px(4.0)).children(out).child(content(self, cx))
                });
                self.value_line(name, help, "", content, cx)
            })
            .collect();
        let list = column()
            .id("conditions")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(bands)
            .child(div().flex_1().min_h(px(8.0)))
            .children(parts);
        card()
            .flex_none()
            .w(px(LIST))
            .min_h_0()
            .p(px(0.0))
            .gap(px(4.0))
            .child(
                column()
                    .flex_none()
                    .p(px(12.0))
                    .gap(px(4.0))
                    .child(headline(title))
                    .child(dim(flux))
                    .when(!home, |d| {
                        d.child(
                            row().pt(px(4.0)).child(
                                chip("my location", "My location", false)
                                    .on_click(Self::act(cx, |s| s.open_settings("Station"))),
                            ),
                        )
                    }),
            )
            .child(self.scrolls("conditions", list, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_where_to_look() {
        for (azimuth, side) in [(0.0, "north"), (134.0, "south-east"), (359.0, "north")] {
            assert_eq!(toward(azimuth), side);
        }
    }
}
