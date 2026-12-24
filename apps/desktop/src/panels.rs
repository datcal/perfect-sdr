// SPDX-License-Identifier: MPL-2.0

//! What stands beside the spectrum: the memories and the transmit controls. Transmitting is an
//! example so far, and says so. The SSTV picture is in `sstv.rs`.

use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, prelude::*, px, relative, rgb};

use crate::borders::Part;
use crate::records::Ask;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

/// Rows of buttons of which one is chosen, and what is on them. The first is chosen at the start.
pub const CHOICES: [(&str, &[&str]); 4] = [
    ("Card design", &["Waterfall", "Orbit", "Plain"]),
    ("Picture mode", &crate::sstv::MODES),
    ("Send through", &["Pluto+", "UV-5R by cable"]),
    ("Group", &GROUPS),
];

/// The kinds of memories; the first shows them all.
pub const GROUPS: [&str; 5] = ["All", "Satellites", "Repeaters", "Broadcast", "Other"];

fn right(text: impl Into<SharedString>) -> Div {
    row().justify_end().child(text.into())
}

impl Station {
    /// The frame of a part at the right edge, with a line above it that says what it is.
    pub fn side(
        &self,
        id: &'static str,
        part: Part,
        note: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        column()
            .id(id)
            .flex_none()
            .w(px(self.extent(part)))
            .bg(rgb(hue().panel))
            .overflow_y_scroll()
            .px(px(12.0))
            .py(px(10.0))
            .gap(px(9.0))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .gap(px(8.0))
                    .text_size(px(small()))
                    .line_height(px(15.0))
                    .text_color(rgb(hue().text_soft))
                    .child(div().min_w_0().child(note.into()))
                    .children(Module::at(part).and_then(|m| self.out_button(m, cx))),
            )
    }

    pub fn choice(&self, name: &'static str) -> usize {
        self.choices.get(name).copied().unwrap_or(0)
    }

    pub fn set_choice(&mut self, name: &'static str, choice: usize) {
        self.choices.insert(name, choice);
        self.unsaved = true;
        self.sync();
    }

    /// Buttons of which one is chosen.
    pub fn choose(&self, name: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let labels = CHOICES
            .iter()
            .find(|c| c.0 == name)
            .map_or(&[][..], |c| c.1);
        let chosen = self.choice(name);
        let buttons: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                button(*label, *label, i == chosen)
                    .on_click(Self::act(cx, move |s| s.set_choice(name, i)))
            })
            .collect();
        row()
            .id(name)
            .flex_none()
            .flex_wrap()
            .gap(px(5.0))
            .children(buttons)
    }

    /// The lock, the large button and the words below it. There is no code that sends anything. `refused` tells why
    /// nobody may send here.
    pub fn send_lock(
        &self,
        refused: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let siren = self.siren_words();
        let (allowed, sending) = (self.is_on("Allow transmitting"), self.transmitting);
        let locked = !sending && !(allowed && refused.is_none() && siren.is_none());
        let (label, back) = match (sending, locked) {
            (true, _) => ("Stop transmitting", hue().transmit),
            (_, true) => ("Locked", hue().section),
            _ => ("Transmit", hue().transmit_ready),
        };
        let hint = siren.or(refused).unwrap_or(match allowed {
            true => "Press to start, press again to stop.",
            false => "Allow transmitting first.",
        });
        vec![
            row()
                .flex_none()
                .gap(px(3.0))
                .child(
                    row()
                        .id("allow")
                        .gap(px(8.0))
                        .cursor_pointer()
                        .child(checkbox("allow box", allowed))
                        .child("Allow transmitting")
                        .on_click(Self::act(cx, |s| {
                            s.toggle("Allow transmitting");
                            s.transmitting = false;
                        })),
                )
                .children(self.info("Allow transmitting", cx))
                .into_any_element(),
            div()
                .id("transmit")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(72.0))
                .rounded(px(theme().radius))
                .bg(rgb(back))
                .text_color(rgb(if locked {
                    hue().text_faint
                } else {
                    hue().text_strong
                }))
                .text_size(px(18.0))
                .font_weight(MEDIUM)
                .child(label)
                .when(!locked, |d| {
                    d.cursor_pointer().on_click(Self::act(cx, |s| {
                        s.transmitting = !s.transmitting;
                        s.transponder.sends_from = Some(s.place());
                    }))
                })
                .into_any_element(),
            self.label(hint, "Transmit button", cx)
                .flex_none()
                .text_color(rgb(hue().text_dim))
                .into_any_element(),
        ]
    }

    /// Shows how transmitting will look.
    pub fn transmit(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let through = self.qo100_send();
        let hz = match through {
            Some(Ok(uplink)) => uplink,
            _ => self.receiver().map_or(0.0, |r| r.frequency),
        };
        let refused = match through {
            Some(result) => result.err(),
            None if (144e6..=146e6).contains(&hz) || (430e6..=440e6).contains(&hz) => None,
            None => Some("Tune to a ham band first."),
        };
        let ham = refused.is_none();
        let sending = self.transmitting;
        let power = self.value(Slider::Power);
        let output = if sending { power / 100.0 } else { 0.0 };
        self.side(
            "transmit controls",
            Part::Transmit,
            "Preview. Nothing is sent.",
            cx,
        )
        .child(
            row()
                .flex_none()
                .justify_between()
                .child(
                    div()
                        .text_size(px(20.0))
                        .line_height(px(26.0))
                        .font_weight(MEDIUM)
                        .child(format!("{} MHz", mhz(hz))),
                )
                .child(dim(if ham {
                    "Inside a ham band"
                } else {
                    "Outside the ham bands"
                })),
        )
        .child(self.title("Send through", "Send through", cx))
        .child(self.choose("Send through", cx))
        .child(rule())
        .children(self.send_lock(refused, cx))
        .child(rule())
        .child(
            column()
                .flex_none()
                .child(self.slider_row("Power", Slider::Power, format!("{power:.0}%"), cx))
                .child(self.slider_row(
                    "Mic gain",
                    Slider::Microphone,
                    format!("{:.0}%", self.value(Slider::Microphone)),
                    cx,
                ))
                .child(
                    row()
                        .h(px(26.0))
                        .gap(px(10.0))
                        .child(
                            div()
                                .w(px(92.0))
                                .flex_none()
                                .child(self.label("Output", "Output", cx)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h(px(9.0))
                                .bg(rgb(hue().well))
                                .child(div().h_full().w(relative(output)).bg(rgb(hue().transmit))),
                        )
                        .child(
                            right(if sending {
                                format!("{power:.0}%")
                            } else {
                                "Off".into()
                            })
                            .w(px(62.0))
                            .text_color(rgb(hue().text_soft)),
                        ),
                ),
        )
    }

    pub fn memory_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let group = GROUPS[self.choice("Group")];
        let tuned = self.receiver().map(|r| r.frequency);
        let line = |name: Div, mode: Div, hz: Div| {
            row()
                .w_full()
                .px(px(6.0))
                .child(name.flex_1())
                .child(mode.w(px(70.0)))
                .child(hz.w(px(90.0)))
        };
        let head = line(
            self.label("Name", "Memory list", cx),
            div().child("Mode"),
            right("Frequency"),
        );
        let rows: Vec<_> = self
            .memories
            .iter()
            .enumerate()
            .filter(|(_, m)| group == "All" || m.group == group)
            .map(|(i, m)| {
                line(
                    div().min_w_0().truncate().child(m.name.clone()),
                    div().child(m.mode.label()),
                    right(mhz(m.frequency)),
                )
                .id(("memory", i))
                .h(px(28.0))
                .border_t_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .when(tuned == Some(m.frequency), |d| {
                    d.bg(rgb(hue().row_selected))
                })
                .on_click(Self::act(cx, move |s| s.select_memory(i)))
            })
            .collect();
        self.side("memories", Part::Memories, "Your saved frequencies", cx)
            .child(self.title("Show", "Memory groups", cx))
            .child(self.choose("Group", cx))
            .child(
                column()
                    .flex_none()
                    .child(head.h(px(26.0)).text_color(rgb(hue().text_dim)))
                    .children(rows),
            )
            .child(
                row()
                    .flex_none()
                    .gap(px(4.0))
                    .child(
                        button("save", "Save current frequency", false)
                            .on_click(Self::act(cx, Self::save_memory)),
                    )
                    .children(self.info("Save current frequency", cx)),
            )
            .children(self.selected_memory().map(|m| {
                let id = m.id.clone();
                column()
                    .flex_none()
                    .gap(px(6.0))
                    .child(rule())
                    .child(self.title("Selected memory", "Selected memory", cx))
                    .child(
                        row()
                            .gap(px(5.0))
                            .child(div().flex_1().child(self.field("Memory name", "Name", cx)))
                            .child(
                                button("rename", "Rename", false)
                                    .on_click(Self::act(cx, Self::rename_memory)),
                            )
                            .child(
                                button("delete", "Delete", false)
                                    .on_click(Self::act(cx, move |s| {
                                        s.ask(Ask::DeleteMemory(id.clone()))
                                    })),
                            ),
                    )
            }))
    }
}
