// SPDX-License-Identifier: MPL-2.0

//! What stands beside the spectrum: the memories and the transmit controls. Transmitting is an
//! example so far, and says so. The SSTV picture is in `sstv.rs`.

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px, rgb};

use crate::borders::Part;
use crate::records::Ask;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

/// Rows of buttons of which one is chosen, and what is on them. The first is chosen at the start.
pub const CHOICES: [(&str, &[&str]); 3] = [
    ("Card design", &["Waterfall", "Orbit", "Plain"]),
    ("Picture mode", &crate::sstv::MODES),
    ("Group", &GROUPS),
];

/// The kinds of memories; the first shows them all.
pub const GROUPS: [&str; 5] = ["All", "Satellites", "Repeaters", "Broadcast", "Other"];

fn right(text: impl Into<SharedString>) -> Div {
    row().justify_end().child(text.into())
}

/// What can be chosen for one of them.
pub fn choices(name: &str) -> &'static [&'static str] {
    CHOICES.iter().find(|c| c.0 == name).map_or(&[], |c| c.1)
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
        self.scrolls(
            id,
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
                ),
            cx,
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
                .h(px(tap(28.0)))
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
