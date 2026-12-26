// SPDX-License-Identifier: MPL-2.0

//! The settings on a computer: one column in the middle, with large letters and a sentence about each of them.

use gpui::{Context, Div, div, prelude::*, px, rgb};

use super::*;
use std::time::Instant;

use crate::address;
use crate::dialogs::{Item, items};
use crate::phone::tools::SETTINGS;
use crate::streets::{self, Streets};
use perfect_sdr_orbit::Location;

/// Width of the column.
const WIDE: f32 = 940.0;
/// Up to so many choices stand beside each other. More are in a list.
const FEW: usize = 5;
const MAP_HIGH: f32 = 440.0;

/// One sentence about a setting. The info buttons say more. What explains itself is not here.
const ABOUT: &[(&str, &str)] = &[
    // Callsign and place
    (
        "Callsign",
        "Written into new contacts and printed on your QSL cards.",
    ),
    (
        "Grid locator",
        "Satellite passes and distances are worked out for this place.",
    ),
    (
        "Height, m",
        "Above sea level. Makes satellite passes a little more exact.",
    ),
    (
        crate::cards::OWN[1].0,
        "Printed on your QSL cards. Finding your address fills it in.",
    ),
    (crate::cards::OWN[2].0, "Printed on your QSL cards."),
    (crate::cards::OWN[3].0, "Printed on your QSL cards."),
    (
        crate::own::LIST,
        "For another country, a club or a trip. Each has its own place.",
    ),
    // Sync and backup
    (
        "Keep data in",
        "Where the logbook and the settings are kept for your other devices.",
    ),
    (
        "Sync folder",
        "A folder that another program copies to your devices.",
    ),
    ("Server address", "The WebDAV address of the server."),
    // Radios
    (
        "Reconnect by itself",
        "Tries again when a radio on the network was gone.",
    ),
    (
        "Start with the program",
        "Connects the radios of last time when the app starts.",
    ),
    (
        "Correction",
        "How far a radio is beside the real frequency.",
    ),
    (crate::correct::KNOWN, "Of a steady signal."),
    (crate::correct::CALIBRATE, "Tune to that signal first."),
    // Transceiver
    (
        crate::transceiver::FOLLOW,
        "Which of the two changes the frequency of the other.",
    ),
    // Sound
    ("Speaker", "Where the sound of all radios comes out."),
    ("Main volume", "On top of the volume of each receiver."),
    ("Low cut", "Removes hum below this pitch."),
    ("High cut", "Removes hiss above this pitch."),
    (
        "Same in both ears",
        "Ignores the ear that was chosen for a receiver.",
    ),
    ("Delay", "A longer reserve bridges a slow network."),
    ("Gaps in the sound", "Since the app was started."),
    ("Output level", "Red means too loud."),
    // Satellites
    (
        crate::passes::REMIND,
        "A notice on the desktop before the satellite comes.",
    ),
    (
        "Hours ahead",
        "How far the list of passes looks into the future.",
    ),
    (
        "Lowest pass",
        "Passes that stay below this height are left out.",
    ),
    (
        "Doppler",
        "The frequency follows the speed of the satellite.",
    ),
    (
        "Orbit data",
        "How often new orbits are loaded from the internet.",
    ),
    // Propagation
    (
        "Propagation data",
        "By itself loads new data while the screen is open.",
    ),
    ("Heard paths", "Who heard whom in the last hour."),
    ("Night", "Darkens the part of the earth where it is night."),
    // Recording
    ("Folder", "Where recordings and pictures are saved."),
    (
        crate::rewind::LEAD,
        "The recording also has what was heard just before.",
    ),
    (
        crate::rewind::KEEP,
        "How far you can go back while listening.",
    ),
    (
        crate::passes::EVERY,
        "Records all satellites that come by, without asking.",
    ),
    // Transmit
    (
        "Longest transmission",
        "Sending ends by itself after this time.",
    ),
    // Help
    (
        "Control through MCP",
        "Lets assistants on this computer use the app.",
    ),
    (
        "Show info buttons",
        "A small i beside every control explains what it does.",
    ),
];

fn about(name: &str) -> &'static str {
    ABOUT.iter().find(|a| a.0 == name).map_or("", |a| a.1)
}

/// Settings that belong together, in a frame.
fn frame(rows: Vec<AnyElement>) -> Div {
    let last = rows.len().saturating_sub(1);
    let rows = rows.into_iter().enumerate().map(|(i, row)| {
        div()
            .flex_none()
            .when(i < last, |d| d.border_b_1().border_color(rgb(hue().line)))
            .child(row)
    });
    column()
        .flex_none()
        .px(px(26.0))
        .py(px(6.0))
        .rounded(px(12.0))
        .bg(rgb(hue().panel))
        .children(rows)
}

