// SPDX-License-Identifier: MPL-2.0

//! The Logbook screen: new contact, list, card and map. The contacts are examples, and nothing is saved yet.

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px, rgb};

use crate::borders::{Border, Part};
use crate::draw::{bend, drawing, section};
use crate::orbit;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

pub fn sample_contacts() -> Vec<Contact> {
    const ROWS: [&str; 18] = [
        "12-23,22:18,DL0ABC,Anna,2 m,145.5000,NFM,59,59,JO31,,Make card",
        "12-23,21:50,EA0XYZ,Luis,70 cm,436.7950,NFM,57,55,IN80,SO-50,Sent",
        "12-23,21:47,TA0ABC,Deniz,70 cm,436.7950,NFM,59,59,KN41,SO-50,Received",
        "12-23,20:12,SP0XYZ,Marek,2 m,144.3000,USB,55,57,JO91,,Make card",
        "12-23,19:33,I0ABC,Paolo,2 m,145.8000,NFM,59,59,JN61,ISS,Sent",
        "12-23,19:30,F0XYZ,Claire,2 m,145.8000,NFM,58,59,JN18,ISS,Make card",
        "12-22,23:04,OK0ABC,Petr,70 cm,435.6400,USB,55,55,JO70,RS-44,Received",
        "12-22,22:58,G0XYZ,Tom,70 cm,435.6420,USB,56,55,IO91,RS-44,Sent",
        "12-22,18:20,OE0ABC,Eva,2 m,145.5000,NFM,59,59,JN88,,Received",
        "12-21,20:41,SM0XYZ,Lars,70 cm,435.6380,CW,559,579,JO89,RS-44,Sent",
        "12-21,20:36,UR0ABC,Olena,70 cm,435.6450,USB,55,56,KO50,RS-44,Make card",
        "12-21,17:15,DL0XYZ,Jonas,2 m,145.6500,NFM,59,59,JO41,,No card",
        "12-20,21:22,HA0ABC,Zoltan,70 cm,436.7950,NFM,57,57,JN97,SO-50,Received",
        "12-20,21:19,YO0XYZ,Ioana,70 cm,436.7950,NFM,55,57,KN34,SO-50,Sent",
        "12-20,19:02,PA0ABC,Sanne,2 m,145.5000,NFM,59,59,JO22,,Received",
        "12-19,20:10,LA0ABC,Ingrid,2 m,144.3000,USB,53,55,JO59,,Make card",
        "12-19,19:48,DL0ABC,Anna,2 m,145.5000,NFM,59,59,JO31,,Received",
        "12-18,22:30,SV0XYZ,Nikos,70 cm,437.8000,NFM,59,59,KM17,ISS,Sent",
    ];
    ROWS.iter()
        .map(|row| {
            let mut cells = row.split(',').map(String::from);
            let mut next = || cells.next().unwrap_or_default();
            Contact {
                date: format!("2026-{}", next()),
                time: next(),
                call: next(),
                name: next(),
                band: next(),
                mhz: next(),
                mode: next(),
                sent: next(),
                received: next(),
                grid: next(),
                satellite: next(),
                card: next(),
            }
        })
        .collect()
}

/// Latitude and longitude of the middle of a grid locator such as JO40.
fn place(grid: &str) -> Option<(f64, f64)> {
    let g = grid.as_bytes();
    let letters = g.get(..2)?.iter().all(|c| (b'A'..=b'R').contains(c));
    let numbers = g.get(2..4)?.iter().all(u8::is_ascii_digit);
    let at = |i: usize, first: u8| f64::from(g[i] - first);
    (letters && numbers).then(|| {
        (
            at(1, b'A') * 10.0 - 90.0 + at(3, b'0') + 0.5,
            at(0, b'A') * 20.0 - 180.0 + at(2, b'0') * 2.0 + 1.0,
        )
    })
}

