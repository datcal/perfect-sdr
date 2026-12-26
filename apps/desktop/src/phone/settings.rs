// SPDX-License-Identifier: MPL-2.0

//! One page of the settings as lines that are large enough for a finger. What is on it is the same as everywhere.

use gpui::{AnyElement, Context, Div, div, prelude::*, px, rgb};

use super::kit::*;
use crate::dialogs::{Item, items};
use crate::station::*;
use crate::theme::*;

impl Station {
    /// The page that is opened where a larger screen has the window with the settings.
    pub fn setting_page(&self, cx: &mut Context<Self>) -> Div {
        let way = self.way(self.page);
        let mut content: Vec<AnyElement> = Vec::new();
        for (name, item) in items(self.page, way) {
            match item {
                Item::Heading => content.push(caption(name).into_any_element()),
                Item::Text(empty) => {
                    content.push(self.typing_line(name, name, empty, cx).into_any_element())
                }
                Item::Check => content.push(self.switch_line(name, name, cx)),
                Item::Options => {
                    let key = match name {
                        "Waterfall colors" => "Colors",
                        name => name,
                    };
                    content.push(self.option_line(name, key, cx));
                }
                Item::Slide(slider) => {
                    let value = format!("{:.0} %", self.value(slider));
                    content.push(
                        column()
                            .flex_none()
                            .px(px(SIDES))
                            .pt(px(12.0))
                            .pb(px(4.0))
                            .child(
                                row()
                                    .child(self.label(name, name, cx).flex_1())
                                    .child(dim(value).flex_none()),
                            )
                            .child(row().h(px(HIGH)).child(self.slider(slider, cx)))
                            .into_any_element(),
                    );
                }
                Item::Info(text) => content.push(self.fact_line(name, name, text, cx)),
                Item::State(words, deed) => {
                    let deed = deed(self);
                    content.push(
                        entry(name)
                            .cursor_default()
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .py(px(9.0))
                                    .gap(px(1.0))
                                    .child(self.label(name, name, cx))
                                    .children(
                                        Some(words(self))
                                            .filter(|w| !w.is_empty())
                                            .map(|w| dim(w).text_size(px(14.0))),
                                    ),
                            )
                            .children(deed.map(|(label, run)| {
                                chip(label, label, false).on_click(Self::act(cx, run))
                            }))
                            .into_any_element(),
                    );
                }
                Item::Devices => {
                    content.push(caption(name).into_any_element());
                    let chosen = self.text(name).to_string();
                    let all = self.device_choices(name).into_iter().enumerate();
                    content.extend(all.map(|(i, (id, label))| {
                        Self::tick_line((name, i), label, "", id == chosen)
                            .on_click(Self::act(cx, move |s| s.choose_device(name, id.clone())))
                            .into_any_element()
                    }));
                }
                Item::Callsigns => {
                    content.push(caption(name).into_any_element());
                    content.push(
                        div()
                            .flex_none()
                            .px(px(SIDES))
                            .py(px(8.0))
                            .child(self.callsign_list(cx))
                            .into_any_element(),
                    );
                }
                Item::Corrections => content.extend(self.correction_lines(cx)),
                Item::Level => content.push(
                    column()
                        .flex_none()
                        .px(px(SIDES))
                        .py(px(12.0))
                        .gap(px(8.0))
                        .child(self.label(name, name, cx))
                        .child(self.output_meter())
                        .into_any_element(),
                ),
            }
        }
        let note = self.setting_note();
        if !note.is_empty() {
            content.push(remark(note).into_any_element());
        }
        column()
            .flex_1()
            .min_h_0()
            .child(self.rolls(self.page, div(), content, cx))
    }

    /// How far off each radio is, with a line of buttons below it.
    fn correction_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut lines = vec![caption("Correction").into_any_element()];
        let real = self.radios.iter().filter(|r| r.is_real());
        lines.extend(real.map(|radio| {
            let device = radio.device;
            let now = self.correction(device);
            let steps = [
                ("\u{2212}1", -1.0),
                ("\u{2212}0.1", -0.1),
                ("0", -now),
                ("+0.1", 0.1),
                ("+1", 1.0),
            ];
            let steps = steps.map(|(name, by)| {
                chip((name, device), name, false)
                    .on_click(Self::act(cx, move |s| s.set_correction(device, now + by)))
            });
            column()
                .flex_none()
                .pt(px(8.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(
                    row()
                        .px(px(SIDES))
                        .gap(px(12.0))
                        .child(div().flex_1().min_w_0().truncate().child(radio.name()))
                        .child(bold(format!("{now:.1} ppm")).flex_none()),
                )
                .child(chip_grid(steps.into(), 5))
                .into_any_element()
        }));
        if lines.len() == 1 {
            lines.push(remark("Connect a real radio first").into_any_element());
        }
        lines
    }
}