fn above_frame(name: impl Into<SharedString>) -> Div {
    dim(name).flex_none().pt(px(14.0)).pl(px(4.0))
}

/// The grid locator of a place on the map.
fn locator(place: (f64, f64)) -> String {
    let (latitude, longitude) = crate::atlas::position(place);
    let place = Location {
        latitude,
        longitude,
        height: 0.0,
    };
    place.grid().to_uppercase()
}

impl Station {
    /// Whether the map that finds the grid locator is shown.
    pub fn sets_place(&self) -> bool {
        self.tablet.on
            && desk()
            && self.tablet.page == Some(Page::Settings)
            && self.page == "Station"
    }

    pub(super) fn desk_settings(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let _room = roomy();
        let narrow = self.window.0 < 1500.0;
        let list = self.setting_list(narrow, cx);
        let title = SETTINGS
            .iter()
            .flat_map(|g| g.1)
            .find(|p| p.1 == self.page)
            .map_or(self.page, |p| p.0);
        let title = if self.page == "Radios" {
            "Radios and correction"
        } else {
            title
        };
        let mut content = vec![
            bold(title)
                .flex_none()
                .pb(px(4.0))
                .text_size(px(normal() + 12.0))
                .line_height(px(38.0))
                .text_color(rgb(hue().text_strong))
                .into_any_element(),
        ];
        match self.page {
            "Radios" => {
                let radios = column().flex_none().children(self.radio_settings(cx));
                content.push(frame(vec![radios.into_any_element()]).into_any_element());
            }
            "Display" => {
                let look = column().flex_none().py(px(8.0)).gap(px(4.0));
                let look = look.children(self.look_settings(cx));
                content.push(frame(vec![look.into_any_element()]).into_any_element());
            }
            _ => {}
        }
        if self.page != "Display" {
            let items = items(self.page, self.way(self.page));
            // The map says it.
            let items = items.into_iter().filter(|i| i.0 != "Position");
            // They stand with the card, below the map.
            let items = items.filter(|i| !crate::cards::OWN.iter().any(|o| o.0 == i.0));
            let mut rows = Vec::new();
            for (name, item) in items {
                if let Item::Heading = item {
                    if !rows.is_empty() {
                        content.push(frame(std::mem::take(&mut rows)).into_any_element());
                    }
                    content.push(above_frame(name).into_any_element());
                    continue;
                }
                rows.push(self.setting(name, item, cx));
            }
            if !rows.is_empty() {
                content.push(frame(rows).into_any_element());
            }
        }
        if self.page == "Station" {
            content.push(self.place_finder(cx));
            let own = items("Station", "").into_iter();
            let own = own.filter(|i| crate::cards::OWN.iter().any(|o| o.0 == i.0));
            let rows = own.map(|(name, item)| self.setting(name, item, cx));
            let rows = rows.collect();
            content.push(frame(rows).into_any_element());
            content.push(self.card_designs(cx));
        }
        let note = self.setting_note();
        if !note.is_empty() {
            content.push(dim(note).px(px(4.0)).into_any_element());
        }
        let page = div()
            .id("settings page")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .on_scroll(cx.listener(|s, _: &gpui::ScrollEvent, _, _| {
                s.tablet.page_moved = Some(Instant::now());
            }))
            .child(
                div().flex().justify_center().child(
                    column()
                        .w_full()
                        .max_w(px(WIDE + 48.0))
                        .px(px(24.0))
                        .pt(px(if narrow { 20.0 } else { 36.0 }))
                        .pb(px(24.0))
                        .gap(px(12.0))
                        .children(content),
                ),
            );
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .p(px(10.0))
            .gap(px(10.0))
            .text_size(px(normal()))
            .line_height(px((normal() * 1.4).round()))
            .child(list)
            .child(self.scrolls(self.page, page, cx));
        vec![body.into_any_element()]
    }

