// SPDX-License-Identifier: MPL-2.0

//! The list of satellites on a computer, how one is added to it, and the menus above it.

use gpui::{Context, Div, div, prelude::*, px, rgb};

use super::satellites::wait;
use super::*;
use crate::catalog::{self, Entry};
use crate::orbit::{self, Outlook, SATELLITES};
use crate::passes;
use crate::qo100;
use crate::windows::Module;

/// So many satellites are offered at once. Whoever looks for another one types more of its name.
const OFFERED: usize = 40;

/// The window has room for the passes beside the numbers below the map.
const ROOMY: f32 = 1700.0;

impl Station {
    pub(super) fn is_roomy(&self) -> bool {
        self.window.0 >= ROOMY
    }

    /// The left side of the screen: the satellites, and the passes if there is no room for them elsewhere.
    pub(super) fn satellite_side(&self, cx: &mut Context<Self>) -> Div {
        let passes = (!self.is_roomy()).then(|| self.pass_list(cx).flex_1());
        column()
            .size_full()
            .gap(px(8.0))
            .child(self.satellite_list(cx).flex_1())
            .children(passes)
    }

    /// Every satellite, whether it comes by soon or not.
    fn satellite_list(&self, cx: &mut Context<Self>) -> Div {
        let now = now();
        let wanted = self.satellites_wanted();
        let rows: Vec<_> = wanted
            .iter()
            .map(|&i| {
                let chosen = i == self.tracked;
                let (about, left) = match self.sky.outlook(i, now) {
                    Outlook::Pass(p) if p.rise <= now => (
                        format!("In view, up to {:.0}°", p.highest),
                        format!("{} left", wait(p.set - now)),
                    ),
                    Outlook::Pass(p) => {
                        (format!("Next up to {:.0}°", p.highest), wait(p.rise - now))
                    }
                    Outlook::Fixed(true) => ("Always in view".into(), String::new()),
                    Outlook::Fixed(false) => ("Never in view".into(), String::new()),
                    Outlook::NoLocation => ("Your location is missing".into(), String::new()),
                    Outlook::NoData => (self.orbit_note(i), String::new()),
                    Outlook::Never => ("No pass in ten days".into(), String::new()),
                };
                line()
                    .id(("satellite", i))
                    .cursor_pointer()
                    .px(px(9.0))
                    .when(chosen, |d| d.bg(rgb(hue().button)).rounded(px(7.0)))
                    .child(two_lines(SATELLITES[i].name, about))
                    .child(dim(left).flex_none())
                    .when(qo100::is_it(i), |d| d.child(dim(MORE).flex_none()))
                    // Only at the chosen one, so that nobody hits it by mistake.
                    .when(chosen, |d| {
                        d.child(close("take out").on_click(cx.listener(
                            move |s, _: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                s.remove_satellite(i);
                                cx.notify();
                            },
                        )))
                    })
                    .on_click(Self::act(cx, move |s| {
                        if qo100::is_it(i) {
                            // Where it goes back to.
                            s.tablet.before = Some(s.tracked).filter(|t| !qo100::is_it(*t));
                        }
                        s.track(i);
                        s.tablet.ahead = false;
                    }))
            })
            .collect();
        let none = rows
            .is_empty()
            .then(|| dim("No satellite is in the list.").py(px(8.0)));
        let list = column()
            .id("satellites")
            .pr(px(8.0))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(rows)
            .children(none);
        let open = self.tablet.sheet == Some(Sheet::AddSatellite);
        let add = chip("add satellite", "+ Add satellite", open);
        let add = self
            .opens("add satellite", add)
            .on_click(Self::act(cx, move |s| match open {
                true => s.tablet.sheet = None,
                false => s.look_for_satellite(),
            }));
        card()
            .min_h_0()
            .pt(px(8.0))
            .pb(px(4.0))
            .gap(px(4.0))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(above(format!("{} satellites", wanted.len())))
                    .child(add),
            )
            .child(self.scrolls("satellites", list, cx))
    }

    /// The passes of the next hours, as a picture and as a table.
    pub(super) fn passes_card(&self, cx: &mut Context<Self>) -> AnyElement {
        self.or_away(
            Module::Passes,
            |s, cx| {
                let shown = s.passes_shown();
                let count = match shown.len() {
                    1 => "1 pass".to_string(),
                    n => format!("{n} passes"),
                };
                let content = match shown.is_empty() {
                    true => column().p(px(14.0)).child(s.pass_help(cx)),
                    false => column()
                        .flex_1()
                        .min_h_0()
                        .child(s.timeline(&shown, cx))
                        .child(s.pass_table(&shown, cx)),
                };
                card()
                    .size_full()
                    .min_h_0()
                    .p(px(10.0))
                    .gap(px(6.0))
                    .child(
                        row()
                            .flex_none()
                            .gap(px(10.0))
                            .child(headline(format!("Next {} hours", s.hours())))
                            .children(s.info("Pass timeline", cx))
                            .child(dim(count).flex_1())
                            .children(s.out_button(Module::Passes, cx)),
                    )
                    .child(content)
                    .into_any_element()
            },
            cx,
        )
    }

    /// The buttons at the top, each with a menu.
    pub(super) fn satellite_menus(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let menu = |key: &'static str, name: &'static str, sheet, cx: &mut Context<Self>| {
            let open = self.tablet.sheet == Some(sheet);
            self.sheet_button(key, sheet, pill(key, format!("{name} {DOWN}"), open), cx)
                .into_any_element()
        };
        vec![
            menu("follows", "Radio follows", Sheet::Follows, cx),
            menu("passes", "Passes", Sheet::Passes, cx),
            menu("pass recording", "Recording", Sheet::PassRecording, cx),
            menu("orbits", "Orbit data", Sheet::Orbits, cx),
            menu("on map", "On the map", Sheet::OnMap, cx),
        ]
    }

    /// A line that does something and closes the menu.
    fn deed(
        name: &'static str,
        picture: &'static str,
        run: fn(&mut Self),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        line()
            .id(name)
            .cursor_pointer()
            .child(icon(picture, 17.0, hue().text))
            .child(div().flex_1().child(name))
            .on_click(Self::act(cx, move |s| {
                s.tablet.sheet = None;
                run(s)
            }))
    }

    pub(super) fn follows_sheet(&self, cx: &mut Context<Self>) -> Div {
        column().child(self.sheet_head("Radio follows", cx)).child(
            column()
                .child(self.switch_row("Doppler shift", "Doppler", cx))
                .child(self.switch_row("Tune when it rises", "Follow receive", cx))
                .child(
                    self.switch_row("Show where to send", "Follow send", cx)
                        .border_b_0(),
                ),
        )
    }

    pub(super) fn pass_recording_sheet(&self, cx: &mut Context<Self>) -> Div {
        column().child(self.sheet_head("Recording", cx)).child(
            column()
                .child(self.switch_row("Record every pass", passes::EVERY, cx))
                .child(self.option_row("Record as", passes::RECORD_AS, cx))
                .child(self.switch_row("Record audio now", "Record audio", cx))
                .child(self.switch_row("Record spectrum now", "Record spectrum", cx))
                .child(Self::deed(
                    "Recordings",
                    "folder",
                    |s| s.open_recordings = true,
                    cx,
                ))
                .child(
                    Self::deed("Decode SSTV", "sstv", |s| s.show(Screen::Sstv), cx).border_b_0(),
                ),
        )
    }

    pub(super) fn orbits_sheet(&self, cx: &mut Context<Self>) -> Div {
        let update = line()
            .child(two_lines("Orbits", self.orbit_note(self.tracked)))
            .child(chip("update", "Update", false).on_click(Self::act(cx, Self::update_orbits)));
        column().child(self.sheet_head("Orbit data", cx)).child(
            column()
                .child(update)
                .child(above("Groups in the list").pt(px(8.0)))
                .child(self.switch_row("Amateur", "List of amateur satellites", cx))
                .child(self.switch_row("CubeSats", orbit::CUBESATS, cx))
                .child(self.switch_row("Weather", "List of weather satellites", cx))
                .child(self.switch_row("Stations", "List of space stations", cx))
                .child(
                    Self::deed("Options", "dsp", |s| s.open_settings("Satellites"), cx)
                        .border_b_0(),
                ),
        )
    }

    /// Opens the box to add a satellite, ready to type.
    pub fn look_for_satellite(&mut self) {
        self.show(Screen::Satellites);
        self.tablet.sheet = Some(Sheet::AddSatellite);
        self.texts.insert(catalog::FIND, String::new());
        self.edit(catalog::FIND);
    }

    /// Finds a satellite by its name and adds it.
    pub(super) fn add_satellite_sheet(&self, cx: &mut Context<Self>) -> Div {
        let text = self.text(catalog::FIND).trim();
        let found = self.satellites_to_add(text);
        let more = found.len().saturating_sub(OFFERED);
        let note = match () {
            _ if self.catalog.is_loading() && !text.is_empty() => {
                Some("Loading the names of all satellites.".to_string())
            }
            _ if let Some(problem) = &self.catalog.problem => {
                Some(format!("The names could not be loaded. {problem}."))
            }
            _ if text.is_empty() && found.is_empty() => {
                Some("Type a name such as AO-91, or a catalog number.".into())
            }
            _ if found.is_empty() => Some(format!("No satellite is called {text}.")),
            _ if more > 0 => Some(format!("{more} more. Type more of the name.")),
            _ => None,
        };
        let rows = found.into_iter().take(OFFERED).map(|entry| {
            let number = entry.number;
            let there = (0..SATELLITES.len())
                .any(|i| SATELLITES[i].number == number && self.has_satellite(i));
            let about = match entry.others.is_empty() {
                true => format!("Number {number}"),
                false => format!("Number {number}, {}", entry.others),
            };
            line()
                .id(("found", number as usize))
                .child(two_lines(entry.name.clone(), about))
                .child(match () {
                    _ if there => dim("In the list").flex_none().into_any_element(),
                    _ if self.catalog.is_adding(number) => {
                        dim("Adding").flex_none().into_any_element()
                    }
                    _ => {
                        let entry: Entry = entry;
                        chip("add", "Add", false)
                            .on_click(Self::act(cx, move |s| s.add_satellite(&entry)))
                            .into_any_element()
                    }
                })
        });
        let rows: Vec<_> = rows.collect();
        column()
            .child(self.sheet_head("Add satellite", cx))
            .child(self.named_field("Name or number", catalog::FIND, "Such as AO-91", cx))
            .when(text.is_empty(), |d| {
                d.child(above("Known and not in the list"))
            })
            .child(column().children(rows))
            .children(note.map(|n| dim(n).whitespace_normal()))
            .child(dim("Names and frequencies: SatNOGS DB, CC BY-SA 4.0").text_size(px(small())))
    }
}
