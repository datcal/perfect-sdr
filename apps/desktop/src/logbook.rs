// SPDX-License-Identifier: MPL-2.0

//! The Logbook screen: new contact, list, card and map. What is done with the contacts is in
//! `records.rs`.

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px, rgb, uniform_list};

use perfect_sdr_orbit::Location;

use crate::borders::{Border, Part};
use crate::card;
use crate::draw::{bend, drawing, section};
use crate::orbit;
use crate::records::Contact;
use crate::screen::mhz;
use crate::station::*;
use crate::sync;
use crate::theme::*;
use crate::windows::Module;

/// Distance from the station in km.
fn distance(grid: &str, home: Location) -> Option<f64> {
    let a = Location::from_grid(grid)?;
    let (from, to) = (a.latitude.to_radians(), home.latitude.to_radians());
    let turn = (a.longitude - home.longitude).to_radians();
    Some(
        6371.0
            * (from.sin() * to.sin() + from.cos() * to.cos() * turn.cos())
                .min(1.0)
                .acos(),
    )
}

fn cell(text: &str) -> Div {
    div().child(SharedString::from(text.to_string()))
}

/// One line of the list, the headline too.
fn contact_line(cells: [Div; 13]) -> Div {
    // Date, time, call, name, band, frequency, mode, sent, received, grid, distance, satellite, card.
    const WIDTHS: [f32; 13] = [
        92.0, 52.0, 98.0, 74.0, 60.0, 92.0, 60.0, 50.0, 80.0, 70.0, 56.0, 84.0, 90.0,
    ];
    // What tells contacts apart. The card of the contact has the rest.
    const ON_PHONE: [f32; 13] = [
        92.0, 0.0, 98.0, 0.0, 60.0, 0.0, 50.0, 0.0, 0.0, 0.0, 0.0, 0.0, 84.0,
    ];
    let cells = cells
        .into_iter()
        .zip(either(ON_PHONE, WIDTHS))
        .filter(|(_, width)| *width > 0.0)
        .map(|(cell, width)| cell.w(px(width)).min_w(px(width * 0.6)).overflow_hidden());
    row()
        .w_full()
        .flex_none()
        .h(px(tap(28.0)))
        .pl(px(6.0))
        .whitespace_nowrap()
        .children(cells)
}

impl Station {
    /// A text field; the station receives the keys while it is chosen.
    pub fn field(
        &self,
        name: &'static str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let editing = self.editing == Some(name);
        let text = match name {
            _ if sync::SECRETS.contains(&name) => "•".repeat(self.text(name).chars().count()),
            _ => self.text(name).to_string(),
        };
        let blank = text.is_empty() && !editing;
        // The caret blinks twice in a bit more than two seconds.
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
        row()
            .id(name)
            .w_full()
            .h(px(tap(27.0)))
            .px(px(8.0))
            .rounded(px(theme().radius))
            .border_1()
            .border_color(rgb(if editing {
                hue().text_strong
            } else {
                hue().input_line
            }))
            .bg(rgb(hue().input))
            .cursor(gpui::CursorStyle::IBeam)
            .relative()
            // Outside of what is cut off at the edges, so that it finds what the list around the field shows.
            .children(editing.then(|| self.typed_place(name)))
            .child(
                row()
                    .size_full()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(if blank { dim(empty) } else { div().child(text) })
                    .child(
                        div()
                            .flex_none()
                            .w(px(1.0))
                            .h(px(15.0))
                            .when(caret, |d| d.bg(rgb(hue().text_strong))),
                    ),
            )
            .on_click(Self::act(cx, move |s| s.edit(name)))
    }

