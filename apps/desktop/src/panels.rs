// SPDX-License-Identifier: MPL-2.0

//! What stands beside the spectrum: the memories, the SSTV picture and the transmit controls. All of it is an example
//! so far, and says so.

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px, relative, rgb, rgba};

use crate::borders::Part;
use crate::draw::{Brush, bend, drawing};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

pub fn sample_memories() -> Vec<(String, f64, Mode, &'static str)> {
    [
        ("ISS voice", 145.8e6, Mode::Nfm, "Satellites"),
        ("ISS repeater", 437.8e6, Mode::Nfm, "Satellites"),
        ("APRS from the ISS", 145.825e6, Mode::Nfm, "Satellites"),
        ("SO-50", 436.795e6, Mode::Nfm, "Satellites"),
        ("Repeater output", 145.65e6, Mode::Nfm, "Repeaters"),
        ("2 m FM calling", 145.5e6, Mode::Nfm, "Repeaters"),
        ("70 cm FM calling", 433.5e6, Mode::Nfm, "Repeaters"),
        ("Local FM station", 100.0e6, Mode::Wfm, "Broadcast"),
    ]
    .map(|(name, hz, mode, group)| (name.to_string(), hz, mode, group))
    .into()
}

/// The memories on the buttons of the ribbon.
pub fn sample_slots() -> Vec<(String, f64, Mode)> {
    [
        ("ISS voice", 145.8e6, Mode::Nfm),
        ("ISS repeater", 437.8e6, Mode::Nfm),
        ("SO-50", 436.795e6, Mode::Nfm),
        ("2 m calling", 145.5e6, Mode::Nfm),
        ("70 cm calling", 433.5e6, Mode::Nfm),
        ("Repeater", 145.65e6, Mode::Nfm),
        ("Meteor-M2 4", 137.9e6, Mode::Nfm),
        ("Local FM", 100.0e6, Mode::Wfm),
        ("Air emergency", 121.5e6, Mode::Am),
        ("40 m", 7.1e6, Mode::Lsb),
    ]
    .map(|(name, hz, mode)| (name.to_string(), hz, mode))
    .into()
}

/// A picture as it could come from the space station, 640 by 496, received down to `line`.
fn sample_picture(b: &mut Brush, line: f32) {
    b.rect(0.0, 0.0, 640.0, 496.0, rgb(0x060a18));
    for i in 0..90 {
        let light = 0.3 + (i % 7) as f32 / 10.0;
        b.rect(
            (i * 197 % 640) as f32,
            (i * 83 % 330) as f32,
            2.0,
            2.0,
            gpui::white().opacity(light),
        );
    }
    for r in 0..13 {
        let light = 0.5 - r as f32 * 0.038;
        let radius = 762.0 + r as f32 * 6.0;
        b.ellipse(
            (320.0, 1130.0),
            (radius, radius),
            0.0,
            Some(6.0 * b.scale),
            gpui::Hsla::from(rgb(0x5ab4ff)).opacity(light),
        );
    }
    b.ellipse((320.0, 1130.0), (760.0, 760.0), 0.0, None, rgb(0x1d5f9e));
    b.ellipse((190.0, 440.0), (130.0, 34.0), -0.2, None, rgb(0x3d8a5a));
    b.ellipse((440.0, 420.0), (120.0, 12.0), 0.1, None, rgb(0xe8eef4));
    b.ellipse((330.0, 470.0), (160.0, 10.0), 0.0, None, rgb(0xe8eef4));
    let (sin, cos) = (-0.25f32).sin_cos();
    let mut part = |x: f32, y: f32, w: f32, h: f32, color: u32| {
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
        b.shape(
            &corners.map(|(x, y)| (330.0 + x * cos - y * sin, 190.0 + x * sin + y * cos)),
            None,
            rgb(color),
        );
    };
    for x in [-190.0, -140.0, 100.0, 150.0] {
        part(x, -86.0, 40.0, 76.0, 0xc98a2e);
        part(x, 10.0, 40.0, 76.0, 0xc98a2e);
    }
    part(-195.0, -6.0, 390.0, 12.0, 0xd6dce3);
    part(-46.0, -20.0, 92.0, 40.0, 0xd6dce3);
    part(-14.0, -60.0, 28.0, 120.0, 0xd6dce3);
    for i in 0..150 {
        b.rect(
            (i * 271 % 640) as f32,
            (i * 113) as f32 % line,
            10.0,
            1.0,
            rgba(0xffffff33),
        );
    }
    b.rect(0.0, line, 640.0, 500.0 - line, rgb(0x0c0c0c));
    b.rect(0.0, line, 640.0, 2.0, rgb(0xffffff));
}