    /// The pages at the left.
    fn setting_list(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        // All pages fit into a window 900 pixels high.
        let low = self.window.1 < 1000.0;
        let mut lines: Vec<AnyElement> = Vec::new();
        for (group, pages) in SETTINGS {
            lines.push(
                dim(group)
                    .flex_none()
                    .px(px(14.0))
                    .pt(px(if low { 8.0 } else { 16.0 }))
                    .pb(px(4.0))
                    .text_size(px(small()))
                    .into_any_element(),
            );
            for (name, page) in pages {
                let (name, page) = (*name, *page);
                let on = self.page == page;
                let value = match page {
                    "Radios" => match self.connected_radios() {
                        0 => "None".to_string(),
                        n => format!("{n} connected"),
                    },
                    // There is no room for the locator as well.
                    "Station" => self.text("Callsign").to_string(),
                    page => self.setting_value(page),
                };
                let name = match page {
                    "Radios" if narrow => "Radios",
                    "Radios" => "Radios and correction",
                    _ => name,
                };
                lines.push(
                    row()
                        .id(name)
                        .flex_none()
                        .h(px(if low { 38.0 } else { 44.0 }))
                        .px(px(14.0))
                        .gap(px(12.0))
                        .rounded(px(9.0))
                        .cursor_pointer()
                        .when(on, |d| {
                            d.bg(rgb(hue().button))
                                .font_weight(BOLD)
                                .text_color(rgb(hue().text_strong))
                        })
                        .when(!on, |d| d.hover(|d| d.bg(clear(hue().button, 0x80))))
                        .child(div().flex_none().child(name))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_right()
                                .font_weight(gpui::FontWeight::NORMAL)
                                .text_size(px(small()))
                                .text_color(rgb(hue().text_dim))
                                .child(value),
                        )
                        .on_click(Self::act(cx, move |s| {
                            s.page = page;
                            s.editing = None;
                        }))
                        .into_any_element(),
                );
            }
        }
        let list = column()
            .id("settings pages")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        column()
            .flex_none()
            .w(px(if narrow { 290.0 } else { 380.0 }))
            .min_h_0()
            .px(px(14.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .bg(rgb(hue().panel))
            .child(self.scrolls("settings pages", list, cx))
    }

    /// The name with its sentence, and the control beside it or below.
    fn setting(&self, name: &'static str, item: Item, cx: &mut Context<Self>) -> AnyElement {
        let quiet = |text: String| div().text_color(rgb(hue().text_soft)).child(text);
        let mut below = false;
        let control = match item {
            Item::Heading => div(),
            Item::Text(empty) => div()
                .w(px(300.0))
                .text_color(rgb(hue().text_strong))
                .child(self.field(name, empty, cx)),
            Item::Check => {
                let switch = checkbox(name, self.is_on(name));
                div().child(switch.on_click(Self::act(cx, move |s| s.toggle(name))))
            }
            Item::State(words, deed) => row()
                .justify_end()
                .max_w(px(480.0))
                .gap(px(14.0))
                .child(quiet(words(self)).min_w_0())
                .children(
                    deed(self)
                        .map(|(label, run)| chip(label, label, false).on_click(Self::act(cx, run))),
                ),
            Item::Slide(slider) => row()
                .w(px(300.0))
                .gap(px(14.0))
                .child(self.slider(slider, cx))
                .child(
                    quiet(format!("{:.0} %", self.value(slider)))
                        .flex_none()
                        .min_w(px(48.0))
                        .text_right(),
                ),
            Item::Info(text) => quiet(text.into()),
            Item::Devices => {
                below = true;
                self.device_list(name, cx)
            }
            Item::Callsigns => {
                below = true;
                self.callsign_list(cx)
            }
            Item::Corrections => {
                below = true;
                self.corrections(cx).max_w(px(560.0))
            }
            Item::Level => self.output_meter(),
            Item::Options => {
                let key = if name == "Waterfall colors" {
                    "Colors"
                } else {
                    name
                };
                let all = Self::entries(key);
                let letters: usize = all.iter().map(|o| o.chars().count()).sum();
                match all.len() > FEW || letters > 44 {
                    false => div().child(self.option_segments(key, cx)),
                    true => {
                        let button = chip(key, format!("{} {DOWN}", self.option(key)), false);
                        div().child(self.list_button(key, button, cx))
                    }
                }
            }
        };
        let words = column()
            .flex_1()
            .min_w_0()
            .child(
                self.label(name, name, cx)
                    .font_weight(BOLD)
                    .text_color(rgb(hue().text_strong)),
            )
            .children(Some(about(name)).filter(|a| !a.is_empty()).map(|a| {
                dim(a)
                    .text_size(px(small()))
                    .line_height(px((small() * 1.45).round()))
            }));
        div()
            .id(SharedString::from(format!("setting {name}")))
            .flex()
            .min_h(px(72.0))
            .py(px(13.0))
            .map(|d| match below {
                true => d.flex_col().gap(px(8.0)),
                false => d.items_center().gap(px(28.0)),
            })
            .child(match below {
                true => words.flex_none(),
                false => words,
            })
            .child(control.flex_none())
            .into_any_element()
    }

    /// A map on which a click fills in the grid locator.
    fn place_finder(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let grid = self.text("Grid locator").trim().to_string();
        let place = Location::from_grid(&grid);
        let usual = match place {
            Some(p) => (crate::atlas::spot(p.latitude, p.longitude), 13.0),
            None => (crate::atlas::spot(48.0, 15.0), 60.0),
        };
        let usual = ((usual.0.0 as f32, usual.0.1 as f32), usual.1);
        let globe = self.tablet.place_globe();
        globe.largest = streets::scale_of(18);
        globe.edges = (-75.0, 255.0);
        let moved = self.is_globe_moved();
        let shown = grid.clone();
        let mut near = false;
        let pieces = match self.globe_scale() {
            Some((area, scale)) => {
                near = Streets::has(scale);
                let center = self.tablet.place_globe().view(area).0;
                self.streets.look(center, scale, area, cx)
            }
            None => Vec::new(),
        };
        let source = match pieces.is_empty() && self.streets.is_away() {
            true => "The streets need the internet",
            false => "\u{a9} OpenStreetMap contributors",
        };
        // Somebody may have typed another place since.
        let pin = self
            .finder
            .chosen
            .clone()
            .filter(|f| locator(f.place) == grid);
        let pin = pin.map(|f| (f.place, f.name));
        let paint = move |b: &mut crate::draw::Brush| {
            crate::atlas::paint(b, &shown, pin.as_ref(), &pieces);
        };
        let map = self
            .globe_view(usual, Vec::new(), |_, _| {}, paint, cx)
            .cursor(gpui::CursorStyle::Crosshair)
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                if let Some(place) = this.clicked_place(event) {
                    this.set_place(place);
                    cx.notify();
                }
            }));
        let zoom = |id: &'static str, label: &'static str, larger: bool, cx: &mut Context<Self>| {
            chip(id, label, false)
                .w(px(38.0))
                .px(px(0.0))
                .bg(rgb(hue().panel))
                .on_click(Self::act(cx, move |s| s.zoom_globe(larger)))
        };
        let buttons = row()
            .absolute()
            .occlude()
            .right(px(12.0))
            .bottom(px(12.0))
            .gap(px(6.0))
            .when(moved && place.is_some(), |d| {
                d.child(
                    chip("to my place", "Show my place", false)
                        .bg(rgb(hue().panel))
                        .on_click(Self::act(cx, Self::show_my_place)),
                )
            })
            .child(zoom("map smaller", "\u{2212}", false, cx))
            .child(zoom("map larger", "+", true, cx));
        let words = match grid.is_empty() {
            true => "No grid locator yet".to_string(),
            false => match place {
                Some(_) => format!("{grid}, {}", self.position_words()),
                None => self.position_words(),
            },
        };
        column()
            .relative()
            .flex_none()
            .rounded(px(12.0))
            .bg(rgb(hue().panel))
            .overflow_hidden()
            .child(
                row()
                    .px(px(26.0))
                    .py(px(14.0))
                    .gap(px(28.0))
                    .child(two_lines(
                        "Find it on the map",
                        "Type your address, or make the map larger until you see your street and click on it.",
                    ))
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(hue().text_soft))
                            .child(words),
                    ),
            )
            .child(self.address_search(cx))
            .child(
                column()
                    .relative()
                    .h(px(MAP_HIGH))
                    .child(map)
                    .when(near, |d| {
                        d.child(
                            div()
                                .id("streets source")
                                .absolute()
                                .occlude()
                                .left(px(12.0))
                                .bottom(px(12.0))
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(rgb(hue().panel))
                                .text_size(px(small()))
                                .text_color(rgb(hue().text_soft))
                                .cursor_pointer()
                                .child(source)
                                .on_click(|_, _, cx| cx.open_url(streets::RIGHTS)),
                        )
                    })
                    .child(buttons),
            )
            .child(corners(12.0, hue().background, None))
            .into_any_element()
    }

    /// Goes back to the address that was chosen, or to the square of the locator in its town.
    pub fn show_my_place(&mut self) {
        let grid = self.text("Grid locator").trim().to_string();
        let Some(place) = Location::from_grid(&grid) else {
            return;
        };
        match &self.finder.chosen {
            Some(found) if locator(found.place) == grid => {
                self.show_on_globe(found.place, streets::scale_of(17));
            }
            _ if grid.len() > 4 => {
                let middle = crate::atlas::spot(place.latitude, place.longitude);
                self.show_on_globe(middle, streets::scale_of(12));
            }
            _ => self.center_globe(),
        }
    }

    /// The field for an address and what was found.
    fn address_search(&self, cx: &mut Context<Self>) -> Div {
        let looking = self.finder.is_looking();
        let label = if looking { "Looking" } else { "Find" };
        let field = row()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(rgb(hue().text_strong))
                    .child(self.field(address::FIND, "Street, number and town", cx)),
            )
            .child(chip("find address", label, true).on_click(Self::act(cx, Self::find_address)));
        let found = self.finder.found.iter().enumerate().map(|(i, found)| {
            row()
                .id(("address", i))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(hue().button)))
                .child(two_lines(found.name.clone(), found.about.clone()))
                .child(dim("Take this").flex_none())
                .on_click(Self::act(cx, move |s| s.choose_address(i)))
        });
        let found: Vec<_> = found.collect();
        let note = match &self.finder.problem {
            Some(problem) => format!("{problem}."),
            None => "Search by Photon, \u{a9} OpenStreetMap contributors. What you type is sent when you \
                     press Find."
                .into(),
        };
        column()
            .flex_none()
            .px(px(26.0))
            .pb(px(14.0))
            .gap(px(8.0))
            .child(field)
            .children(found)
            .child(
                dim(note)
                    .text_size(px(small()))
                    .line_height(px((small() * 1.45).round())),
            )
    }

    pub fn set_place(&mut self, place: (f64, f64)) {
        self.editing = None;
        let grid = locator(place);
        let square = |grid: &str| grid.trim().get(..4).map(str::to_uppercase);
        // The town on the cards would be a wrong one.
        if square(&grid) != square(self.text("Grid locator")) {
            self.texts.insert(crate::cards::OWN[1].0, String::new());
        }
        self.texts.insert("Grid locator", grid);
        self.unsaved = true;
    }

    /// The designs of the QSL card with the own callsign. A click chooses one.
    fn card_designs(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let contact = self.card_contact();
        let chosen = self.card_design();
        let list = if self.window.0 < 1500.0 { 290.0 } else { 380.0 };
        // Menu, list and the gaps on both sides.
        let room = (self.window.0 - 88.0 - list - 84.0).min(WIDE);
        let width = ((room - 52.0 - 32.0) / 3.0 - 6.0).floor();
        let cards = crate::card::designs().into_iter().map(|design| {
            let on = design.name == chosen.name;
            let name = SharedString::from(design.name.clone());
            column()
                .id(SharedString::from(format!("design {name}")))
                .flex_none()
                .gap(px(8.0))
                .cursor_pointer()
                .child(
                    div()
                        .p(px(1.0))
                        .border_2()
                        .border_color(rgb(if on { hue().selected } else { hue().panel }))
                        .child(self.card_in(&design, width, &contact)),
                )
                .child(
                    div()
                        .text_center()
                        .when(on, |d| {
                            d.font_weight(BOLD).text_color(rgb(hue().text_strong))
                        })
                        .child(name.clone()),
                )
                .on_click(Self::act(cx, move |s| s.choose_card(&name)))
        });
        let cards: Vec<_> = cards.collect();
        column()
            .flex_none()
            .px(px(26.0))
            .py(px(14.0))
            .gap(px(14.0))
            .rounded(px(12.0))
            .bg(rgb(hue().panel))
            .child(
                row()
                    .gap(px(14.0))
                    .child(two_lines(
                        "QSL card",
                        "Click the design for your cards. The logbook makes a card from it for each contact.",
                    ).flex_1())
                    .child(
                        pictured("edit card", "edit", "Edit", false)
                            .flex_none()
                            .on_click(Self::act(cx, Self::open_card_editor)),
                    ),
            )
            .child(
                row()
                    .flex_wrap()
                    .items_start()
                    .gap(px(16.0))
                    .children(cards),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_something_only_about_settings_that_exist() {
        let ways = [
            "",
            crate::own::SEVERAL,
            crate::sync::FOLDER,
            crate::sync::SERVER,
        ];
        let there = |name: &str| {
            crate::dialogs::PAGES.iter().any(|page| {
                ways.iter()
                    .any(|way| items(page, way).iter().any(|i| i.0 == name))
            })
        };
        for (name, words) in ABOUT {
            assert!(there(name), "{name}");
            assert!(words.ends_with('.') && words.len() < 80, "{words}");
        }
    }
}
