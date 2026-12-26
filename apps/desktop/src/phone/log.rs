// SPDX-License-Identifier: MPL-2.0

//! The logbook: contacts day by day, a page to write a new one, one for each contact, and the map.

use gpui::{
    AnyElement, Context, Div, SharedString, Stateful, TextAlign, div, prelude::*, px, rgb,
    uniform_list,
};
use perfect_sdr_orbit::Location;

use super::Page;
use super::kit::*;
use crate::cards::DESIGN;
use crate::orbit;
use crate::own::{LOGGED_AS, OF_CONTACT};
use crate::records::{Contact, FileWish};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::{Inside, Module};

/// Height of a line of the list. All have the same, so that only those that can be seen are made.
const LINE: f32 = 62.0;

/// What the own callsign of a contact is called beside that of the other one.
pub const OF_ME: &str = "My callsign";

/// A line of the list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Line {
    /// The day of this contact, which is the first one of it.
    Day(usize),
    Contact(usize),
}

/// The contacts at these positions, with a line above the first one of each day.
pub fn by_day(shown: &[usize], contacts: &[Contact]) -> Vec<Line> {
    let mut lines = Vec::with_capacity(shown.len() + 8);
    let mut day = None;
    for i in shown {
        let date = contacts[*i].date.as_str();
        if day != Some(date) {
            day = Some(date);
            lines.push(Line::Day(*i));
        }
        lines.push(Line::Contact(*i));
    }
    lines
}

/// "Today" and "Yesterday" for the days at this time.
pub fn day_words(date: &str, now: f64) -> String {
    match date {
        d if d == date_at(now) => "Today".into(),
        d if d == date_at(now - 86_400.0) => "Yesterday".into(),
        d => d.into(),
    }
}

/// What is known of a contact, with commas between.
pub fn joined<const N: usize>(parts: [String; N]) -> String {
    let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    parts.join(", ")
}

impl Station {
    /// Distance of a contact in words, if both places are known.
    pub fn how_far(&self, c: &Contact) -> String {
        let far = self.km_of(c);
        far.map_or(String::new(), |km| format!("{km:.0} km"))
    }

    pub fn open_contact(&mut self, index: usize) {
        let Some(contact) = self.contacts.get(index) else {
            return;
        };
        self.phone.contact = Some(contact.id.clone());
        self.contact = index;
        self.open_page(Page::Contact);
    }

    pub fn write_contact(&mut self) {
        if self.changing.is_some() {
            self.clear_form();
        }
        self.edit("Call");
    }

    /// Saves what is in the fields. The page stays open if something is wrong with it.
    pub fn save_contact(&mut self) {
        self.log_contact();
        let saved = self.changing.is_none() && self.text("Call").is_empty();
        if saved && self.phone.page == Page::Edit {
            self.go_back();
        }
    }

    /// Bands and modes side by side. The first chip lets everything through again.
    fn log_filters(&self, modes: bool, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let names: &[&'static str] = if modes {
            &["Band", "Contact mode"]
        } else {
            &["Band"]
        };
        let names_and_own = names.iter().copied().chain([LOGGED_AS]);
        let all = names_and_own.clone().all(|n| self.option(n) == "All");
        let mut chips = vec![chip("all", "All", all).on_click(Self::act(cx, move |s| {
            for name in names_and_own.clone() {
                s.set_option(name, "All");
            }
        }))];
        if let Some((label, on, next)) = self.own_filter() {
            let only = chip("own filter", label, on);
            chips.push(only.on_click(Self::act(cx, move |s| s.set_option(LOGGED_AS, next))));
        }
        for name in names {
            let chosen = self.option(name);
            for choice in Self::entries(name).into_iter().filter(|e| *e != "All") {
                let on = choice == chosen;
                let next = if on { "All" } else { choice };
                chips.push(
                    chip(choice, choice, on)
                        .on_click(Self::act(cx, move |s| s.set_option(name, next))),
                );
            }
        }
        chips
    }

