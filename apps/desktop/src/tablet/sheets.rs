// SPDX-License-Identifier: MPL-2.0

//! What opens beside a value or a button of the Listen screen.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};

use super::*;
use crate::orbit::SATELLITES;
use crate::panels::GROUPS;
use crate::phone::ERASE;
use crate::records::Ask;
use crate::ribbon::{AMATEUR, SERVICES};
use crate::scope::Palette;
use crate::screen::{khz, mhz};
use crate::transceiver;

/// The least of the band that can be shown.
const CLOSEST: f64 = SPANS[0];

/// In the order in which they are usually named.
pub(super) const MODES: [Mode; 6] = [
    Mode::Am,
    Mode::Nfm,
    Mode::Wfm,
    Mode::Usb,
    Mode::Lsb,
    Mode::Cw,
];

const SPEEDS: [&str; 3] = ["Slow", "Normal", "Fast"];

impl Station {
    pub(super) fn mode_segments(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mode = self.receiver().map(|r| r.mode).or(self.test_mode());
        let all = MODES.map(|m| (m, m.label()));
        Self::segments("modes", all, mode, cx, Self::set_mode)
    }

    pub(super) fn mode_sheet(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (rx, radio) = (self.receiver()?, self.current()?);
        let level = self.level(rx);
        let modes = MODES.map(|m| {
            chip(m.label(), m.label(), m == rx.mode)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, move |s| s.set_mode(m)))
        });
        Some(
            column()
                .child(self.sheet_head("Mode and filter", cx))
                .child(columns(3, modes))
                .child(
                    self.filter(rx, radio)
                        .relative()
                        .child(rounded_in(tight(10.0))),
                )
                .child(self.slide_row("Width", Slider::Width, format!("{} kHz", rx.width), cx))
                .child(above("Sound you hear"))
                .child(self.audio_spectrum(rx, radio, level, cx)),
        )
    }

    pub(super) fn gain_sheet(&self, cx: &mut Context<Self>) -> Option<Div> {
        let values = self.values()?;
        let zero = |id: &'static str, slider: Slider, cx: &mut Context<Self>| {
            chip(id, id, self.value(slider) == 0.0)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, move |s| s.set_value(slider, 0.0)))
        };
        let buttons = [
            zero("Gain by itself", Slider::Gain, cx),
            zero("Squelch off", Slider::Squelch, cx),
        ];
        Some(
            column()
                .child(self.sheet_head("Squelch and gain", cx))
                .child(self.slide_row("Squelch", Slider::Squelch, values.squelch, cx))
                .child(self.level_bar())
                .child(self.slide_row("RF gain", Slider::Gain, values.gain, cx))
                .child(columns(2, buttons))
                .child(above("AGC"))
                .child(self.option_segments("AGC", cx).bg(rgb(hue().panel))),
        )
    }

    pub(super) fn noise_sheet(&self, cx: &mut Context<Self>) -> Div {
        let lines = [
            (
                "Reduction",
                Slider::Reduction,
                format!("{:.0} dB", self.value(Slider::Reduction) * 0.3),
            ),
            (
                "Blanker",
                Slider::Blanker,
                format!("{:.0}", self.value(Slider::Blanker)),
            ),
            ("Notch", Slider::Notch, self.notch_words()),
        ];
        let lines = lines.map(|(name, slider, value)| {
            row()
                .gap(px(tight(12.0)))
                .child(self.slide_row(name, slider, value, cx).flex_1().min_w_0())
                .child(
                    checkbox(name, self.is_on(name))
                        .on_click(Self::act(cx, move |s| s.toggle(name))),
                )
        });
        column()
            .child(self.sheet_head("Noise", cx))
            .children(lines)
            .child(above("AGC"))
            .child(self.option_segments("AGC", cx).bg(rgb(hue().panel)))
    }

    /// Keys on the left, everything that is tuned with one touch on the right.
    pub(super) fn tune_sheet(&self, cx: &mut Context<Self>) -> Div {
        let typed = self.entry.parse::<f64>().is_ok_and(|n| n > 0.0);
        let shown = match self.entry.is_empty() {
            true => dim("Type, then kHz or MHz").text_size(px(letters(17.0))),
            false => div()
                .text_size(px(letters(40.0)))
                .text_color(rgb(hue().text_strong))
                .child(self.entry.clone()),
        };
        let keys = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '.', '0', ERASE].map(|key| {
            large_key(("key", key as usize), key.to_string(), false)
                .on_click(Self::act(cx, move |s| s.type_digit(key)))
        });
        let units = [("kHz", 1e3, false), ("MHz", 1e6, typed)].map(|(unit, hz, on)| {
            large_key(unit, unit, on).on_click(Self::act(cx, move |s| s.tune_typed(hz)))
        });
        let steps = wrap([0.1, 1.0, 2.5, 5.0, 12.5, 25.0].map(|khz: f64| {
            chip(
                SharedString::from(format!("step {khz}")),
                khz.to_string(),
                self.step == khz * 1e3,
            )
            .on_click(Self::act(cx, move |s| {
                s.step = khz * 1e3;
                s.unsaved = true;
            }))
        }));
        let tuned = self.receiver().map(|r| r.frequency);
        let here = |hz: f64| tuned.is_some_and(|t| (t - hz).abs() < 500.0);
        let bands = |all: &[(&'static str, f64, Mode)], cx: &mut Context<Self>| {
            wrap(all.iter().map(|&(name, mhz, mode)| {
                let hz = (mhz * 1e6).round();
                chip(name, name, here(hz)).on_click(Self::act(cx, move |s| {
                    if s.has_radio() {
                        s.jump_with(hz, mode)
                    }
                }))
            }))
        };
        let last = self.history.iter().enumerate().map(|(i, past)| {
            let past = *past;
            chip(("last", i), mhz(past.0), false).on_click(Self::act(cx, move |s| {
                s.go_back_to(past);
            }))
        });
        let last = wrap(last.collect::<Vec<_>>());
        row()
            .items_start()
            .child(
                column()
                    .flex_none()
                    .w(px(wide(330.0)))
                    .mr(px(tight(7.0)))
                    .gap(px(tight(10.0)))
                    .child(row().h(px(tight(48.0))).child(shown))
                    .child(columns(3, keys))
                    .child(columns(2, units)),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(tight(9.0)))
                    .child(
                        self.label("Step, kHz", "Step, kHz", cx)
                            .text_size(px(small()))
                            .text_color(rgb(hue().text_dim)),
                    )
                    .child(steps)
                    .child(above("Amateur bands"))
                    .child(bands(&AMATEUR, cx))
                    .child(above("Services"))
                    .child(bands(&SERVICES, cx))
                    .when(!self.history.is_empty(), |d| {
                        d.child(above("Last frequencies")).child(last)
                    }),
            )
    }

    pub(super) fn saved_sheet(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.choice("Group");
        let groups = wrap(GROUPS.iter().enumerate().map(|(i, group)| {
            chip(*group, *group, i == chosen)
                .on_click(Self::act(cx, move |s| s.set_choice("Group", i)))
        }));
        let tuned = self.receiver().map(|r| r.frequency);
        let save = self.receiver().map(|r| {
            chip("save", "", false)
                .w_full()
                .h(px(tight(44.0)))
                .gap(px(tight(8.0)))
                .child(icon("plus", wide(20.0), hue().text))
                .child(format!("Save {} {}", mhz(r.frequency), r.mode.label()))
                .on_click(Self::act(cx, Self::save_memory))
        });
        let mut lines = Vec::new();
        let all = self.memories.iter().enumerate();
        for (i, m) in all.filter(|(_, m)| chosen == 0 || m.group == GROUPS[chosen]) {
            let on = tuned == Some(m.frequency);
            let (id, name) = (m.id.clone(), m.name.clone());
            let changing = self.memory.as_ref() == Some(&m.id) && self.editing_memory();
            lines.push(
                line()
                    .id(("memory", i))
                    .cursor_pointer()
                    .when(on, |d| d.bg(rgb(hue().button)).rounded(px(tight(10.0))))
                    .pl(px(if on { 12.0 } else { 0.0 }))
                    .child(two_lines(m.name.clone(), m.mode.label()))
                    .child(dim(mhz(m.frequency)).flex_none())
                    .child(
                        round("change", "more", false)
                            .bg(gpui::transparent_black())
                            .on_click(Self::act(cx, move |s| {
                                if changing {
                                    s.editing = None;
                                    s.tablet.memory = false;
                                    return;
                                }
                                s.memory = Some(id.clone());
                                s.texts.insert("Memory name", name.clone());
                                s.tablet.memory = true;
                            })),
                    )
                    .on_click(Self::act(cx, move |s| s.select_memory(i)))
                    .into_any_element(),
            );
            if changing {
                let id = m.id.clone();
                let rename = chip("rename", "Rename", true).h(px(tight(44.0)));
                let delete = chip("delete", "Delete", false).h(px(tight(44.0)));
                lines.push(
                    line()
                        .gap(px(tight(7.0)))
                        .child(div().flex_1().child(self.field("Memory name", "Name", cx)))
                        .child(rename.on_click(Self::act(cx, |s| {
                            s.rename_memory();
                            s.tablet.memory = false;
                        })))
                        .child(
                            delete.on_click(Self::act(cx, move |s| {
                                s.ask(Ask::DeleteMemory(id.clone()))
                            })),
                        )
                        .into_any_element(),
                );
            }
        }
        let none = lines.is_empty();
        column()
            .child(self.sheet_head("Saved frequencies", cx).when(desk(), |d| {
                d.children(self.out_button(crate::windows::Module::Memories, cx))
            }))
            .child(groups)
            .children(save)
            .child(column().children(lines))
            .when(none, |d| d.child(dim("Nothing is saved here yet.")))
            .when(desk() && !self.has_bands_beside(), |d| {
                d.child(self.band_chips(cx))
            })
    }

    fn editing_memory(&self) -> bool {
        self.tablet.memory
    }

    pub(super) fn view_sheet(&self, cx: &mut Context<Self>) -> Div {
        let radio = self.current();
        let unit = if radio.is_some_and(Radio::is_sample) {
            "dBm"
        } else {
            "dB"
        };
        let (floor, contrast) = radio.map_or((0.0, 0.0), |r| {
            r.scope
                .borrow()
                .colors(self.value(Slider::Floor), self.value(Slider::Contrast))
        });
        let rows = 1.0 / self.row_time().as_secs_f64();
        let style = match self.signal_style() {
            crate::themes::Signal::Trace => "Line",
            crate::themes::Signal::Glow => "Glow",
            crate::themes::Signal::Ridge => "3D",
            crate::themes::Signal::Bars => "Bars",
            crate::themes::Signal::Filled => "Filled",
            crate::themes::Signal::Colored => "Colored",
        };
        let styles = wrap(
            ["Line", "Glow", "3D", "Bars", "Filled", "Colored"].map(|o| {
                chip(o, o, o == style)
                    .on_click(Self::act(cx, move |s| s.set_option("Signal display", o)))
            }),
        );
        let near = &Palette::ALL[1..6];
        let palette = self.config.palette;
        let mut colors: Vec<_> = near
            .iter()
            .map(|p| {
                let label = p.label();
                chip(label, label, *p == palette)
                    .on_click(Self::act(cx, move |s| s.set_option("Colors", label)))
            })
            .collect();
        let other = !near.contains(&palette);
        let label = if other { palette.label() } else { "More" };
        let more = chip("more colors", format!("{label} {DOWN}"), other);
        colors.push(self.list_button("Colors", more, cx));
        let switches = [
            ["Peak hold", "Band plan", "Level scale"],
            ["Persistence", "Signal names", "Navigator"],
        ]
        .map(|names| {
            names.map(|name| {
                self.switch_row(name, name, cx)
                    .min_h(px(tight(42.0)))
                    .py(px(0.0))
            })
        });
        let [first, second] = switches;
        let layouts = [
            (Layout::Stacked, "Stacked"),
            (Layout::SideBySide, "Side by side"),
            (Layout::One, "One"),
            (Layout::Grid, "Grid"),
        ];
        let layout = self.maximized.is_none().then_some(self.layout);
        column()
            .child(self.sheet_head("Spectrum and waterfall", cx))
            .children(radio.map(|r| self.slide_row("Zoom", Slider::Zoom, khz(r.span), cx)))
            .child(self.slide_row(
                "Floor",
                Slider::Floor,
                minus(format!("{floor:.0} {unit}")),
                cx,
            ))
            .child(self.slide_row(
                "Contrast",
                Slider::Contrast,
                format!("{contrast:.0} dB"),
                cx,
            ))
            .child(self.slide_row("Speed", Slider::Speed, format!("{rows:.0} / s"), cx))
            .child(above("Signal and colors"))
            .child(styles)
            .child(wrap(colors))
            .child(
                row()
                    .flex_none()
                    .items_start()
                    .gap(px(tight(24.0)))
                    .child(column().flex_1().min_w_0().children(first))
                    .child(column().flex_1().min_w_0().children(second)),
            )
            .child(above("Several radios"))
            .child(
                Self::segments("layouts", layouts, layout, cx, Self::arrange).bg(rgb(hue().panel)),
            )
            .child(
                chip(
                    "appearance",
                    format!("My layouts, smoothing, resolution, window {MORE}"),
                    false,
                )
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, |s| s.open_settings("Display"))),
            )
    }

    pub(super) fn more_sheet(&self, cx: &mut Context<Self>) -> Div {
        let entry = |label: &'static str, picture: &'static str, on: bool| {
            let (back, color) = match on {
                true => (hue().selected, hue().selected_text),
                false => (hue().button, hue().text),
            };
            column()
                .id(label)
                .relative()
                .items_center()
                .justify_center()
                .gap(px(tight(7.0)))
                .min_h(px(tight(78.0)))
                .rounded(px(tight(12.0)))
                .whitespace_nowrap()
                .cursor_pointer()
                .bg(rgb(back))
                .text_color(rgb(color))
                .child(icon(picture, wide(23.0), color))
                .child(
                    div()
                        .text_size(px(small()))
                        .line_height(px(wide(17.0)))
                        .child(label),
                )
        };
        let plain = |label, picture, run: fn(&mut Self), cx: &mut Context<Self>| {
            entry(label, picture, false).on_click(Self::act(cx, move |s| {
                s.tablet.sheet = None;
                run(s)
            }))
        };
        let switch = |label, picture, key: &'static str, cx: &mut Context<Self>| {
            entry(label, picture, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key)))
        };
        let mut entries = vec![
            plain("Previous", "prev", Self::previous_frequency, cx),
            self.list_button("History", entry("History", "hist", false), cx),
        ];
        // Pictures of the window can only be taken on Linux so far.
        if cfg!(target_os = "linux") {
            entries.push(plain("Screenshot", "shot", |s| s.photo = true, cx));
        }
        entries.extend([
            switch("Lock frequency", "lock", "Frequency lock", cx),
            switch("Keep centered", "center", "Center lock", cx),
            entry("Measure", "ruler", self.measuring.on).on_click(Self::act(cx, |s| {
                s.tablet.sheet = None;
                if s.has_receiver() {
                    s.toggle_measuring()
                }
            })),
            plain(
                "Identify",
                "what",
                |s| {
                    if s.has_receiver() {
                        s.identify()
                    }
                },
                cx,
            ),
            switch("Record spectrum", "spec", RECORDINGS[1], cx),
            plain("Plan recording", "cal", Self::show_schedule, cx),
        ]);
        column()
            .child(columns(3, entries))
            .children(self.transceiver_parts(cx))
    }

    /// How the app and a transceiver follow each other.
    pub(super) fn transceiver_parts(&self, cx: &mut Context<Self>) -> [AnyElement; 4] {
        let ways = transceiver::FOLLOWS.iter().copied();
        let ways = ways.zip(["Off", "I follow", "It follows", "Both"]);
        let chosen = Some(self.option(transceiver::FOLLOW));
        let once = |label, run: fn(&mut Self), cx: &mut Context<Self>| {
            chip(label, label, false)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, run))
        };
        [
            above(self.transceiver_words()).into_any_element(),
            Self::segments("follow", ways, chosen, cx, |s, way| {
                s.set_option(transceiver::FOLLOW, way)
            })
            .bg(rgb(hue().panel))
            .into_any_element(),
            columns(
                2,
                [
                    once(
                        "Take over once",
                        |s| {
                            let done = s.take_from_transceiver();
                            s.or_say(done);
                        },
                        cx,
                    ),
                    once(
                        "Send to it once",
                        |s| {
                            let done = s.send_to_transceiver();
                            s.or_say(done);
                        },
                        cx,
                    ),
                ],
            )
            .into_any_element(),
            chip("connection", format!("Connection {MORE}"), false)
                .h(px(tight(44.0)))
                .on_click(Self::act(cx, |s| s.open_settings("Transceiver")))
                .into_any_element(),
        ]
    }

    /// Lets the screen work with this receiver. An open page of a satellite goes along: its signal is tuned there, and
    /// the receiver before it goes back to what it heard.
    pub fn use_receiver(&mut self, index: usize) {
        let page = self
            .signal_shown()
            .filter(|_| self.place() == Screen::Satellites && self.selected() != index);
        let satellite = self.tracked;
        if page.is_some() {
            self.tune_back();
        }
        self.select(index);
        if let Some(channel) = page.and_then(|p| SATELLITES[satellite].channels.get(p)) {
            self.follow(satellite);
            self.listen_to_channel(channel);
        }
        // Elsewhere the list is only there to choose from.
        if desk() && self.screen != Screen::Receive {
            self.tablet.sheet = None;
        }
    }

    /// The same with the receiver of a radio that was used last. A radio without one gets one.
    pub fn use_radio(&mut self, device: usize) {
        let last = self.audible(device).map(|r| r.id);
        match self.receivers.iter().position(|r| Some(r.id) == last) {
            Some(index) => self.use_receiver(index),
            None => {
                let Some(center) = self.radio(device).map(|r| r.center) else {
                    return;
                };
                let (before, count) = (self.selected(), self.receivers.len());
                self.add_receiver(device, center);
                if self.receivers.len() > count {
                    self.choose_receiver(before);
                    self.use_receiver(count);
                }
            }
        }
    }

    /// Radios with their receivers, and what is done with all of them.
    pub(super) fn radios_sheet(&self, cx: &mut Context<Self>) -> Div {
        let small = |id: &'static str, label: String| chip(id, label, false);
        let boxes: Vec<_> = self
            .radios
            .iter()
            .map(|radio| {
                let device = radio.device;
                let on_it = self.receivers.iter().enumerate();
                let lines = on_it.filter(|(_, r)| r.device == device).map(|(i, rx)| {
                    let on = i == self.selected();
                    let name = format!(
                        "{} {}",
                        mhz(rx.frequency + self.shown_offset(rx)),
                        rx.mode.label()
                    );
                    line()
                        .id(("receiver", i))
                        .cursor_pointer()
                        .text_color(rgb(if on {
                            hue().text_strong
                        } else {
                            hue().text_soft
                        }))
                        .when(on, |d| d.font_weight(BOLD))
                        .when(desk(), |d| {
                            d.mx(px(-8.0))
                                .px(px(8.0))
                                .rounded(px(8.0))
                                .map(|d| match on {
                                    true => d.bg(rgb(hue().well)),
                                    false => d.hover(|d| d.bg(rgb(hue().button))),
                                })
                        })
                        .child(
                            div()
                                .flex_none()
                                .w(px(wide(18.0)))
                                .child((i + 1).to_string()),
                        )
                        .child(div().flex_none().w(px(wide(122.0))).child(name))
                        .child(self.slider(Slider::RowVolume(i), cx))
                        .child(Self::segments(
                            "ear",
                            [(1, "L"), (0, "Both"), (2, "R")],
                            Some(rx.output),
                            cx,
                            move |s, ear| {
                                if i < s.receivers.len() {
                                    s.set_output(i, ear)
                                }
                            },
                        ))
                        .child(
                            round("mute", if rx.muted { "mute" } else { "sound" }, rx.muted)
                                .on_click(Self::act(cx, move |s| {
                                    if let Some(rx) = s.receivers.get_mut(i) {
                                        rx.set_muted(!rx.muted);
                                    }
                                    s.sync();
                                })),
                        )
                        .child(
                            round("close", "cross", false).on_click(Self::act(cx, move |s| {
                                if i < s.receivers.len() {
                                    s.close_receiver(i)
                                }
                            })),
                        )
                        .on_click(Self::act(cx, move |s| {
                            if i < s.receivers.len() {
                                s.use_receiver(i)
                            }
                        }))
                });
                let lines: Vec<_> = lines.collect();
                let info = radio.problem().map_or_else(|| radio.info(), String::from);
                // The list is for all radios, so one button opens it.
                let bandwidth = small("bandwidth", format!("Bandwidth {DOWN}"));
                let bandwidth = match radio.slot == self.radios[0].slot {
                    true => self.list_button("Bandwidth", bandwidth, cx),
                    false => bandwidth.on_click(Self::act(cx, |s| {
                        let place = s.places.borrow().get(&Place::Opener("Bandwidth")).copied();
                        s.popup = place.map(|p| Popup {
                            name: "Bandwidth",
                            position: point(p.left(), p.bottom() + px(4.0)),
                        });
                    })),
                };
                let running = radio.running;
                column()
                    .id(("radio box", device))
                    .flex_none()
                    .px(px(tight(14.0)))
                    .py(px(tight(4.0)))
                    .rounded(px(tight(12.0)))
                    .bg(rgb(hue().panel))
                    .child(
                        line()
                            .gap(px(tight(7.0)))
                            .child(
                                square(radio.color(), 11.0)
                                    .rounded(px(2.0))
                                    .mr(px(tight(5.0))),
                            )
                            .child(match desk() {
                                true => two_lines(radio.name(), info)
                                    .id("use radio")
                                    .cursor_pointer()
                                    .on_click(Self::act(cx, move |s| s.use_radio(device)))
                                    .into_any_element(),
                                false => two_lines(radio.name(), info).into_any_element(),
                            })
                            .child(bandwidth)
                            .child(
                                small("run", if running { "Stop" } else { "Start" }.into())
                                    .on_click(Self::act(cx, move |s| {
                                        s.set_running(device, !running)
                                    })),
                            )
                            .child(
                                small("disconnect", "Disconnect".into())
                                    .on_click(Self::act(cx, move |s| s.disconnect(device))),
                            ),
                    )
                    .children(lines)
            })
            .collect();
        let none = boxes.is_empty();
        let deed = |id: &'static str,
                    picture: Option<&'static str>,
                    run: fn(&mut Self),
                    cx: &mut Context<Self>| {
            chip(id, "", false)
                .h(px(tight(44.0)))
                .gap(px(tight(8.0)))
                .children(picture.map(|p| icon(p, wide(20.0), hue().text)))
                .child(id)
                .on_click(Self::act(cx, run))
        };
        let silent = !self.receivers.is_empty() && self.receivers.iter().all(|r| r.muted);
        let deeds = [
            deed("Add receiver", Some("plus"), Self::new_receiver, cx),
            deed(
                "Copy receiver",
                Some("copy"),
                |s| {
                    if s.has_receiver() {
                        s.copy_receiver(0.0)
                    }
                },
                cx,
            ),
            deed(
                "Add radio",
                Some("radio"),
                |s| {
                    s.open_settings("Radios");
                    s.tablet.wanted = Some(Sheet::AddRadio);
                },
                cx,
            ),
            deed(
                "Mute others",
                None,
                |s| {
                    if s.has_receiver() {
                        s.mute_all(|i, selected| i != selected)
                    }
                },
                cx,
            ),
            match silent {
                true => deed("Unmute all", None, |s| s.mute_all(|_, _| false), cx),
                false => deed(
                    "Mute all",
                    None,
                    |s| {
                        if s.has_receiver() {
                            s.mute_all(|_, _| true)
                        }
                    },
                    cx,
                ),
            },
            deed(
                if self.any_running() {
                    "Stop all radios"
                } else {
                    "Start all radios"
                },
                None,
                |s| {
                    if s.has_radio() {
                        s.toggle_all()
                    }
                },
                cx,
            ),
        ];
        column()
            .child(self.sheet_head("Radios and receivers", cx))
            .when(desk() && self.radios.len() > 1, |d| {
                d.child(dim("Click a radio or one of its receivers to use it here."))
            })
            .children(boxes)
            .when(none, |d| d.child(dim("No radio is connected.")))
            .child(columns(3, deeds))
    }

    /// What a finger that rests on the spectrum opens.
    pub fn signal_menu(&self, menu: Menu, cx: &mut Context<Self>) -> Stateful<Div> {
        let width = wide(300.0);
        let Menu {
            device,
            frequency,
            position,
            time,
        } = menu;
        let whole = (
            self.window.0,
            f32::from(self.tablet.edges.top) + self.window.1,
        );
        let count = if time.is_some() { 7.0 } else { 6.0 };
        let height = tight(58.0 + count * 50.0) + 8.0;
        let x = f32::from(position.x).min(whole.0 - width - 12.0);
        let y = f32::from(position.y).min(whole.1 - height).max(30.0);
        let entry = |picture: &'static str,
                     name: String,
                     cx: &mut Context<Self>,
                     run: Box<dyn Fn(&mut Self)>| {
            line()
                .id(SharedString::from(picture))
                .cursor_pointer()
                .child(icon(picture, wide(20.0), hue().text))
                .child(name)
                .on_click(Self::act(cx, move |s| {
                    s.menu = None;
                    run(s)
                }))
        };
        let mut entries = vec![
            entry(
                "listen",
                "Tune here".into(),
                cx,
                Box::new(move |s| s.tune_radio(device, frequency)),
            ),
            entry(
                "plus",
                "New receiver here".into(),
                cx,
                Box::new(move |s| s.add_receiver(device, frequency)),
            ),
        ];
        if let Some(time) = time {
            let ago = time.elapsed().as_secs();
            entries.push(entry(
                "hist",
                format!("Listen from here, {ago} s ago"),
                cx,
                Box::new(move |s| s.listen_from(device, frequency, time)),
            ));
        }
        entries.extend([
            entry(
                "mem",
                "Save frequency".into(),
                cx,
                Box::new(move |s| {
                    s.tune_radio(device, frequency);
                    s.save_memory();
                }),
            ),
            entry(
                "what",
                "What is this signal?".into(),
                cx,
                Box::new(move |s| s.identify_at(device, position)),
            ),
            entry(
                "ruler",
                "Measure".into(),
                cx,
                Box::new(|s| {
                    if !s.measuring.on {
                        s.toggle_measuring()
                    }
                }),
            ),
            entry(
                "log",
                "Log contact".into(),
                cx,
                Box::new(move |s| {
                    s.tune_radio(device, frequency);
                    s.start_contact();
                }),
            )
            .border_b_0(),
        ]);
        let name = self.radio(device).and_then(|r| {
            let names = self.look(r, r.center, r.span, false).names;
            let near = r.span / 60.0;
            let by = |n: &(f64, SharedString)| (n.0 - frequency).abs();
            let nearest = names.into_iter().min_by(|a, b| by(a).total_cmp(&by(b)));
            nearest.filter(|n| by(n) < near).map(|n| n.1)
        });
        let content = column()
            .id("signal menu")
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .px(px(tight(16.0)))
            .py(px(tight(8.0)))
            .rounded(px(tight(16.0)))
            .bg(rgb(hue().section))
            .border_1()
            .border_color(rgb(hue().popup))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .flex_none()
                    .h(px(tight(40.0)))
                    .justify_between()
                    .child(
                        self.label(format!("{} MHz", mhz(frequency)), "Spectrum menu", cx)
                            .font_weight(BOLD)
                            .text_color(rgb(hue().text_strong)),
                    )
                    .children(name.map(|n| dim(n).truncate())),
            )
            .children(entries);
        Self::cover("menu cover", cx, |s| s.menu = None).child(content)
    }

    // The sliders of the view

    /// 0 shows the whole band, 100 the least of it.
    pub fn zoom_part(&self) -> f32 {
        self.current().map_or(0.0, |r| {
            let deepest = (r.rate() / CLOSEST).ln();
            ((r.rate() / r.span).ln() / deepest * 100.0) as f32
        })
    }

    pub fn zoom_to_part(&mut self, percent: f32) {
        let Some((device, tuned)) = self.receiver().map(|r| (r.device, r.received())) else {
            return;
        };
        let Some(radio) = self.radio_mut(device) else {
            return;
        };
        let deepest = (radio.rate() / CLOSEST).ln();
        let span = radio.rate() / (deepest * f64::from(percent) / 100.0).exp();
        // The receiver stays in the picture if it was there.
        if (tuned - radio.center).abs() < radio.span / 2.0 && span < radio.span {
            radio.center = tuned;
        }
        radio.span = span;
        radio.fit();
    }

    pub fn speed_part(&self) -> f32 {
        let chosen = self.option("Speed");
        let place = SPEEDS.iter().position(|s| *s == chosen).unwrap_or(1);
        place as f32 * 50.0
    }

    pub fn set_speed_part(&mut self, percent: f32) {
        let speed = SPEEDS[((percent / 50.0).round() as usize).min(2)];
        if self.option("Speed") != speed {
            self.set_option("Speed", speed);
        }
    }
}

fn large_key(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    chip(id, label, on)
        .h(px(tight(56.0)))
        .rounded(px(tight(12.0)))
        .text_size(px(letters(18.0)))
        .font_weight(BOLD)
}

/// Round corners for a picture that lies in a sheet.
pub(super) fn rounded_in(radius: f32) -> Div {
    super::corners(radius, hue().section, None)
}