fn right(text: impl Into<SharedString>) -> Div {
    row().justify_end().child(text.into())
}

impl Station {
    /// The frame of a part at the right edge, with a line that says what is only an example.
    fn side(
        &self,
        id: &'static str,
        part: Part,
        note: &'static str,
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
                    .child(div().min_w_0().child(note))
                    .children(Module::at(part).and_then(|m| self.out_button(m, cx))),
            )
    }

    pub fn choice(&self, name: &'static str) -> usize {
        self.choices.get(name).copied().unwrap_or(0)
    }

    /// Buttons of which one is chosen.
    pub fn choose(
        &self,
        name: &'static str,
        labels: &[&'static str],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let chosen = self.choice(name);
        let buttons: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                button(*label, *label, i == chosen).on_click(Self::act(cx, move |s| {
                    s.choices.insert(name, i);
                }))
            })
            .collect();
        row()
            .id(name)
            .flex_none()
            .flex_wrap()
            .gap(px(5.0))
            .children(buttons)
    }

    pub fn sstv(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let line = 40 + (268 + self.ticks as usize / 5) % 456;
        let inner = self.extent(Part::Picture) - 24.0;
        let picture = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(inner * 0.775))
            .overflow_hidden()
            .child(drawing(640.0, move |b| sample_picture(b, line as f32)))
            .child(
                div()
                    .absolute()
                    .left(px(19.0))
                    .top(px(16.0))
                    .text_size(px(25.0))
                    .line_height(px(30.0))
                    .font_weight(BOLD)
                    .child("SAMPLE PICTURE"),
            );
        let progress = div().flex_none().h(px(3.0)).bg(rgb(hue().well)).child(
            div()
                .h_full()
                .w(relative(line as f32 / 496.0))
                .bg(rgb(hue().slider)),
        );
        let saved = [
            ("21:04", 0x3a3a3a, 0xb9b9b9),
            ("19:28", 0x4a2416, 0xe8a04a),
            ("19:26", 0x1f3326, 0xc9d8b8),
        ];
        let saved = saved
            .into_iter()
            .enumerate()
            .map(|(i, (time, back, front))| {
                let picture = drawing(64.0, move |b| {
                    b.rect(0.0, 0.0, 64.0, 50.0, rgb(back));
                    let points = match i {
                        0 => [
                            bend((0.0, 34.0), (32.0, 18.0), (64.0, 34.0)),
                            vec![(64.0, 50.0), (0.0, 50.0)],
                        ]
                        .concat(),
                        1 => vec![(20.0, 10.0), (44.0, 10.0), (44.0, 34.0), (20.0, 34.0)],
                        _ => vec![
                            (0.0, 40.0),
                            (20.0, 16.0),
                            (34.0, 32.0),
                            (46.0, 22.0),
                            (64.0, 40.0),
                            (64.0, 50.0),
                            (0.0, 50.0),
                        ],
                    };
                    b.shape(&points, None, rgb(front));
                });
                column()
                    .flex_1()
                    .child(
                        div()
                            .w_full()
                            .h(px((inner - 12.0) / 3.0 * 0.764))
                            .child(picture),
                    )
                    .child(dim(time))
            });
        let done = self.is_on("Picture saved");
        self.side(
            "sstv",
            Part::Picture,
            "Sample picture, not decoded from the signal",
            cx,
        )
        .child(
            row()
                .flex_none()
                .justify_between()
                .child(self.title("Receiving PD120", "SSTV picture", cx))
                .child(dim(format!("Line {line} of 496"))),
        )
        .child(picture)
        .child(progress)
        .child(
            row()
                .flex_none()
                .gap(px(5.0))
                .child(
                    button("save", if done { "Saved" } else { "Save picture" }, done).on_click(
                        Self::act(cx, |s| {
                            s.on.insert("Picture saved");
                        }),
                    ),
                )
                .child(
                    button("add", "Add to logbook", false)
                        .on_click(Self::act(cx, |s| s.show(Screen::Logbook))),
                ),
        )
        .child(rule())
        .child(self.title("Picture mode", "Picture mode", cx))
        .child(self.choose(
            "Picture mode",
            &["Auto", "PD120", "Robot 36", "Martin 1", "Scottie 1"],
            cx,
        ))
        .child(rule())
        .child(self.title("Saved pictures", "Saved pictures", cx))
        .child(row().flex_none().gap(px(6.0)).children(saved))
    }

    /// Shows how transmitting will look. There is no code that sends anything.
    pub fn transmit(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let hz = self.receiver().map_or(0.0, |r| r.frequency);
        let ham = (144e6..=146e6).contains(&hz) || (430e6..=440e6).contains(&hz);
        let (allowed, sending) = (self.is_on("Allow transmitting"), self.transmitting);
        let locked = !sending && !(allowed && ham);
        let (label, back) = match (sending, locked) {
            (true, _) => ("Stop transmitting", hue().transmit),
            (_, true) => ("Locked", hue().section),
            _ => ("Transmit", hue().transmit_ready),
        };
        let hint = match (ham, allowed) {
            (false, _) => "Tune to a ham band first.",
            (_, true) => "Press to start, press again to stop.",
            _ => "Allow transmitting first.",
        };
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
        .child(self.choose("Send through", &["Pluto+", "UV-5R by cable"], cx))
        .child(rule())
        .child(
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
                .children(self.info("Allow transmitting", cx)),
        )
        .child(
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
                    d.cursor_pointer()
                        .on_click(Self::act(cx, |s| s.transmitting = !s.transmitting))
                }),
        )
        .child(
            self.label(hint, "Transmit button", cx)
                .flex_none()
                .text_color(rgb(hue().text_dim)),
        )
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
        const GROUPS: [&str; 4] = ["All", "Satellites", "Repeaters", "Broadcast"];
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
            .filter(|(_, m)| group == "All" || m.3 == group)
            .map(|(i, (name, hz, mode, _))| {
                let (hz, mode) = (*hz, *mode);
                line(
                    div().child(name.clone()),
                    div().child(mode.label()),
                    right(mhz(hz)),
                )
                .id(("memory", i))
                .h(px(28.0))
                .border_t_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .when(tuned == Some(hz), |d| d.bg(rgb(hue().row_selected)))
                .on_click(Self::act(cx, move |s| {
                    s.jump(hz);
                    s.set_mode(mode);
                }))
            })
            .collect();
        self.side(
            "memories",
            Part::Memories,
            "Sample entries. New ones are not kept yet.",
            cx,
        )
        .child(self.title("Show", "Memory groups", cx))
        .child(self.choose("Group", &GROUPS, cx))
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
                    button("save", "Save current frequency", false).on_click(Self::act(cx, |s| {
                        if let Some((hz, mode)) = s.receiver().map(|r| (r.frequency, r.mode)) {
                            let number = s.memories.iter().filter(|m| m.3 == "Other").count() + 1;
                            s.memories
                                .push((format!("Saved {number}"), hz, mode, "Other"));
                        }
                    })),
                )
                .children(self.info("Save current frequency", cx)),
        )
    }
}
