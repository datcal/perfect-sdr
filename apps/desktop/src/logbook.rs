// SPDX-License-Identifier: MPL-2.0

//! The Logbook screen: new contact, list, card and map. What is done with the contacts is in
//! `records.rs`.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};

use perfect_sdr_orbit::Location;

use crate::cards::DESIGN;
use crate::draw::section;
use crate::orbit;
use crate::own::made_as;
use crate::records::{Contact, PILE};
use crate::station::*;
use crate::sync;
use crate::theme::*;
use crate::windows::Module;

/// Distance from the station in km.
pub fn distance(grid: &str, home: Location) -> Option<f64> {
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
        let own = self.only_logged_as();
        let first = self.first_callsign();
        // The screen for the cards has a choice of its own and no fields for a new contact.
        let cards = self.screen == Screen::Cards;
        let (band, mode, card) = match (cards, self.option(PILE)) {
            (false, _) => (band, mode, card),
            (_, "To make") => ("All", "All", "Make card"),
            (_, pile) => ("All", "All", pile),
        };
        let call = if cards { "" } else { self.text("Call") };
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
            let same_own = own.is_none_or(|own| made_as(c, &first) == own);
            same_own
                && same_mode
                && same_band
                && (card == "All" || c.card == card)
                && c.words.contains(&find)
        };
        self.contacts
            .iter()
            .enumerate()
            .filter(|(_, c)| fits(c))
            .map(|(i, _)| i)
            .collect()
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
                .child(self.design_buttons(cx))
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

    /// All designs, and the way to the editor.
    fn design_buttons(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.card_design();
        let names = Self::entries(DESIGN).into_iter().map(|name| {
            button(name, name, name == chosen.name)
                .on_click(Self::act(cx, move |s| s.choose_card(name)))
        });
        let mut buttons: Vec<_> = names.collect();
        buttons.push(
            button("edit card", "Edit", false).on_click(Self::act(cx, Self::open_card_editor)),
        );
        row().flex_none().flex_wrap().gap(px(5.0)).children(buttons)
    }

    pub fn contact_map(&self, cx: &mut Context<Self>) -> Div {
        let selected = self
            .contacts
            .get(self.contact)
            .map_or("", |c| c.grid.as_str());
        let home = match self.contacts.get(self.contact) {
            Some(c) => self.home_of(c),
            None => self.sky.home(),
        };
        let far = match home.map(|home| distance(selected, home)) {
            Some(Some(km)) => format!("{selected}, {km:.0} km"),
            None if !selected.is_empty() => selected.to_string(),
            _ => "No grid".into(),
        };
        let spot = |place: Location| orbit::spot(place.latitude, place.longitude);
        let grid = |grid: &str| Location::from_grid(grid).map(spot);
        // One point for each large square, or a long logbook would draw thousands of lines.
        let square = |c: &Contact| c.grid.get(..4).map(String::from);
        let mut grids: Vec<String> = self
            .contacts_shown()
            .into_iter()
            .filter_map(|i| square(&self.contacts[i]))
            .collect();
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
