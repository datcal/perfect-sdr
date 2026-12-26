// SPDX-License-Identifier: MPL-2.0

//! What only a computer has: the Listen screen with the receiver at the left, whose values open in place, and what
//! belongs to windows.

use gpui::{Context, Div, MouseButton, div, prelude::*, px, rgb};

use super::*;
use crate::borders::{Border, Part};
use crate::ribbon::{AMATEUR, SERVICES};
use crate::screen::{khz, mhz};
use crate::windows::Module;

/// The button on the pane of each radio, as an opener.
pub const PANES: [&str; 12] = [
    "pane 0", "pane 1", "pane 2", "pane 3", "pane 4", "pane 5", "pane 6", "pane 7", "pane 8",
    "pane 9", "pane 10", "pane 11",
];

impl Station {
    pub(super) fn listen_desk(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self.listen_desk_head(cx).into_any_element();
        let receiver = self.has_receiver_part().then(|| {
            [
                self.receiver_card(cx).into_any_element(),
                self.border(Border::Part(Part::Controls), cx)
                    .into_any_element(),
            ]
        });
        let table = (self.is_on("Receivers") && !self.is_out(Module::Receivers)).then(|| {
            let table = self.table(cx);
            column()
                .flex_none()
                .child(self.border(Border::Part(Part::Receivers), cx))
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .child(table)
                        .child(rounded_off(tight(12.0), None)),
                )
        });
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(10.0))
            .pb(px(10.0))
            .children(receiver.into_iter().flatten())
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.panes(cx))
                    .children(table),
            )
            .children(self.beside(cx).into_iter().flatten());
        vec![head, body.into_any_element()]
    }

    fn listen_desk_head(&self, cx: &mut Context<Self>) -> Div {
        // They say less if there is little room for many.
        let room = self.window.0 - 88.0 - self.receivers.len() as f32 * 130.0 - 290.0;
        let narrow = room < 720.0;
        let small = room < 560.0;
        let tiny = room < 400.0;
        let chips: Vec<_> = self
            .receivers
            .iter()
            .enumerate()
            .map(|(i, rx)| {
                let on = i == self.selected();
                let color = if on { hue().selected_text } else { hue().text };
                let sound = match rx.muted {
                    true => Some("mute"),
                    false => self.is_audible(rx).then_some("sound"),
                };
                let radio = self.radio(rx.device);
                let chip = pill(("receiver", i), "", on)
                    .children(radio.map(|r| square(r.color(), 10.0).rounded(px(2.0))))
                    .child(bold((i + 1).to_string()))
                    .child(mhz(rx.frequency + self.shown_offset(rx)))
                    .children(sound.map(|picture| icon(picture, 15.0, color)))
                    .when(on, |d| d.child(DOWN))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, _, _, cx| {
                            if i < s.receivers.len() {
                                s.select(i);
                                s.tablet.opener = "the receiver";
                                s.tablet.open(Sheet::Radios);
                                cx.notify();
                            }
                        }),
                    );
                match on {
                    true => self.sheet_button("the receiver", Sheet::Radios, chip, cx),
                    false => chip.on_click(Self::act(cx, move |s| {
                        if i < s.receivers.len() {
                            s.select(i);
                        }
                    })),
                }
            })
            .collect();
        let none = chips.is_empty();
        let add = match narrow {
            true => round("add", "plus", false),
            false => pictured(
                "add",
                "plus",
                if none { "Add radio" } else { "Add receiver" },
                false,
            ),
        };
        let add = match none {
            true => self.sheet_button("the receiver", Sheet::Radios, add, cx),
            false => add.on_click(Self::act(cx, Self::new_receiver)),
        };
        let recording = self.is_on(RECORDINGS[0]);
        let red = match recording {
            true => 0xffffff,
            false => hue().transmit_text,
        };
        let record = pill("record", "", false)
            .when(recording, |d| {
                d.bg(rgb(hue().transmit)).text_color(rgb(0xffffff))
            })
            .child(div().flex_none().size(px(9.0)).rounded_full().bg(rgb(red)))
            .children((!tiny).then_some(match recording {
                true => "Stop recording",
                false => "Record",
            }));
        let open = self.tablet.sheet;
        let sheet = |key: &'static str, name, sheet: Sheet, cx: &mut Context<Self>| {
            let on = open == Some(sheet)
                || sheet == Sheet::View && open == Some(Sheet::Windows)
                || sheet == Sheet::More && open == Some(Sheet::Transceiver);
            let button = pill(key, format!("{name} {DOWN}"), on);
            self.sheet_button(key, sheet, button, cx)
        };
        let back = match small {
            true => "10 s",
            false => "Go back 10 s",
        };
        let back = match tiny {
            true => round("back", "back", false),
            false => pictured("back", "back", back, false),
        };
        self.head((!tiny).then_some("Listen"), cx)
            .child(
                row()
                    .id("receivers")
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.0))
                    .overflow_x_scroll()
                    .children(chips)
                    .child(add)
                    .children(self.info("Choose receiver", cx)),
            )
            .child(back.on_click(Self::act(cx, |s| {
                if s.has_receiver() {
                    s.jump_back()
                }
            })))
            // Only while something from before is heard.
            .when(!self.is_live(), |d| {
                d.child(
                    pictured("ahead", "fwd", "10 s", false)
                        .on_click(Self::act(cx, Self::jump_ahead)),
                )
                .child(pill("live", "Live", true).on_click(Self::act(cx, Self::go_live)))
            })
            .child(record.on_click(Self::act(cx, |s| s.toggle(RECORDINGS[0]))))
            .child(sheet("saved", "Saved", Sheet::Saved, cx))
            .child(sheet("view", "View", Sheet::View, cx))
            .child(sheet("more", "More", Sheet::More, cx))
            .child(self.part_buttons(!small, cx))
    }

    /// Everything about the selected receiver. Below frequency, level and volume each value has a line.
    fn receiver_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let width = self.extent(Part::Controls);
        let card = card()
            .id("receiver")
            .flex_none()
            .w(px(width))
            .min_h_0()
            .p(px(0.0))
            .gap(px(0.0))
            .overflow_y_scroll();
        let (Some(rx), Some(radio), Some(values)) =
            (self.receiver(), self.current(), self.values())
        else {
            return card
                .p(px(12.0))
                .gap(px(8.0))
                .child(headline("No receiver"))
                .child(dim(
                    "Frequency, mode, filter and volume are here as soon as a radio is connected.",
                ))
                .into_any_element();
        };
        let step = pill("step", "", false)
            .h(px(25.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .text_size(px(small()))
            .child(format!("Step {} kHz {DOWN}", self.step / 1e3));
        let top = column()
            .flex_none()
            .p(px(12.0))
            .gap(px(8.0))
            .child(
                row()
                    .gap(px(8.0))
                    .child(square(radio.color(), 10.0).rounded(px(2.0)))
                    .child(
                        bold(format!("Receiver {}", self.selected() + 1))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .children(self.info("Frequency", cx))
                    .child(div().flex_1())
                    .child(self.sheet_button("step", Sheet::Tune, step, cx))
                    .children(self.out_button(Module::Controls, cx)),
            )
            .child(self.large_digits(width - 26.0, cx))
            .child(self.level_bar())
            .child(
                row()
                    .gap(px(10.0))
                    .child(
                        round("mute", if rx.muted { "mute" } else { "sound" }, rx.muted)
                            .on_click(Self::act(cx, Self::toggle_mute)),
                    )
                    .child(
                        self.slide_row("", Slider::Volume, format!("{:.0} %", rx.volume), cx)
                            .flex_1()
                            .min_w_0(),
                    )
                    .children(self.info("Volume", cx)),
            );
        let level = self.level(rx);
        let zero = |id: &'static str, slider: Slider, cx: &mut Context<Self>| {
            row().child(
                chip(id, id, self.value(slider) == 0.0)
                    .on_click(Self::act(cx, move |s| s.set_value(slider, 0.0))),
            )
        };
        let switched = |key: &'static str, slider, value: String, cx: &mut Context<Self>| {
            row()
                .gap(px(10.0))
                .child(
                    checkbox(key, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key))),
                )
                .child(self.slide_row("", slider, value, cx).flex_1().min_w_0())
        };
        let open = self.tablet.line;
        let content = match open {
            Some("Mode") => {
                let modes = sheets::MODES.map(|m| {
                    chip(m.label(), m.label(), m == rx.mode)
                        .on_click(Self::act(cx, move |s| s.set_mode(m)))
                });
                columns(3, modes)
            }
            Some("Filter") => column()
                .gap(px(6.0))
                .child(self.filter(rx, radio))
                .child(self.slide_row("", Slider::Width, format!("{} kHz", rx.width), cx))
                .child(self.audio_spectrum(rx, radio, level, cx)),
            Some("RF gain") => column()
                .gap(px(6.0))
                .child(self.slide_row("", Slider::Gain, values.gain.clone(), cx))
                .child(zero("Gain by itself", Slider::Gain, cx)),
            Some("Squelch") => column()
                .gap(px(6.0))
                .child(self.slide_row("", Slider::Squelch, values.squelch.clone(), cx))
                .child(zero("Squelch off", Slider::Squelch, cx)),
            Some("AGC") => row().child(self.option_segments("AGC", cx).flex_1()),
            Some("Noise reduction") => {
                let value = format!("{:.0} dB", self.value(Slider::Reduction) * 0.3);
                switched("Reduction", Slider::Reduction, value, cx)
            }
            Some("Noise blanker") => {
                let value = format!("{:.0}", self.value(Slider::Blanker));
                switched("Blanker", Slider::Blanker, value, cx)
            }
            Some("Notch") => switched("Notch", Slider::Notch, self.notch_words(), cx),
            _ => div(),
        };
        let mut content = Some(content);
        let lines = [
            ("Mode", "Mode", rx.mode.label().to_string()),
            ("Filter", "Filter", values.filter),
            ("RF gain", "RF gain", values.gain),
            ("Squelch", "Squelch", values.squelch),
            ("AGC", "AGC", self.option("AGC").to_string()),
            ("Noise reduction", "Reduction", values.reduction),
            ("Noise blanker", "Blanker", values.blanker),
            ("Notch", "Notch", values.notch),
        ]
        .map(|(name, help, value)| {
            let content = (open == Some(name)).then(|| content.take()).flatten();
            self.value_line(name, help, value, content, cx)
        });
        let bands = div()
            .flex_none()
            .p(px(12.0))
            .border_t_1()
            .border_color(rgb(hue().line))
            .child(self.band_chips(cx));
        let card = card.child(top).children(lines).child(bands);
        self.scrolls("receiver", card, cx).into_any_element()
    }

    /// A value with its name. What changes it opens below, and closes what was open before.
    pub(super) fn value_line(
        &self,
        name: &'static str,
        help: &'static str,
        value: impl Into<SharedString>,
        content: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let value = value.into();
        let open = content.is_some();
        let color = match value.as_ref() {
            "Off" => hue().text_faint,
            _ => hue().text_strong,
        };
        column()
            .flex_none()
            .border_t_1()
            .border_color(rgb(hue().line))
            .when(open, |d| d.bg(rgb(hue().header)))
            .child(
                row()
                    .id(name)
                    .h(px(36.0))
                    .px(px(12.0))
                    .gap(px(8.0))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(hue().header)))
                    .child(
                        self.label(name, help, cx)
                            .when(open, |d| {
                                d.font_weight(BOLD).text_color(rgb(hue().text_strong))
                            })
                            .flex_none(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .text_color(rgb(color))
                            .child(value),
                    )
                    .child(dim(if open { DOWN } else { MORE }).flex_none().w(px(10.0)))
                    .on_click(Self::act(cx, move |s| {
                        s.tablet.line = (s.tablet.line != Some(name)).then_some(name);
                    })),
            )
            .children(content.map(|c| div().px(px(12.0)).pb(px(12.0)).child(c)))
    }

    /// Above the spectrum of a radio.
    pub fn desk_pane_head(&self, radio: &Radio, cx: &mut Context<Self>) -> Div {
        let device = radio.device;
        let info = radio.problem().map(String::from);
        let info = info.or_else(|| (!radio.running).then(|| "Stopped".to_string()));
        let info = info.or_else(|| radio.is_sample().then(|| "Sample signals".to_string()));
        let info = match (info, self.recorded(device)) {
            (Some(info), Some(tape)) => format!("{info}, {tape}"),
            (info, tape) => info.or(tape.map(String::from)).unwrap_or_default(),
        };
        let small = |id: &'static str, label: &'static str| {
            pill(id, label, false)
                .w(px(26.0))
                .h(px(25.0))
                .px(px(0.0))
                .rounded(px(6.0))
                .bg(rgb(hue().panel))
                .hover(|d| d.bg(rgb(hue().button_hover)))
        };
        let more = small("pane", "")
            .gap(px(0.0))
            .child(icon("more", 16.0, hue().text));
        row()
            .flex_none()
            .h(px(32.0))
            .pl(px(11.0))
            .pr(px(5.0))
            .gap(px(4.0))
            .bg(rgb(hue().panel))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(
                row()
                    .id("name")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .child(square(radio.color(), 10.0).rounded(px(2.0)))
                    .child(
                        bold(radio.name())
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(
                        dim(info)
                            .flex_shrink(1000.0)
                            .min_w_0()
                            .truncate()
                            .text_size(px(crate::theme::small())),
                    )
                    .on_click(Self::act(cx, move |s| {
                        // A radio without a receiver stays as it is.
                        let _ = s.select_radio(device);
                    })),
            )
            .children(self.past_label(radio, cx))
            .children(self.info("Spectrum window", cx))
            .child(small("wider", "\u{2212}").on_click(Self::act(cx, move |s| s.zoom(device, 1))))
            .child(
                row()
                    .justify_center()
                    .min_w(px(54.0))
                    .text_size(px(crate::theme::small()))
                    .text_color(rgb(hue().text_dim))
                    .child(khz(radio.span)),
            )
            .child(small("narrower", "+").on_click(Self::act(cx, move |s| s.zoom(device, -1))))
            .child(match PANES.get(device) {
                Some(key) => self.sheet_button(key, Sheet::Pane(device), more, cx),
                None => more,
            })
    }

    /// What can be done with a radio, from the three dots above its spectrum.
    pub(super) fn pane_sheet(&self, device: usize, cx: &mut Context<Self>) -> Option<Div> {
        let radio = self.radio(device)?;
        let running = radio.running;
        let maximized = self.maximized == Some(device) && self.screen == Screen::Receive;
        let deed = |name: &'static str,
                    picture: &'static str,
                    cx: &mut Context<Self>,
                    run: Box<dyn Fn(&mut Self)>| {
            line()
                .id(name)
                .cursor_pointer()
                .child(icon(picture, 17.0, hue().text))
                .child(name)
                .on_click(Self::act(cx, move |s| {
                    s.tablet.sheet = None;
                    run(s)
                }))
        };
        let mut deeds = vec![deed(
            if running { "Stop" } else { "Start" },
            if running { "stop" } else { "play" },
            cx,
            Box::new(move |s| s.set_running(device, !running)),
        )];
        // Alone it fills the space already.
        if self.radios.len() > 1 || maximized || self.screen != Screen::Receive {
            deeds.push(deed(
                if maximized {
                    "Show all radios"
                } else {
                    "Show only this one"
                },
                "full",
                cx,
                Box::new(move |s| {
                    s.show(Screen::Receive);
                    s.maximized = (!maximized).then_some(device);
                }),
            ));
        }
        deeds.push(deed(
            "In its own window",
            "own",
            cx,
            Box::new(move |s| s.take_out(Module::Radio(device))),
        ));
        deeds.push(
            deed(
                "Disconnect",
                "cross",
                cx,
                Box::new(move |s| s.disconnect(device)),
            )
            .border_b_0(),
        );
        Some(
            column()
                .child(self.sheet_head(radio.name(), cx))
                .child(dim(radio.info()).text_size(px(small())))
                .child(self.option_row("Bandwidth", "Bandwidth", cx).border_t_1())
                .child(column().children(deeds)),
        )
    }

    /// How spectrum and waterfall look, one line for each value.
    pub(super) fn view_desk(&self, cx: &mut Context<Self>) -> Div {
        let radio = self.current();
        let sample = radio.is_some_and(Radio::is_sample);
        let unit = if sample { "dBm" } else { "dB" };
        let (floor, contrast) = radio.map_or((0.0, 0.0), |r| {
            let set = (self.value(Slider::Floor), self.value(Slider::Contrast));
            r.scope.borrow().colors(set.0, set.1)
        });
        let rows = 1.0 / self.row_time().as_secs_f64();
        let floor = minus(format!("{floor:.0} {unit}"));
        let layouts = [
            (Layout::Stacked, "Stacked"),
            (Layout::SideBySide, "Side by side"),
            (Layout::One, "One"),
            (Layout::Grid, "Grid"),
        ];
        let layout = self.maximized.is_none().then_some(self.layout);
        let switches = [
            ("Peak hold", "Peak hold"),
            ("Persistence", "Persistence"),
            ("Signal names", "Signal names"),
            ("Band plan", "Band plan"),
            ("Level scale", "Level scale"),
            ("Navigator", "Navigator"),
            ("Receiver at the left", "Controls"),
            ("Table of receivers", "Receivers"),
        ];
        let switches = switches.map(|(name, key)| self.switch_row(name, key, cx));
        let further = |name: &'static str, cx: &mut Context<Self>, run: fn(&mut Self)| {
            line()
                .id(name)
                .cursor_pointer()
                .child(div().flex_1().child(name))
                .child(dim(MORE))
                .on_click(Self::act(cx, run))
        };
        column()
            .child(self.sheet_head("View", cx))
            .children(radio.map(|r| self.slide_row("Zoom", Slider::Zoom, khz(r.span), cx)))
            .child(self.slide_row("Floor", Slider::Floor, floor, cx))
            .child(self.slide_row(
                "Contrast",
                Slider::Contrast,
                format!("{contrast:.0} dB"),
                cx,
            ))
            .child(self.slide_row("Speed", Slider::Speed, format!("{rows:.0} / s"), cx))
            .when(self.radios.len() > 1, |d| {
                let choice = Self::segments("layouts", layouts, layout, cx, Self::arrange);
                d.child(choice.bg(rgb(hue().panel)))
            })
            .child(
                column()
                    .child(self.option_row("Signal", "Signal display", cx))
                    .child(self.option_row("Colors", "Colors", cx))
                    .children(switches)
                    .child(further("Layouts and own windows", cx, |s| {
                        s.tablet.open(Sheet::Windows)
                    }))
                    .child(
                        further("All settings of the display", cx, |s| {
                            s.open_settings("Display")
                        })
                        .border_b_0(),
                    ),
            )
    }

    /// What can be done with the signal besides listening to it.
    pub(super) fn more_desk(&self, cx: &mut Context<Self>) -> Div {
        let entry = |name: &'static str, picture: &'static str| {
            line()
                .id(name)
                .relative()
                .cursor_pointer()
                .child(icon(picture, 17.0, hue().text))
                .child(div().flex_1().child(name))
        };
        let deed = |name, picture, cx: &mut Context<Self>, run: fn(&mut Self)| {
            entry(name, picture).on_click(Self::act(cx, move |s| {
                s.tablet.sheet = None;
                run(s)
            }))
        };
        let switch = |name, picture, key: &'static str, cx: &mut Context<Self>| {
            entry(name, picture)
                .child(checkbox(key, self.is_on(key)))
                .on_click(Self::act(cx, move |s| s.toggle(key)))
        };
        let history = entry("Last frequencies", "hist").child(dim(MORE));
        let mut lines = vec![
            deed("What is this signal?", "what", cx, |s| {
                if s.has_receiver() {
                    s.identify()
                }
            }),
            deed("Measure", "ruler", cx, |s| {
                if s.has_receiver() {
                    s.toggle_measuring()
                }
            }),
            deed("Previous frequency", "prev", cx, Self::previous_frequency),
            self.list_button("History", history, cx),
            switch("Lock frequency", "lock", "Frequency lock", cx),
            switch("Keep centered", "center", "Center lock", cx),
            switch("Record spectrum", "spec", RECORDINGS[1], cx),
            deed("Plan a recording", "cal", cx, Self::show_schedule),
        ];
        // Pictures of the window can only be taken on Linux so far.
        if cfg!(target_os = "linux") {
            lines.push(deed("Screenshot", "shot", cx, |s| s.photo = true));
        }
        let transceiver = entry("Transceiver", "key").child(dim(MORE)).border_b_0();
        lines.push(transceiver.on_click(Self::act(cx, |s| s.tablet.open(Sheet::Transceiver))));
        column()
            .child(self.sheet_head("More", cx))
            .child(column().children(lines))
    }

    /// The steps of the arrow keys and the mouse wheel.
    pub(super) fn step_sheet(&self, cx: &mut Context<Self>) -> Div {
        let steps = [0.1, 1.0, 2.5, 5.0, 12.5, 25.0].map(|khz: f64| {
            chip(
                SharedString::from(format!("step {khz}")),
                format!("{khz} kHz"),
                self.step == khz * 1e3,
            )
            .on_click(Self::act(cx, move |s| {
                s.step = khz * 1e3;
                s.unsaved = true;
                s.tablet.sheet = None;
            }))
        });
        column()
            .child(self.sheet_head("Step", cx))
            .child(columns(3, steps))
            .child(
                self.label(
                    "For the mouse wheel and the arrow keys. A single digit of the frequency can be turned too, and a \
                     frequency in MHz can simply be typed.",
                    "Step, kHz",
                    cx,
                )
                .whitespace_normal()
                .text_size(px(small()))
                .text_color(rgb(hue().text_dim)),
            )
    }

    /// Whether the receiver is beside the waterfall, with the bands below its values.
    pub(super) fn has_bands_beside(&self) -> bool {
        self.is_on("Controls") && !self.is_out(Module::Controls) && self.has_receiver_here()
    }

    /// Bands and services, one click away.
    pub(super) fn band_chips(&self, cx: &mut Context<Self>) -> Div {
        let tuned = self.receiver().map(|r| r.frequency);
        let bands = |count, all: &[(&'static str, f64, Mode)], cx: &mut Context<Self>| {
            let chips = all.iter().map(|&(name, mhz, mode)| {
                let hz = (mhz * 1e6).round();
                let here = tuned.is_some_and(|t| (t - hz).abs() < 500.0);
                let chip = chip(name, name, here).h(px(sized(40.0, 27.0))).px(px(2.0));
                chip.text_size(px(small()))
                    .on_click(Self::act(cx, move |s| {
                        if s.has_radio() {
                            s.jump_with(hz, mode)
                        }
                    }))
            });
            columns(count, chips.collect::<Vec<_>>()).gap(px(5.0))
        };
        column()
            .gap(px(6.0))
            .child(above("Amateur bands"))
            .child(bands(3, &AMATEUR, cx))
            .child(above("Services"))
            .child(bands(4, &SERVICES, cx))
    }

    /// Ready-made and own layouts, and which parts have a window of their own.
    pub(super) fn windows_sheet(&self, cx: &mut Context<Self>) -> Div {
        type Made = (&'static str, bool, bool, Layout);
        const READY: [Made; 4] = [
            ("Standard", true, false, Layout::Stacked),
            ("Spectrum only", false, false, Layout::Stacked),
            ("With the table", true, true, Layout::Stacked),
            ("Compare", false, true, Layout::SideBySide),
        ];
        let ready = READY.map(|(name, controls, table, layout)| {
            chip(name, name, false).on_click(Self::act(cx, move |s| {
                s.ready_made(controls, table, layout)
            }))
        });
        let own = self.config.layouts.keys().cloned().map(|name| {
            chip(
                SharedString::from(format!("layout {name}")),
                name.clone(),
                false,
            )
            .on_click(Self::act(cx, move |s| {
                let result = s.use_layout(&name);
                s.tell(result);
            }))
        });
        let own: Vec<_> = own.collect();
        let parts = self
            .modules()
            .into_iter()
            .filter(|m| self.exists(*m))
            .map(|m| {
                let out = self.is_out(m);
                line()
                    .id(SharedString::from(m.key()))
                    .min_h(px(34.0))
                    .child(div().flex_1().child(self.window_title(m)))
                    .child(
                        checkbox(SharedString::from(format!("window {}", m.key())), out).on_click(
                            Self::act(cx, move |s| if out { s.put_back(m) } else { s.take_out(m) }),
                        ),
                    )
            })
            .collect::<Vec<_>>();
        column()
            .child(self.sheet_head("Layouts and windows", cx))
            .child(above("Ready-made"))
            .child(wrap(ready))
            .child(above("My layouts"))
            .children((!own.is_empty()).then(|| wrap(own)))
            .child(
                row().child(
                    chip(
                        "my layouts",
                        format!("Save or delete a layout {MORE}"),
                        false,
                    )
                    .on_click(Self::act(cx, Self::show_layouts)),
                ),
            )
            .child(
                row()
                    .gap(px(7.0))
                    .child(above("In a window of its own").flex_1())
                    .child(
                        chip("all back", "Put all back", false)
                            .on_click(Self::act(cx, Self::put_all_back)),
                    )
                    .child(
                        chip("full screen", "Full screen, F11", false)
                            .on_click(|_, window, _| window.toggle_fullscreen()),
                    ),
            )
            .child(column().children(parts))
    }

    /// Which contacts the logbook shows, and how much of each.
    pub(super) fn filter_sheet(&self, cx: &mut Context<Self>) -> Div {
        column()
            .child(self.sheet_head("What the list shows", cx))
            .child(
                column()
                    .child(self.option_row("Band", "Band", cx))
                    .child(self.option_row("Mode", "Contact mode", cx))
                    .child(self.option_row("Card", "Card state", cx))
                    .children(
                        self.logs_several()
                            .then(|| self.option_row("My callsign", crate::own::LOGGED_AS, cx)),
                    )
                    .child(self.switch_row(ALL_COLUMNS, ALL_COLUMNS, cx).border_b_0()),
            )
    }

    /// The same place in its screen while a part is in a window of its own.
    pub(super) fn or_away(
        &self,
        module: Module,
        part: impl FnOnce(&Self, &mut Context<Self>) -> AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match desk() && self.is_out(module) {
            true => self
                .away(vec![module], cx)
                .rounded(px(tight(14.0)))
                .into_any_element(),
            false => part(self, cx),
        }
    }
}

/// The button that gives a part its own window, over the upper right corner of the part.
pub(super) fn in_corner(button: Option<Stateful<Div>>) -> Option<Div> {
    let button = button?.bg(clear(hue().panel, 0xe6));
    let place = div().absolute().top(px(8.0)).right(px(8.0)).occlude();
    Some(place.child(button))
}