/// Distance from the station in km.
fn distance(grid: &str) -> Option<f64> {
    let (a, b) = (place(grid)?, orbit::HOME);
    let (from, to, turn) = (a.0.to_radians(), b.0.to_radians(), (a.1 - b.1).to_radians());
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
        let text = self.text(name).to_string();
        let blank = text.is_empty() && !editing;
        // The caret blinks twice in a bit more than two seconds.
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
        row()
            .id(name)
            .w_full()
            .h(px(27.0))
            .px(px(8.0))
            .rounded(px(theme().radius))
            .border_1()
            .border_color(rgb(if editing {
                hue().text_strong
            } else {
                hue().input_line
            }))
            .bg(rgb(hue().input))
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor(gpui::CursorStyle::IBeam)
            .child(if blank { dim(empty) } else { div().child(text) })
            .child(
                div()
                    .flex_none()
                    .w(px(1.0))
                    .h(px(15.0))
                    .when(caret, |d| d.bg(rgb(hue().text_strong))),
            )
            .on_click(Self::act(cx, move |s| s.edit(name)))
    }

    /// Positions of the contacts that the ribbon and the search let through.
    fn contacts_shown(&self) -> Vec<usize> {
        let (band, mode, card) = (
            self.option("Band"),
            self.option("Contact mode"),
            self.option("Card state"),
        );
        let call = self.text("Call");
        let find = if call.is_empty() {
            self.text("Search")
        } else {
            call
        }
        .trim()
        .to_uppercase();
        let fits = |c: &Contact| {
            let same_mode = match mode {
                "All" => true,
                "FM" => c.mode == "NFM",
                "SSB" => matches!(c.mode.as_str(), "USB" | "LSB"),
                _ => c.mode == mode,
            };
            let words = format!("{} {} {}", c.call, c.name, c.grid).to_uppercase();
            same_mode
                && (band == "All" || c.band == band)
                && (card == "All" || c.card == card)
                && words.contains(&find)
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

    fn new_contact(&self, cx: &mut Context<Self>) -> Div {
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
            field("Callsign", "Call").w(px(150.0)),
            field("Sent", "Sent").w(px(56.0)),
            field("Received", "Received").w(px(70.0)),
            field("Name", "Name").w(px(140.0)),
            field("Grid", "Grid").w(px(84.0)),
            field("Comment", "Comment").flex_1().min_w(px(60.0)),
        ];
        row()
            .flex_none()
            .items_end()
            .gap(px(10.0))
            .px(px(12.0))
            .pt(px(8.0))
            .pb(px(10.0))
            .bg(rgb(hue().panel))
            .children(fields)
            .child(
                column()
                    .flex_none()
                    .w(px(170.0))
                    .whitespace_nowrap()
                    .child(dim("From radio").line_height(px(19.0)))
                    .child(row().h(px(27.0)).child(radio)),
            )
            .child(
                button("log", "Log contact", true)
                    .flex_none()
                    .w(px(104.0))
                    .on_click(Self::act(cx, Self::log_contact)),
            )
            .children(self.info("New contact", cx))
    }

    fn contact_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let shown = self.contacts_shown();
        let call = self.text("Call");
        let before = self
            .contacts
            .iter()
            .filter(|c| c.call.starts_with(call))
            .count();
        let note = match (call.is_empty(), before) {
            (true, _) => "Sample contacts. New ones are not kept yet.".to_string(),
            (_, 0) => "New callsign".into(),
            (_, n) => format!("Worked before: {n}"),
        };
        // Date, time, call, name, band, frequency, mode, sent, received, grid, distance, satellite, card.
        const WIDTHS: [f32; 13] = [
            69.0, 61.0, 98.0, 70.0, 69.0, 104.0, 63.0, 50.0, 100.0, 65.0, 56.0, 89.0, 110.0,
        ];
        let line = |cells: [Div; 13]| {
            let cells = cells
                .into_iter()
                .zip(WIDTHS)
                .map(|(cell, width)| cell.w(px(width)).min_w(px(width * 0.6)).overflow_hidden());
            row()
                .w_full()
                .flex_none()
                .h(px(28.0))
                .pl(px(6.0))
                .whitespace_nowrap()
                .children(cells)
        };
        let text = |t: &str| div().child(SharedString::from(t.to_string()));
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
        let rows: Vec<_> = shown
            .iter()
            .map(|&i| {
                let c = &self.contacts[i];
                let km = distance(&c.grid).map_or(String::new(), |d| format!("{d:.0}"));
                line([
                    text(&c.date[5..]).text_color(rgb(hue().text_soft)),
                    text(&c.time),
                    text(&c.call).font_weight(BOLD),
                    text(&c.name),
                    text(&c.band),
                    text(&c.mhz),
                    text(&c.mode),
                    text(&c.sent),
                    text(&c.received),
                    text(&c.grid),
                    text(&km),
                    text(&c.satellite),
                    text(&c.card).text_color(rgb(if c.card == "Make card" {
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
                .on_click(Self::act(cx, move |s| s.contact = i))
            })
            .collect();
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
                    .child(div().w(px(230.0)).child(self.field(
                        "Search",
                        "Search call, name, grid",
                        cx,
                    )))
                    .child(
                        self.label(note, "Contact list", cx)
                            .text_color(rgb(hue().text_soft)),
                    )
                    .child(div().flex_1())
                    .child(dim(format!(
                        "{} of {} contacts",
                        shown.len(),
                        self.contacts.len()
                    ))),
            )
            .child(
                column()
                    .id("contacts")
                    .flex_1()
                    .min_h_0()
                    .px(px(12.0))
                    .overflow_y_scroll()
                    .child(line(head.map(text)).text_color(rgb(hue().text_dim)))
                    .children(rows),
            )
    }

    pub fn contact_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let empty = Contact {
            date: "2026-01-01".into(),
            ..Default::default()
        };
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
        let sent = matches!(c.card.as_str(), "Sent" | "Received");
        let received = c.card == "Received";
        let set = move |s: &mut Self, state: &str| {
            if let Some(c) = s.contacts.get_mut(index) {
                c.card = state.into();
            }
        };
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
            .child(self.choose("Card design", &["Waterfall", "Orbit", "Plain"], cx))
            .child(
                row()
                    .flex_none()
                    .gap(px(5.0))
                    .child(
                        button("save", "Save as picture", false)
                            .on_click(Self::act(cx, |s| s.not_yet("Save as picture"))),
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
                            set(s, if sent { "Make card" } else { "Sent" })
                        })),
                    )
                    .child(
                        button("received", "Card received", received)
                            .on_click(Self::act(cx, move |s| {
                                set(s, if received { "Sent" } else { "Received" })
                            })),
                    )
                    .children(self.info("Card actions", cx)),
            )
    }

    fn card_picture(&self, c: &Contact) -> Div {
        let design = self.choice("Card design");
        let (back, ink, sub, foot) = match design {
            0 => (0x0b0605, 0xffffff, 0xd8d8d8, 0xf1f1f1),
            1 => (0x1b1b1b, 0xffffff, 0xd8d8d8, 0xf1f1f1),
            _ => (0xf1f1f1, 0x111111, 0x444444, 0xdcdcdc),
        };
        // The card is 420 by 270 in the design.
        let width = self.extent(Part::Card) - 24.0;
        let scale = width / 420.0;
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
        let facts = [
            ("Date", &c.date, 26.0),
            ("UTC", &c.time, 136.0),
            ("Band", &c.band, 202.0),
            ("Mode", &c.mode, 268.0),
            ("Report", &c.sent, 338.0),
        ];
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px((270.0 * scale).round()))
            .overflow_hidden()
            .bg(rgb(back))
            .child(drawing(420.0, move |b| {
                if design == 0 {
                    for i in 0..60 {
                        let peak = |middle: f32, width: f32| {
                            (-((i as f32 - middle) / width).powi(2)).exp()
                        };
                        let level = peak(50.0, 2.6)
                            + 0.35 * peak(41.0, 1.0)
                            + 0.06 * ((i as f32 * 2.3).sin() + 1.0);
                        let color = match level {
                            l if l > 0.8 => 0xffd76a,
                            l if l > 0.5 => 0xee8a1e,
                            l if l > 0.25 => 0xa33a0e,
                            l if l > 0.1 => 0x2a0d06,
                            _ => 0x0b0605,
                        };
                        b.rect(i as f32 * 7.0, 0.0, 7.2, 186.0, rgb(color));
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
                    .text_size(px(60.0 * scale))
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
            .children(facts.map(|(name, value, x)| {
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
                            .child(value.clone()),
                    )
            }))
    }

    pub fn contact_map(&self, cx: &mut Context<Self>) -> Div {
        let selected = self
            .contacts
            .get(self.contact)
            .map_or("", |c| c.grid.as_str());
        let far = distance(selected).map_or("No grid".to_string(), |km| {
            format!("{selected}, {km:.0} km")
        });
        let spot =
            |grid: &str| place(grid).map(|(latitude, longitude)| orbit::spot(latitude, longitude));
        let mut grids: Vec<&str> = self.contacts.iter().map(|c| c.grid.as_str()).collect();
        grids.sort_unstable();
        grids.dedup();
        let points: Vec<_> = grids
            .iter()
            .filter(|g| **g != selected)
            .filter_map(|g| spot(g))
            .collect();
        let chosen = spot(selected);
        let home = orbit::spot(orbit::HOME.0, orbit::HOME.1);
        let map = section((163.0, 21.5, 60.0, 33.0), false, move |b| {
            b.land(theme().land, Some(hue().mark));
            let dot = |pixels: f32, b: &crate::draw::Brush| pixels / b.scale;
            for p in &points {
                b.shape(&[home, *p], Some(0.8), rgb(hue().mark));
            }
            for p in &points {
                b.circle(*p, dot(2.8, b), None, rgb(hue().text_dim));
            }
            if let Some(p) = chosen {
                b.shape(&[home, p], Some(2.0), rgb(hue().text_strong));
                b.circle(p, dot(5.0, b), None, rgb(hue().text_strong));
            }
            b.circle(home, dot(3.7, b), None, rgb(hue().text_strong));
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
        assert_eq!(place("JO40"), Some(orbit::HOME));
        assert_eq!(distance("JO40").map(f64::round), Some(0.0));
        assert_eq!(distance("JO31").map(f64::round), Some(179.0));
        assert_eq!(distance("KN41").map(f64::round), Some(1832.0));
        for wrong in ["", "JO", "J040", "ZZ99", "jo40", "Ö40"] {
            assert_eq!(place(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn every_sample_is_complete() {
        for c in sample_contacts() {
            assert!(
                place(&c.grid).is_some() && !c.card.is_empty() && c.date.len() == 10,
                "{}",
                c.call
            );
        }
    }
}