    pub fn log_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.large_title(
            "Logbook",
            [
                chip("map", "Map", false)
                    .on_click(Self::act(cx, |s| s.open_page(Page::ContactMap))),
                chip_icon("more", "more", false)
                    .w(px(HIGH))
                    .on_click(Self::act(cx, |s| s.open_page(Page::LogOptions))),
                chip_icon("new", "plus", true)
                    .w(px(HIGH))
                    .on_click(Self::act(cx, Self::write_contact)),
            ],
            cx,
        );
        let editing = self.editing == Some("Search");
        let typed = self.text("Search").to_string();
        let blank = typed.is_empty() && !editing;
        let search = row()
            .id("Search")
            .relative()
            .flex_none()
            .h(px(HIGH))
            .mx(px(12.0))
            .px(px(12.0))
            .gap(px(8.0))
            .rounded(px(10.0))
            .bg(rgb(hue().button))
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_pointer()
            .children(editing.then(|| self.typed_place("Search")))
            .child(icon("zoom", 17.0, hue().text_dim))
            .child(match blank {
                true => dim("Search call, name, grid"),
                false => div().child(typed.clone()),
            })
            .child(self.caret(editing, 18.0).ml(px(-7.0)))
            .child(div().flex_1())
            .when(!typed.is_empty(), |d| {
                d.child(close("clear search").on_click(Self::act(cx, |s| {
                    s.texts.insert("Search", String::new());
                })))
            })
            .on_click(Self::act(cx, |s| s.edit("Search")));
        let filters = strip("log filters", self.log_filters(true, cx));
        let shown = self.contacts_shown();
        let none = self.none_as();
        let words = match (self.contacts.len(), shown.len()) {
            (0, _) => Some(
                "No contacts yet. Touch + to write the first one, or import an ADIF file from another logbook under the three dots.",
            ),
            (_, 0) if none.is_some() => none.as_deref(),
            (_, 0) => Some("No contact fits the search and what is chosen above."),
            _ => None,
        };
        let problem = self.records.problem();
        let lines = by_day(&shown, &self.contacts);
        let rows = uniform_list(
            "contacts",
            lines.len(),
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    let lines = lines.get(range).unwrap_or_default();
                    lines.iter().map(|l| this.log_line(*l, cx)).collect()
                },
            ),
        );
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(search)
            .child(filters)
            .children(problem.map(remark))
            .children(words.map(|w| remark(w.to_string())))
            .child(rows.flex_1().min_h_0())
            .into_any_element()
    }

    fn log_line(&self, line: Line, cx: &mut Context<Self>) -> AnyElement {
        let (Line::Day(i) | Line::Contact(i)) = line;
        let Some(c) = self.contacts.get(i) else {
            return div().h(px(LINE)).into_any_element();
        };
        if line == Line::Day(i) {
            return row()
                .h(px(LINE))
                .items_end()
                .px(px(SIDES))
                .pb(px(6.0))
                .child(dim(day_words(&c.date, now())))
                .into_any_element();
        }
        let via = match c.satellite.is_empty() {
            true => String::new(),
            false => format!("via {}", c.satellite),
        };
        entry(("contact", i))
            .h(px(LINE))
            .child(two_lines(
                c.call.clone(),
                joined([c.name.clone(), c.grid.clone(), self.how_far(c), via]),
            ))
            .child(
                column()
                    .flex_none()
                    .items_end()
                    .text_color(rgb(hue().text_soft))
                    .child(format!("{} {}", c.band, c.mode))
                    .child(c.time.clone()),
            )
            .on_click(Self::act(cx, move |s| s.open_contact(i)))
            .into_any_element()
    }

    /// The fields of a new contact, or of one that is corrected.
    pub fn edit_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let changing = self.changing.is_some();
        let there = self.form_fields();
        let head = row()
            .flex_none()
            .h(px(50.0))
            .child(
                row()
                    .flex_1()
                    .child(flat("cancel", "Cancel").on_click(Self::act(cx, |s| {
                        s.clear_form();
                        s.go_back();
                    }))),
            )
            .child(
                bold(if changing {
                    "Change contact"
                } else {
                    "New contact"
                })
                .text_size(px(17.0)),
            )
            .child(
                row().flex_1().justify_end().child(
                    flat("save", "Save")
                        .font_weight(BOLD)
                        .on_click(Self::act(cx, Self::save_contact)),
                ),
            );
        let editing = self.editing == Some("Call");
        let edge = if editing {
            hue().text_strong
        } else {
            hue().input_line
        };
        let call = column()
            .id("Call")
            .relative()
            .flex_none()
            .mx(px(SIDES))
            .mt(px(4.0))
            .px(px(14.0))
            .py(px(8.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(rgb(edge))
            .cursor_pointer()
            .children(editing.then(|| self.typed_place("Call")))
            .child(dim("Callsign").text_size(px(14.0)))
            .child(
                row()
                    .h(px(34.0))
                    .overflow_hidden()
                    .child(
                        bold(self.text("Call").to_string())
                            .text_size(px(26.0))
                            .line_height(px(34.0)),
                    )
                    .child(self.caret(editing, 26.0)),
            )
            .on_click(Self::act(cx, |s| s.edit("Call")));
        let mut content = vec![call.into_any_element()];
        content.extend((!changing).then(|| self.known_line(cx)).flatten());
        let own = self.form_callsigns().into_iter().map(|(call, on)| {
            let chosen = call.clone();
            chip(SharedString::from(format!("own {call}")), call, on)
                .on_click(Self::act(cx, move |s| s.choose_form_callsign(&chosen)))
        });
        let own: Vec<_> = own.collect();
        if !own.is_empty() {
            content.push(
                column()
                    .flex_none()
                    .pt(px(9.0))
                    .pb(px(6.0))
                    .border_b_1()
                    .border_color(rgb(hue().line))
                    .child(div().px(px(SIDES)).child(self.label(OF_ME, OF_CONTACT, cx)))
                    .child(strip("own callsigns", own))
                    .into_any_element(),
            );
        }
        content.push(
            row()
                .flex_none()
                .child(self.typing_line("Sent", "Sent", "", cx).flex_1())
                .child(self.typing_line("Received", "Received", "", cx).flex_1())
                .into_any_element(),
        );
        let mut line = |label, name, empty, cx: &mut Context<Self>| {
            content.push(self.typing_line(label, name, empty, cx).into_any_element());
        };
        line("Name", "Name", "", cx);
        line("Grid", "Grid", "Such as JO40", cx);
        for (label, name, empty) in [
            ("MHz", "MHz", "145.500"),
            ("Mode", "Mode", "FM"),
            ("Date", "Date", "Year-month-day"),
            ("UTC", "UTC", "16:52"),
        ] {
            if there.contains(&name) {
                line(label, name, empty, cx);
            }
        }
        let radio = self.receiver().filter(|_| !there.contains(&"MHz"));
        if let Some(rx) = radio {
            let value = format!("{} {}", mhz(self.on_air(rx)), rx.mode.label());
            content.push(self.fact_line("From the radio", "New contact", value, cx));
        }
        if !changing {
            let value = format!("Now, {} UTC", &clock()[..5]);
            content.push(self.fact_line("Time", "New contact time", value, cx));
        }
        for (label, empty) in [("Satellite", "None"), ("Comment", "None")] {
            content.push(self.typing_line(label, label, empty, cx).into_any_element());
        }
        self.rolls("edit contact", head, content, cx)
    }

    /// Whoever was in the log before is known. One touch fills in name and grid.
    pub fn known_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let call = self.text("Call").trim();
        if call.len() < 3 {
            return None;
        }
        let mut before = self.contacts.iter().filter(|c| c.call == call);
        let Some(last) = before.next() else {
            return Some(remark("New callsign").py(px(8.0)).into_any_element());
        };
        let named = std::iter::once(last)
            .chain(before)
            .find(|c| !c.name.is_empty() || !c.grid.is_empty())
            .unwrap_or(last);
        let who = joined([named.name.clone(), named.grid.clone()]);
        let day = match day_words(&last.date, now()).as_str() {
            "Today" => "today".to_string(),
            "Yesterday" => "yesterday".into(),
            day => format!("on {day}"),
        };
        let words = match who.is_empty() {
            true => format!("Last contact {day}, {}.", last.band),
            false => format!("Known: {who}. Last contact {day}, {}.", last.band),
        };
        let (name, grid) = (named.name.clone(), named.grid.clone());
        let filled =
            who.is_empty() || !self.text("Name").is_empty() || !self.text("Grid").is_empty();
        Some(
            row()
                .flex_none()
                .pr(px(SIDES))
                .child(remark(words).py(px(8.0)).flex_1().min_w_0())
                .when(!filled, |d| {
                    d.child(
                        chip("use known", "Use", false).on_click(Self::act(cx, move |s| {
                            s.texts.insert("Name", name.clone());
                            s.texts.insert("Grid", grid.clone());
                        })),
                    )
                })
                .into_any_element(),
        )
    }

    pub fn contact_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let place = self
            .phone
            .contact
            .as_ref()
            .and_then(|id| self.contacts.iter().position(|c| c.id == *id));
        // It was deleted, here or on another device.
        let Some(index) = place else {
            self.leave_page();
            return self.log_page(cx);
        };
        self.contact = index;
        let c = self.contacts[index].clone();
        let change = flat("change", "Change").on_click(Self::act(cx, Self::change_contact));
        let title = self.small_title(c.call.clone(), Some(change), cx);
        let inside = Inside {
            module: Module::Card,
            bare: true,
        };
        // The card is drawn 12 pixels away from each side.
        let width = area.0.min(520.0).min(area.1 * 1.3);
        let card = self.within_area(inside, (width, width * 2.0), |s| s.card_picture(&c));
        let chosen = self.card_design();
        let designs = Self::entries(DESIGN).into_iter().map(|name| {
            chip(name, name, name == chosen.name)
                .on_click(Self::act(cx, move |s| s.choose_card(name)))
        });
        let mut designs: Vec<_> = designs.collect();
        // In front, because the others do not fit beside each other.
        designs.insert(
            0,
            chip("edit card", "Edit card", false).on_click(Self::act(cx, Self::open_card_editor)),
        );
        designs.push(
            chip("save card", "Save card", false).on_click(Self::act(cx, Self::save_selected_card)),
        );
        let who = joined([c.name.clone(), c.grid.clone()]);
        let far = self.how_far(&c);
        let mut content = vec![
            div()
                .flex_none()
                .px(px(12.0))
                .pt(px(4.0))
                .pb(px(6.0))
                .child(card.rounded(px(8.0)))
                .into_any_element(),
            strip("designs", designs).into_any_element(),
        ];
        if !who.is_empty() {
            let away = match far.is_empty() {
                true => String::new(),
                false => format!("{far} away"),
            };
            let line = entry("who").child(two_lines(who, away));
            content.push(match Location::from_grid(&c.grid) {
                None => line.cursor_default().into_any_element(),
                Some(_) => line
                    .child(more("Show on map"))
                    .on_click(Self::act(cx, |s| {
                        s.open_page(Page::ContactMap);
                        s.center_globe();
                    }))
                    .into_any_element(),
            });
        }
        let reports = format!("{} / {}", c.sent, c.received);
        let band = joined([format!("{} {}", c.band, c.mode), c.mhz.clone()]);
        content.push(self.fact_line(band, "Reports", reports, cx));
        let time = format!("{} {} UTC", c.date, c.time);
        content.push(self.fact_line("Time", "Contact time", time, cx));
        for (name, value) in [("Satellite", &c.satellite), ("Comment", &c.comment)] {
            if !value.is_empty() {
                content.push(self.fact_line(name, name, value.clone(), cx));
            }
        }
        if self.logs_several() && !c.own.is_empty() {
            content.push(self.fact_line(OF_ME, OF_CONTACT, c.own.clone(), cx));
        }
        let (sent, received) = (c.card_sent, c.card == "Received");
        let (id, same) = (c.id.clone(), c.id.clone());
        content.push(
            entry("card sent")
                .child(div().flex_1().child("Card sent"))
                .child(toggle(sent))
                .on_click(Self::act(cx, move |s| {
                    s.alter(&id, |c, today| c.set_card_sent(!sent, today))
                }))
                .into_any_element(),
        );
        content.push(
            entry("card received")
                .child(div().flex_1().child("Card received"))
                .child(toggle(received))
                .on_click(Self::act(cx, move |s| {
                    s.alter(&same, |c, today| c.set_card_received(!received, today))
                }))
                .into_any_element(),
        );
        content.push(
            entry("delete")
                .text_color(rgb(hue().transmit_text))
                .child("Delete contact")
                .on_click(Self::act(cx, Self::ask_delete_contact))
                .into_any_element(),
        );
        self.rolls("contact", title, content, cx)
    }

    /// Files, cards and syncing.
    pub fn log_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Options", None, cx);
        let shown = self.contacts_shown().len();
        let count = format!(
            "{shown} of {} contacts are in the list.",
            self.contacts.len()
        );
        let mut content = vec![
            remark(count).into_any_element(),
            self.option_line("Show contacts with card", "Card state", cx),
        ];
        if self.logs_several() {
            content.push(self.option_line("Show contacts of", LOGGED_AS, cx));
        }
        content.extend([
            caption("Cards").into_any_element(),
            self.deed_line("QSL cards", self.card_design().name.clone(), cx, |s| {
                s.show(Screen::Cards)
            }),
            caption("ADIF file").into_any_element(),
            self.deed_line("Import contacts", "", cx, |s| {
                s.file_wish = Some(FileWish::Import)
            }),
            self.deed_line(
                "Export contacts",
                self.only_logged_as().unwrap_or_default(),
                cx,
                |s| s.file_wish = Some(FileWish::Export),
            ),
            caption("Keep safe").into_any_element(),
            self.deed_line("Sync", self.sync_short().0, cx, |s| s.open_settings("Sync")),
            self.deed_line("Save a backup", "", cx, Self::save_backup),
            caption("Station").into_any_element(),
            self.deed_line("My details", self.text("Callsign").to_string(), cx, |s| {
                s.open_settings("Station")
            }),
        ]);
        self.rolls("log options", title, content, cx)
    }

    /// The map with the contacts that are shown, who the selected one is, and what is known of them.
    pub fn contact_globe(&mut self, cx: &mut Context<Self>) -> (Stateful<Div>, (String, String)) {
        let spot = |place: Location| orbit::spot(place.latitude, place.longitude);
        let grid = |grid: &str| Location::from_grid(grid).map(spot);
        let shown = self.contacts_shown();
        // One point for each large square, with the latest contact there.
        let mut squares = std::collections::HashSet::new();
        let marks: Vec<(usize, (f32, f32))> = shown
            .iter()
            .filter_map(|i| {
                let c = &self.contacts[*i];
                let place = grid(&c.grid)?;
                squares.insert(c.grid.get(..4)?).then_some((*i, place))
            })
            .collect();
        // Each line begins where the own station was then.
        let lines: Vec<_> = marks
            .iter()
            .filter_map(|(i, place)| Some([spot(self.home_of(&self.contacts[*i])?), *place]))
            .collect();
        // Beside the list the map only follows it, also to a contact whose place is not known.
        let beside = self.tablet.on && !self.tablet.contact_map;
        let chosen = shown.contains(&self.contact).then_some(self.contact);
        let chosen = chosen
            .filter(|i| grid(&self.contacts[*i].grid).is_some())
            .or(marks.first().map(|m| m.0).filter(|_| !beside));
        let selected = chosen.map(|i| self.contacts[i].clone());
        let to = selected.as_ref().and_then(|c| grid(&c.grid));
        let station = match &selected {
            Some(c) => self.home_of(c),
            None => self.sky.home(),
        };
        let station = station.map(spot);
        let points: Vec<_> = marks.iter().map(|m| m.1).collect();
        let call = selected.as_ref().map(|c| c.call.clone());
        let paint = move |b: &mut crate::draw::Brush| {
            b.land(theme().land, None);
            let pixels = 1.0 / b.scale;
            for line in &lines {
                b.shape(line, Some(0.8), rgb(hue().mark));
            }
            for p in &points {
                b.circle(*p, 4.0 * pixels, None, rgb(hue().text_soft));
            }
            if let Some(to) = to {
                if let Some(home) = station {
                    b.shape(&[home, to], Some(2.0), rgb(hue().text_strong));
                }
                b.circle(to, 7.0 * pixels, None, rgb(hue().text_strong));
                if let Some(call) = &call {
                    let at = (to.0 + 11.0 * pixels, to.1 + 5.0 * pixels);
                    let color = hue().text_strong;
                    b.text(call, at, 15.0, TextAlign::Left, color, Some(theme().sea));
                }
            }
            if let Some(home) = station {
                b.circle(home, 5.5 * pixels, None, rgb(hue().text_strong));
            }
        };
        let usual = match (station, to) {
            (Some(a), Some(b)) => {
                let far = (a.0 - b.0).abs().max((a.1 - b.1).abs());
                let middle = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                (middle, (far * 1.5).clamp(24.0, 360.0))
            }
            (Some(a), None) | (None, Some(a)) => (a, 50.0),
            _ => ((190.0, 42.0), 70.0),
        };
        let choose = |s: &mut Self, i: usize| s.contact = i;
        let map = self.globe_view(usual, marks, choose, paint, cx);
        let words = match &selected {
            None => ("No contact with a grid here".to_string(), String::new()),
            Some(c) => {
                let count = shown
                    .iter()
                    .filter(|i| self.contacts[**i].call == c.call)
                    .count();
                let count = match count {
                    1 => "1 contact".to_string(),
                    n => format!("{n} contacts"),
                };
                (
                    joined([c.call.clone(), c.name.clone()]),
                    joined([c.grid.clone(), self.how_far(c), count]),
                )
            }
        };
        if let Some(i) = chosen {
            self.contact = i;
        }
        (map, words)
    }

    pub fn log_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (map, words) = self.contact_globe(cx);
        let chips = self.log_filters(false, cx);
        let open = |s: &mut Self| s.open_contact(s.contact);
        self.map_page(map, chips, Vec::new(), words, "Open", open, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_day_has_one_headline() {
        let on = |date: &str| Contact {
            date: date.into(),
            ..Contact::default()
        };
        let contacts = [on("2026-12-25"), on("2026-12-25"), on("2026-12-24")];
        let lines = by_day(&[0, 1, 2], &contacts);
        let expected = [
            Line::Day(0),
            Line::Contact(0),
            Line::Contact(1),
            Line::Day(2),
            Line::Contact(2),
        ];
        assert_eq!(lines, expected);
        // The first one of a day may be filtered out.
        assert_eq!(by_day(&[1], &contacts)[0], Line::Day(1));
    }

    #[test]
    fn names_the_last_days() {
        let noon = 1_798_200_000.0;
        assert_eq!(day_words(&date_at(noon), noon), "Today");
        assert_eq!(day_words(&date_at(noon - 86_400.0), noon), "Yesterday");
        assert_eq!(day_words("2020-01-01", noon), "2020-01-01");
    }

    #[test]
    fn leaves_out_what_is_not_known() {
        let text = joined(["Maria".into(), String::new(), "1449 km".into()]);
        assert_eq!(text, "Maria, 1449 km");
    }
}
