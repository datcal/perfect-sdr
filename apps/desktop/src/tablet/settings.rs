// SPDX-License-Identifier: MPL-2.0

//! The settings: all pages on the left, the chosen one beside them.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};

use super::*;
use crate::dialogs::{Item, items};
use crate::phone::tools::SETTINGS;
use crate::{themes, usb};

/// Up to so many choices stand beside each other. More are in a list.
const FEW: usize = 5;

impl Station {
    pub(super) fn settings_screen(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut lines: Vec<AnyElement> = Vec::new();
        for (group, pages) in SETTINGS {
            lines.push(above(group).pt(px(9.0)).into_any_element());
            for (name, page) in pages {
                let (name, page) = (*name, *page);
                let on = self.page == page;
                let value = match page {
                    "Radios" => match self.radios.len() {
                        0 => "None".to_string(),
                        n => format!("{n} connected"),
                    },
                    page => self.setting_value(page),
                };
                lines.push(
                    line()
                        .id(name)
                        .min_h(px(42.0))
                        .py(px(3.0))
                        .cursor_pointer()
                        .when(on, |d| {
                            d.bg(rgb(hue().button))
                                .rounded(px(10.0))
                                .px(px(10.0))
                                .mx(px(-6.0))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(if page == "Radios" {
                                    "Radios and correction"
                                } else {
                                    name
                                }),
                        )
                        .child(dim(format!("{value} {MORE}")).flex_none())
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
            .px(px(6.0))
            .mx(px(-6.0))
            .overflow_y_scroll()
            .children(lines);
        let title = |text: SharedString, size: f32| {
            bold(text)
                .flex_none()
                .text_size(px(size))
                .line_height(px(size * 1.25))
                .text_color(rgb(hue().text_strong))
        };
        let name = SETTINGS
            .iter()
            .flat_map(|g| g.1)
            .find(|p| p.1 == self.page)
            .map_or(self.page, |p| p.0);
        let name = if self.page == "Radios" {
            "Radios and correction"
        } else {
            name
        };
        let content = match self.page {
            "Radios" => self.radio_settings(cx),
            "Display" => self.look_settings(cx),
            page => self.setting_rows(items(page, self.way(page)), cx),
        };
        let note = self.setting_note();
        let page = column()
            .id("settings page")
            .flex_1()
            .min_h_0()
            .gap(px(4.0))
            .overflow_y_scroll()
            .children(content)
            .when(!note.is_empty(), |d| {
                d.child(dim(note).pt(px(10.0)).pb(px(6.0)))
            });
        let page = self.scrolls(self.page, page, cx);
        let width = match self.is_upright() || self.window.0 < 1250.0 {
            true => 300.0,
            false => 330.0,
        };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(12.0))
            .py(px(12.0))
            .gap(px(10.0))
            .child(
                card()
                    .flex_none()
                    .w(px(width))
                    .min_h_0()
                    .gap(px(0.0))
                    .child(title("Settings".into(), 26.0))
                    .child(self.scrolls("settings pages", list, cx)),
            )
            .child(
                card()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .px(px(26.0))
                    .py(px(20.0))
                    .child(title(name.into(), 22.0))
                    .child(page),
            );
        vec![body.into_any_element()]
    }

    fn setting_rows(
        &self,
        items: Vec<(&'static str, Item)>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let rows = items.into_iter().map(|(name, item)| match item {
            Item::Heading => above(name).pt(px(12.0)).into_any_element(),
            Item::Check => self.switch_row(name, name, cx).into_any_element(),
            Item::Text(empty) => div()
                .flex_none()
                .py(px(6.0))
                .max_w(px(460.0))
                .child(self.named_field(name, name, empty, cx))
                .into_any_element(),
            Item::Options => self.option_setting(name, cx),
            Item::Slide(slider) => {
                let value = format!("{:.0} %", self.value(slider));
                self.slide_row(name, slider, value, cx).into_any_element()
            }
            Item::State(words, deed) => line()
                .child(two_lines_with(self.label(name, name, cx), words(self)))
                .children(deed(self).map(|(label, run)| {
                    chip(label, label, false)
                        .h(px(44.0))
                        .on_click(Self::act(cx, run))
                }))
                .into_any_element(),
            Item::Info(text) => line()
                .child(self.label(name, name, cx).flex_1())
                .child(dim(text))
                .into_any_element(),
            Item::Devices => self.wide_setting(name, self.device_list(name, cx), cx),
            Item::Corrections => self.wide_setting(name, self.corrections(cx), cx),
            Item::Level => line()
                .child(self.label(name, name, cx).flex_1())
                .child(self.output_meter())
                .into_any_element(),
        });
        rows.collect()
    }

    fn wide_setting(&self, name: &'static str, control: Div, cx: &mut Context<Self>) -> AnyElement {
        column()
            .flex_none()
            .py(px(8.0))
            .gap(px(8.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(self.label(name, name, cx))
            .child(row().child(control))
            .into_any_element()
    }

    /// A choice: beside each other if there are only a few, otherwise in a list.
    fn option_setting(&self, name: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let key = if name == "Waterfall colors" {
            "Colors"
        } else {
            name
        };
        let all = Self::entries(key);
        let letters: usize = all.iter().map(|o| o.chars().count()).sum();
        if all.len() > FEW || letters > 44 {
            return self.option_row(name, key, cx).into_any_element();
        }
        column()
            .flex_none()
            .py(px(6.0))
            .gap(px(6.0))
            .child(
                self.label(name, name, cx)
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(row().child(self.option_segments(key, cx)))
            .into_any_element()
    }

    // Radios

    fn radio_settings(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        for radio in &self.radios {
            if radio.device == PLAYED {
                continue;
            }
            let device = radio.device;
            let kind = match () {
                () if radio.is_sample() => "Sample signals",
                () if usb::is_address(self.address(device)) => "USB",
                () => "Network",
            };
            let range = radio
                .range()
                .map_or(DEVICES[device].range.to_string(), |(low, high)| {
                    format!("{} to {} MHz", low / 1e6, high / 1e6)
                });
            let about = match radio.problem() {
                Some(problem) => format!("{kind}, {problem}"),
                None => format!("{kind}, {range}, {}", DEVICES[device].can.to_lowercase()),
            };
            rows.push(
                line()
                    .min_h(px(58.0))
                    .child(square(radio.color(), 13.0).rounded(px(3.0)))
                    .child(two_lines(radio.name(), about))
                    .child(
                        chip(("disconnect", device), "Disconnect", false)
                            .h(px(44.0))
                            .on_click(Self::act(cx, move |s| s.disconnect(device))),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(dim("No radio is connected.").py(px(8.0)).into_any_element());
        }
        rows.extend(self.radio_offers(cx));
        rows.push(
            row()
                .flex_none()
                .py(px(10.0))
                .child(
                    chip("add a radio", "", false)
                        .h(px(44.0))
                        .gap(px(8.0))
                        .child(icon("plus", 20.0, hue().text))
                        .child("Add a radio")
                        .on_click(Self::act(cx, |s| s.tablet.open(Sheet::AddRadio))),
                )
                .into_any_element(),
        );
        rows.push(above("When the app starts").pt(px(9.0)).into_any_element());
        rows.extend(self.setting_rows(items("Radios", ""), cx));
        rows
    }

    /// Radios that can be connected with one touch: those that were used before, and the made-up ones.
    fn radio_offers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let used = |address: &str| (0..PLAYED).any(|d| self.address(d) == address);
        let mut rows = Vec::new();
        for (i, stick) in self.sticks.iter().filter(|s| !used(&s.address)).enumerate() {
            let address = stick.address.clone();
            rows.push(
                line()
                    .min_h(px(58.0))
                    .child(square(hue().mark, 13.0).rounded(px(3.0)))
                    .child(two_lines(stick.name.clone(), "USB"))
                    .child(
                        chip(("stick", i), "Connect", false)
                            .h(px(44.0))
                            .on_click(Self::act(cx, move |s| s.connect_address(&address))),
                    )
                    .into_any_element(),
            );
        }
        for (device, known) in DEVICES.iter().enumerate().take(PLAYED) {
            let made_up = known.sample.is_some();
            let address = self.address(device);
            if self.radio(device).is_some()
                || made_up && !self.samples
                || !made_up && address.is_empty()
            {
                continue;
            }
            let (name, about) = match made_up {
                true => (
                    format!("Sample signals, {}", known.name),
                    "To look around without a radio".to_string(),
                ),
                false => (address.to_string(), "Used before".into()),
            };
            rows.push(
                line()
                    .min_h(px(58.0))
                    .child(square(hue().mark, 13.0).rounded(px(3.0)))
                    .child(two_lines(name, about))
                    .child(
                        chip(("connect", device), "Connect", false)
                            .h(px(44.0))
                            .on_click(Self::act(cx, move |s| {
                                s.connect(device);
                                s.tablet.sheet = None;
                            })),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    /// Where the next network radio goes: a place that has no radio, best one without an address.
    fn free_place(&self) -> Option<usize> {
        let free = |d: &usize| self.radio(*d).is_none();
        let places = 0..ADDRESSES.len();
        let empty = places
            .clone()
            .find(|d| free(d) && self.address(*d).is_empty());
        empty.or(places.clone().find(free))
    }

    pub(super) fn add_radio_sheet(&self, cx: &mut Context<Self>) -> Div {
        let head = |connect: Option<Stateful<Div>>, cx: &mut Context<Self>| {
            row()
                .flex_none()
                .gap(px(8.0))
                .child(headline("Add a radio").flex_1())
                .child(
                    chip("cancel", "Cancel", false)
                        .h(px(44.0))
                        .on_click(Self::act(cx, |s| {
                            s.tablet.sheet = None;
                            s.editing = None;
                        })),
                )
                .children(connect)
        };
        // The one that was just tried stays here until it answers.
        let tried = (0..ADDRESSES.len()).find(|d| {
            self.editing == Some(ADDRESSES[*d])
                || self.radio(*d).is_some_and(|r| r.problem().is_some())
        });
        let Some(place) = tried.or(self.free_place()) else {
            return column().child(head(None, cx)).child(dim(
                "Four radios are connected already. Disconnect one of them first.",
            ));
        };
        let connect = chip("connect", "Connect", true)
            .h(px(44.0))
            .on_click(Self::act(cx, move |s| {
                s.editing = None;
                if s.radio(place).is_some() {
                    s.disconnect(place);
                }
                s.connect(place);
                s.tablet.sheet = Some(Sheet::AddRadio);
            }));
        let problem = self.radio(place).and_then(Radio::problem);
        let connected = self.radio(place).is_some() && problem.is_none();
        let words = match (problem, connected) {
            (Some(problem), _) => Some(div().text_color(rgb(hue().transmit_text)).child(format!(
                "{problem}. Check that rtl_tcp is running and the address is right."
            ))),
            (None, true) => Some(div().child("Connected.")),
            _ => None,
        };
        let offers = self.radio_offers(cx);
        column()
            .child(head(Some(connect), cx))
            .child(dim(
                "A network radio is a computer that runs rtl_tcp and is on the same network as this iPad. The port is only \
                 needed if it is not 1234.",
            ))
            .child(self.named_field("Address", ADDRESSES[place], "Such as 192.168.1.20", cx))
            .children(words)
            .when(!offers.is_empty(), |d| {
                d.child(above("Ready to connect")).child(column().children(offers))
            })
    }

    // Appearance

    fn look_settings(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let chosen = self.option("Theme");
        let cards = themes::names().into_iter().map(|name| {
            let look = themes::sample(name);
            let on = name == chosen;
            let bar = |part: f32, color: u32| {
                div()
                    .h(px(4.0))
                    .w(gpui::relative(part))
                    .mb(px(6.0))
                    .bg(rgb(color))
            };
            column()
                .id(name)
                .h(px(104.0))
                .p(px(10.0))
                .justify_end()
                .rounded(px(12.0))
                .border_2()
                .border_color(rgb(if on { hue().selected } else { hue().line }))
                .bg(rgb(look.color.panel))
                .cursor_pointer()
                .child(bar(0.7, look.color.slider))
                .child(bar(0.45, look.radios[0]).mb(px(12.0)))
                .child(
                    bold(name)
                        .truncate()
                        .text_size(px(small()))
                        .text_color(rgb(look.color.text_strong)),
                )
                .on_click(Self::act(cx, move |s| s.set_option("Theme", name)))
        });
        let cards = columns(4, cards.collect::<Vec<_>>());
        let pairs = [
            (
                self.option_row("Smoothing", "Smoothing", cx),
                self.switch_row("Peak hold", "Peak hold", cx),
            ),
            (
                self.option_row("Level range", "Level range", cx),
                self.switch_row("Persistence", "Persistence", cx),
            ),
            (
                self.option_row("Speed", "Speed", cx),
                self.switch_row("Signal names", "Signal names", cx),
            ),
            (
                self.option_row("Bandwidth", "Bandwidth", cx),
                self.switch_row("Band plan", "Band plan", cx),
            ),
            (
                self.option_row("Resolution", "Resolution", cx),
                self.switch_row("Level scale", "Level scale", cx),
            ),
            (
                self.option_row("Window", "Window", cx),
                self.switch_row("Navigator", "Navigator", cx),
            ),
        ];
        let pairs = pairs.into_iter().map(|(left, right)| {
            row()
                .flex_none()
                .items_stretch()
                .gap(px(40.0))
                .child(left.flex_1().min_w_0())
                .child(right.flex_1().min_w_0())
        });
        vec![
            row()
                .flex_none()
                .justify_between()
                .child(
                    self.label("Theme", "Theme", cx)
                        .text_color(rgb(hue().text_dim)),
                )
                .child(
                    chip("theme folder", "Open theme folder", false)
                        .on_click(Self::act(cx, |s| s.open_themes = true)),
                )
                .into_any_element(),
            cards.into_any_element(),
            above("Signal").pt(px(12.0)).into_any_element(),
            self.option_chips("Signal display", cx).into_any_element(),
            above("Waterfall").pt(px(8.0)).into_any_element(),
            self.option_chips("Colors", cx).into_any_element(),
            column()
                .flex_none()
                .pt(px(6.0))
                .children(pairs)
                .into_any_element(),
            self.switch_row("3D waterfall", "3D view", cx)
                .into_any_element(),
            above("My layouts").pt(px(10.0)).into_any_element(),
            self.layout_list(cx).px(px(0.0)).into_any_element(),
        ]
    }
}

/// A name with an info button, and something smaller below it.
fn two_lines_with(name: Div, about: String) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .child(name)
        .when(!about.is_empty(), |d| {
            d.child(dim(about).text_size(px(small())).line_height(px(18.0)))
        })
}