    /// Positions of the contacts that the ribbon and the search let through.
    pub fn contacts_shown(&self) -> Vec<usize> {
        let (band, mode, card) = (
            self.option("Band"),
            self.option("Contact mode"),
            self.option("Card state"),
        );
        let call = self.text("Call");
        // While a contact is changed the list stays as it was.
        let find = if call.is_empty() || self.changing.is_some() {
            self.text("Search")
        } else {
            call
        }
        .trim()
        .to_uppercase();
        let fits = |c: &Contact| {
            let same_mode = match mode {
                "All" => true,
                "SSB" => c.ssb,
                _ => c.mode == mode,
            };
            let same_band = match band {
                "All" => true,
                "HF" => c.shortwave,
                "Other" => !c.shortwave && !matches!(c.band.as_str(), "2 m" | "70 cm"),
                _ => c.band == band,
            };
            same_mode && same_band && (card == "All" || c.card == card) && c.words.contains(&find)
        };
        self.contacts
            .iter()
            .enumerate()
            .filter(|(_, c)| fits(c))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn logbook(&self, cx: &mut Context<Self>) -> Div {
        let here = |name, module| self.is_on(name) && !self.is_out(module);
        let (card, map) = (
            here("Card", Module::Card),
            here("Contact map", Module::ContactMap),
        );
        column()
            .flex_1()
            .min_w_0()
            .gap(px(3.0))
            .child(self.new_contact(cx))
            .child(
                row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(self.contact_list(cx))
                    .when(card || map, |d| {
                        d.child(self.border(Border::Part(Part::Card), cx)).child(
                            column()
                                .flex_none()
                                .w(px(self.extent(Part::Card)))
                                .min_h_0()
                                .when(card, |d| d.child(self.contact_card(cx)))
                                .when(card && map, |d| {
                                    d.child(self.border(Border::Part(Part::ContactMap), cx))
                                })
                                .when(map, |d| {
                                    let map = self.contact_map(cx);
                                    d.child(if card {
                                        map.flex_none().h(px(self.extent(Part::ContactMap)))
                                    } else {
                                        map.flex_1()
                                    })
                                }),
                        )
                    }),
            )
    }

    pub fn new_contact(&self, cx: &mut Context<Self>) -> Div {
        let changing = self.changing.is_some();
        let radio = self.receiver().map_or("No receiver".into(), |r| {
            format!(
                "{}, {}, {}",
                mhz(r.frequency),
                r.mode.label(),
                band(r.frequency)
            )
        });
        let mut field = |label: &'static str, name: &'static str| {
            column()
                .child(dim(label).line_height(px(19.0)))
                .child(self.field(name, "", cx))
        };
        let fields = [
            field("Callsign", "Call").w(px(either(190.0, 150.0))),
            field("Sent", "Sent").w(px(either(76.0, 56.0))),
            field("Received", "Received").w(px(either(76.0, 70.0))),
            field("Name", "Name").w(px(140.0)),
            field("Grid", "Grid").w(px(84.0)),
            field("Satellite", "Satellite").w(px(84.0)),
            field("Comment", "Comment")
                .flex_1()
                .min_w(px(either(200.0, 60.0))),
        ];
        // A new contact takes these from the clock and, if there is one, from the radio.
        let details = changing.then(|| {
            [
                field("Date", "Date").w(px(92.0)),
                field("UTC", "UTC").w(px(either(76.0, 56.0))),
            ]
        });
        let by_hand = changing || !self.has_receiver_here();
        let tuned = by_hand.then(|| {
            [
                field("MHz", "MHz").w(px(92.0)),
                field("Mode", "Mode").w(px(either(76.0, 56.0))),
            ]
        });
        row()
            .flex_none()
            .items_end()
            .when(phone(), |d| d.flex_wrap())
            .gap(px(10.0))
            .px(px(12.0))
            .pt(px(8.0))
            .pb(px(10.0))
            .bg(rgb(hue().panel))
            .children(fields)
            .children(details.into_iter().flatten())
            .children(tuned.into_iter().flatten())
            .when(!by_hand, |d| {
                d.child(
                    column()
                        .flex_none()
                        .w(px(either(250.0, 170.0)))
                        .whitespace_nowrap()
                        .child(dim("From radio").line_height(px(19.0)))
                        .child(row().h(px(tap(27.0))).child(radio)),
                )
            })
            .child(
                button("log", if changing { "Save" } else { "Log contact" }, true)
                    .flex_none()
                    .w(px(if changing { 60.0 } else { 104.0 }))
                    .on_click(Self::act(cx, Self::log_contact)),
            )
            .when(changing, |d| {
                d.child(
                    button("cancel", "Cancel", false)
                        .flex_none()
                        .on_click(Self::act(cx, Self::clear_form)),
                )
            })
            .children(self.info("New contact", cx))
    }

    pub fn contact_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let shown = self.contacts_shown();
        let call = self.text("Call");
        let before = self
            .contacts
            .iter()
            .filter(|c| c.call.starts_with(call))
            .count();
        let note = match (self.records.problem(), before) {
            _ if self.changing.is_some() => "Changing a contact".to_string(),
            (Some(problem), _) if call.is_empty() => problem,
            _ if call.is_empty() => String::new(),
            (_, 0) => "New callsign".into(),
            (_, n) => format!("Worked before: {n}"),
        };
        let head = [
            "Date",
            "UTC",
            "Call",
            "Name",
            "Band",
            "MHz",
            "Mode",
            "Sent",
            "Received",
            "Grid",
            "km",
            "Satellite",
            "Card",
        ];
        let count = shown.len();
        let empty = match (self.contacts.len(), count) {
            (0, _) => Some(
                "No contacts yet. Type a callsign above, or import an ADIF file from another logbook.",
            ),
            (_, 0) => Some("No contact fits the search and the ribbon."),
            _ => None,
        };
        // Only the rows that can be seen are made, because a logbook can have many thousands.
        let rows = uniform_list(
            "contacts",
            count,
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    let shown = shown.get(range).unwrap_or_default();
                    shown.iter().map(|i| this.contact_row(*i, cx)).collect()
                },
            ),
        );
        column()
            .id("contact list")
            .flex_1()
            .min_w_0()
            .bg(rgb(hue().panel))
            .child(
                row()
                    .flex_none()
                    .gap(px(12.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .child(
                        div()
                            .w(px(either(190.0, 230.0)))
                            .flex_none()
                            .child(self.field("Search", "Search call, name, grid", cx)),
                    )
                    .child(
                        self.label(note, "Contact list", cx)
                            .text_color(rgb(hue().text_soft)),
                    )
                    .child(div().flex_1())
                    .child(dim(format!(
                        "{} of {} contacts",
                        count,
                        self.contacts.len()
                    ))),
            )
            .child(
                column()
                    .flex_1()
                    .min_h_0()
                    .px(px(12.0))
                    .child(contact_line(head.map(cell)).text_color(rgb(hue().text_dim)))
                    .children(empty.map(|text| dim(text).px(px(6.0)).py(px(10.0))))
                    .child(rows.flex_1().min_h_0()),
            )
    }

    fn contact_row(&self, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(c) = self.contacts.get(i) else {
            return div().id(("contact", i));
        };
        let far = self.sky.home().and_then(|home| distance(&c.grid, home));
        let km = far.map_or(String::new(), |d| format!("{d:.0}"));
        contact_line([
            cell(&c.date).text_color(rgb(hue().text_soft)),
            cell(&c.time),
            cell(&c.call).font_weight(BOLD),
            cell(&c.name),
            cell(&c.band),
            cell(&c.mhz),
            cell(&c.mode),
            cell(&c.sent),
            cell(&c.received),
            cell(&c.grid),
            cell(&km),
            cell(&c.satellite),
            cell(c.card).text_color(rgb(if c.card == "Make card" {
                hue().text_strong
            } else {
                hue().text_dim
            })),
        ])
        .id(("contact", i))
        .border_t_1()
        .border_color(rgb(hue().line))
        .cursor_pointer()
        .when(i == self.contact, |d| d.bg(rgb(hue().row_selected)))
        .on_click(Self::act(cx, move |s| {
            s.contact = i;
            s.show_card();
        }))
    }

    pub fn contact_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let empty = Contact::default();
        let index = self.contact;
        let c = self.contacts.get(index).unwrap_or(&empty);
        let via = if c.satellite.is_empty() {
            String::new()
        } else {
            format!("via {}", c.satellite)
        };
        let who: Vec<&str> = [c.name.as_str(), &c.grid, &via]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect();
        let (sent, received) = (c.card_sent, c.card == "Received");
        let (id, same) = (c.id.clone(), c.id.clone());
        self.scrolls(
            "card",
            column()
                .id("card")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .bg(rgb(hue().panel))
                .px(px(12.0))
                .py(px(10.0))
                .gap(px(8.0))
                .child(
                    row()
                        .flex_none()
                        .justify_between()
                        .child(
                            self.title(c.call.clone(), "Selected contact", cx)
                                .text_size(px(17.0))
                                .line_height(px(20.0)),
                        )
                        .gap(px(8.0))
                        .child(div().flex_1())
                        .child(div().text_color(rgb(hue().text_soft)).child(who.join(", ")))
                        .children(self.out_button(Module::Card, cx)),
                )
                .child(self.card_picture(c))
                .child(
                    self.title("Card design", "Card design", cx)
                        .flex_none()
                        .h(px(24.0)),
                )
                .child(self.choose("Card design", cx))
                .child(
                    row()
                        .flex_none()
                        .gap(px(5.0))
                        .child(
                            button("save", "Save as picture", false)
                                .on_click(Self::act(cx, Self::save_selected_card)),
                        )
                        .child(
                            button(
                                "sent",
                                if sent {
                                    "Marked as sent"
                                } else {
                                    "Mark as sent"
                                },
                                sent,
                            )
                            .on_click(Self::act(cx, move |s| {
                                s.alter(&id, |c, today| c.set_card_sent(!sent, today))
                            })),
                        )
                        .child(
                            button("received", "Card received", received).on_click(Self::act(
                                cx,
                                move |s| {
                                    s.alter(&same, |c, today| c.set_card_received(!received, today))
                                },
                            )),
                        )
                        .children(self.info("Card actions", cx)),
                ),
            cx,
        )
    }

    fn card_picture(&self, c: &Contact) -> Div {
        let design = self.choice("Card design");
        let card::Colors {
            back,
            ink,
            sub,
            foot,
        } = card::colors(design);
        let width = self.extent(Part::Card) - 24.0;
        let scale = width / card::SIZE.0;
        let at = |x: f32, y: f32| {
            div()
                .absolute()
                .left(px(x * scale))
                .top(px(y * scale))
                .whitespace_nowrap()
        };
        let own = Some(self.text("Callsign"))
            .filter(|c| !c.is_empty())
            .unwrap_or("YOURCALL")
            .to_string();
        let height = card::call_size(&own);
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px((270.0 * scale).round()))
            .overflow_hidden()
            .bg(rgb(back))
            .child(drawing(420.0, move |b| {
                if design == 0 {
                    for (x, color) in card::columns() {
                        b.rect(x, 0.0, 7.2, card::TOP, rgb(color));
                    }
                }
                if design == 1 {
                    for i in 0..8 {
                        b.circle(
                            (330.0, 186.0),
                            60.0 + i as f32 * 48.0,
                            Some(1.0),
                            rgb(0x6a6a6a),
                        );
                    }
                    b.shape(
                        &bend((170.0, 186.0), (250.0, 20.0), (420.0, 60.0)),
                        Some(2.0),
                        rgb(0xffffff),
                    );
                }
                b.rect(0.0, 186.0, 420.0, 84.0, rgb(foot));
            }))
            .child(
                at(24.0, 44.0)
                    .text_size(px(height * scale))
                    .line_height(px(66.0 * scale))
                    .font_weight(BOLD)
                    .text_color(rgb(ink))
                    .child(own),
            )
            .child(
                at(26.0, 109.0)
                    .text_size(px(15.0 * scale))
                    .text_color(rgb(sub))
                    .child(format!("confirms the contact with {}", c.call)),
            )
            .children((!c.satellite.is_empty()).then(|| {
                at(26.0, 129.0)
                    .text_size(px(15.0 * scale))
                    .text_color(rgb(sub))
                    .child(format!("via {}", c.satellite))
            }))
            .children(card::facts(c).map(|(name, value, x)| {
                at(x, 198.0)
                    .child(
                        div()
                            .text_size(px(13.0 * scale))
                            .line_height(px(20.0 * scale))
                            .text_color(rgb(0x5a5a5a))
                            .child(name),
                    )
                    .child(
                        div()
                            .mt(px(3.0))
                            .text_size(px(17.0 * scale))
                            .line_height(px(20.0 * scale))
                            .font_weight(MEDIUM)
                            .text_color(rgb(0x111111))
                            .child(value.to_string()),
                    )
            }))
    }

    pub fn contact_map(&self, cx: &mut Context<Self>) -> Div {
        let selected = self
            .contacts
            .get(self.contact)
            .map_or("", |c| c.grid.as_str());
        let home = self.sky.home();
        let far = match home.map(|home| distance(selected, home)) {
            Some(Some(km)) => format!("{selected}, {km:.0} km"),
            None if !selected.is_empty() => selected.to_string(),
            _ => "No grid".into(),
        };
        let spot = |place: Location| orbit::spot(place.latitude, place.longitude);
        let grid = |grid: &str| Location::from_grid(grid).map(spot);
        // One point for each large square, or a long logbook would draw thousands of lines.
        let square = |c: &Contact| c.grid.get(..4).map(String::from);
        let mut grids: Vec<String> = self.contacts.iter().filter_map(square).collect();
        grids.sort_unstable();
        grids.dedup();
        let points: Vec<_> = grids
            .iter()
            .filter(|g| !selected.starts_with(g.as_str()))
            .filter_map(|g| grid(g))
            .collect();
        let chosen = grid(selected);
        let home = home.map(spot);
        let map = section((163.0, 21.5, 60.0, 33.0), false, move |b| {
            b.land(theme().land, Some(hue().mark));
            let dot = |pixels: f32, b: &crate::draw::Brush| pixels / b.scale;
            for (home, p) in home.iter().flat_map(|h| points.iter().map(move |p| (h, p))) {
                b.shape(&[*home, *p], Some(0.8), rgb(hue().mark));
            }
            for p in &points {
                b.circle(*p, dot(2.8, b), None, rgb(hue().text_dim));
            }
            if let Some(p) = chosen {
                if let Some(home) = home {
                    b.shape(&[home, p], Some(2.0), rgb(hue().text_strong));
                }
                b.circle(p, dot(5.0, b), None, rgb(hue().text_strong));
            }
            if let Some(home) = home {
                b.circle(home, dot(3.7, b), None, rgb(hue().text_strong));
            }
        });
        column()
            .bg(rgb(hue().panel))
            .child(
                row()
                    .flex_none()
                    .h(px(26.0))
                    .px(px(12.0))
                    .gap(px(8.0))
                    .bg(rgb(hue().header))
                    .child(self.title("Map", "Contact map", cx))
                    .child(div().flex_1())
                    .child(div().text_color(rgb(hue().text_soft)).child(far))
                    .children(self.out_button(Module::ContactMap, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(rgb(theme().sea))
                    .child(map),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_the_way_to_a_grid() {
        let home = Location::from_grid("JO40").unwrap();
        for (grid, km) in [("JO40", 0.0), ("JO31", 179.0), ("KN41", 1832.0)] {
            assert_eq!(distance(grid, home).map(f64::round), Some(km));
        }
        assert_eq!(distance("", home), None);
    }
}
