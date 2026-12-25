// SPDX-License-Identifier: MPL-2.0

//! The page to listen: frequency, picture, and below it the few things that are changed all the time, with their values.
//! Touching one of them opens only what belongs to it, over the lower part of the screen.

use gpui::{
    AnyElement, Context, Div, Edges, Pixels, SharedString, Stateful, div, prelude::*, px, rgb,
};

use super::kit::*;
use super::{Page, Sheet};
use crate::panels::GROUPS;
use crate::ribbon::{AMATEUR, SERVICES};
use crate::screen::{khz, mhz};
use crate::station::*;
use crate::theme::*;
use crate::themes::Meter;

pub const STEPS: [f64; 6] = [100.0, 1e3, 2.5e3, 5e3, 12.5e3, 25e3];
/// Behind the groups of the saved frequencies.
const BANDS: usize = GROUPS.len();
const BEFORE: usize = BANDS + 1;

/// Chips in lines of so many, all with the same width.
fn chip_grid(chips: Vec<Stateful<Div>>, columns: usize) -> AnyElement {
    let mut chips = chips.into_iter().peekable();
    let mut lines = Vec::new();
    while chips.peek().is_some() {
        let mut line: Vec<_> = chips.by_ref().take(columns).map(Some).collect();
        line.resize_with(columns, || None);
        let line = line.into_iter().map(|c| match c {
            Some(chip) => chip.flex_1().px(px(0.0)).into_any_element(),
            None => div().flex_1().into_any_element(),
        });
        lines.push(row().gap(px(7.0)).children(line));
    }
    column()
        .flex_none()
        .px(px(SIDES))
        .py(px(5.0))
        .gap(px(7.0))
        .children(lines)
        .into_any_element()
}

impl Station {
    /// Lying on its side, the controls are beside the spectrum.
    pub fn listen_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let lies = area.0 > area.1;
        let beside = (area.0 * 0.46).clamp(310.0, 400.0);
        let (signal_width, width) = match lies {
            true => (area.0 - beside, beside),
            false => (area.0, area.0),
        };
        let past = self
            .current()
            .and_then(|radio| self.past_label(radio, cx))
            .map(|label| {
                label
                    .absolute()
                    .top(px(8.0))
                    .left(px(8.0))
                    .pl(px(12.0))
                    .bg(rgb(hue().popup))
            });
        let signal = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.signal_page((signal_width, area.1), cx))
            .children(past)
            .children(self.message());
        let top = self.listen_top(cx);
        let frequency = self.frequency_box(width, cx);
        let below = self.receiver().is_some().then(|| self.listen_buttons(cx));
        if lies {
            let controls = column()
                .id("beside")
                .flex_none()
                .w(px(beside))
                .min_h_0()
                .overflow_y_scroll()
                .border_l_1()
                .border_color(rgb(hue().edge))
                .child(top)
                .children(frequency)
                .children(below);
            return row()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .child(signal)
                .child(controls)
                .into_any_element();
        }
        column()
            .flex_1()
            .min_h_0()
            .child(top)
            .children(frequency)
            .child(signal)
            .children(below)
            .into_any_element()
    }

    /// Which radio it is, the saved frequencies, and recording.
    fn listen_top(&self, cx: &mut Context<Self>) -> Div {
        let (name, lamp) = match self.current().or(self.radios.first()) {
            Some(radio) => {
                let lamp = match radio.running && radio.problem().is_none() {
                    true => 0x5fbf63,
                    false => hue().transmit,
                };
                (radio.name(), lamp)
            }
            None => ("Add a radio".into(), hue().mark),
        };
        let several = self.receivers.len() > 1;
        let number = several.then(|| bold(format!("RX {}", self.selected() + 1)).flex_none());
        let recording = self.is_on(RECORDINGS[0]);
        let red = if recording {
            hue().transmit_text
        } else {
            hue().text
        };
        row()
            .flex_none()
            .relative()
            .h(px(52.0))
            .px(px(12.0))
            .child(Self::stays(cx))
            .gap(px(8.0))
            .child(
                chip("radio and receivers", "", false)
                    .flex_initial()
                    .min_w_0()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_none()
                            .size(px(9.0))
                            .rounded(px(4.5))
                            .bg(rgb(lamp)),
                    )
                    .child(div().min_w_0().truncate().child(name))
                    .children(number)
                    .child(icon("down", 13.0, hue().text_dim))
                    .on_click(Self::act(cx, |s| match s.radios.is_empty() {
                        true => s.dialog = Some(Dialog::Radios),
                        false => s.open_sheet(Sheet::Radios),
                    })),
            )
            .child(div().flex_1())
            .child(
                chip_icon("saved", "star", false)
                    .on_click(Self::act(cx, |s| s.open_sheet(Sheet::Saved))),
            )
            .child(
                chip("record", "", false)
                    .gap(px(7.0))
                    .text_color(rgb(red))
                    .when(recording, |d| d.bg(rgb(hue().transmit_panel)))
                    .child(
                        div()
                            .size(px(9.0))
                            .rounded(px(if recording { 1.0 } else { 4.5 }))
                            .bg(rgb(hue().transmit)),
                    )
                    .child("REC")
                    .on_click(Self::act(cx, |s| {
                        if s.has_receiver() {
                            s.toggle(RECORDINGS[0])
                        }
                    })),
            )
    }

    /// The large frequency and the level.
    fn frequency_box(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let (rx, radio) = (self.receiver()?, self.current()?);
        let level = self.level(rx);
        let unit = if radio.is_sample() { "dBm" } else { "dB" };
        let strength = match level {
            Some((db, _)) => format!("{db:.0} {unit}").replace('-', "\u{2212}"),
            None if radio.running => "Elsewhere".into(),
            None => "Stopped".into(),
        };
        // Nine digits of 24 and two gaps, or up to two digits more.
        let digits = match rx.received() {
            hz if hz >= 1e10 => 288.0,
            hz if hz >= 1e9 => 262.0,
            _ => 234.0,
        };
        let scale = ((width - 2.0 * SIDES - 8.0) / digits).clamp(0.8, 1.45);
        let (fraction, color) = (self.fraction(level), radio.color());
        // The other meters belong to their themes.
        let meter = match theme().meter {
            Meter::Bar => self.meter(fraction, rx.peak, color, 9.0),
            _ => self.signal_meter(fraction, rx.peak, color),
        };
        Some(
            column()
                .flex_none()
                .px(px(SIDES))
                .pb(px(8.0))
                .whitespace_nowrap()
                .child(self.digits(self.selected(), scale, cx))
                .child(
                    row()
                        .gap(px(10.0))
                        .child(div().flex_1().min_w_0().child(meter))
                        .child(
                            row()
                                .flex_none()
                                .justify_end()
                                .w(px(68.0))
                                .text_color(rgb(hue().text_soft))
                                .child(strength),
                        ),
                ),
        )
    }

    /// The values below the picture, the volume and the steps.
    fn listen_buttons(&self, cx: &mut Context<Self>) -> Div {
        let rx = self.receiver();
        let (mode, filter, muted, volume) = rx.map_or(("", 0.0, false, 0.0), |r| {
            (r.mode.label(), r.width, r.muted, r.volume)
        });
        let values = [
            ("Mode", mode.into(), Sheet::Mode),
            ("Filter", format!("{filter} kHz"), Sheet::Filter),
            ("Squelch", self.squelch_words(), Sheet::Squelch),
            ("Gain", self.gain_words(), Sheet::Gain),
        ]
        .map(|(name, value, sheet)| {
            let on = self.phone.sheet == Some(sheet);
            let soft = if on {
                hue().selected_text
            } else {
                hue().text_dim
            };
            chip(name, "", on)
                .flex_1()
                .flex_col()
                .h(px(54.0))
                .px(px(2.0))
                .overflow_hidden()
                // The empty label of the button takes no place.
                .line_height(px(0.0))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.0))
                        .line_height(px(17.0))
                        .text_color(rgb(soft))
                        .child(name),
                )
                .child(
                    bold(value.replace('-', "\u{2212}"))
                        .flex_none()
                        .line_height(px(21.0)),
                )
                .on_click(Self::act(cx, move |s| s.open_sheet(sheet)))
        });
        let wide = |id: &'static str, label: SharedString, share: f32| {
            chip(id, label, false)
                .flex_1()
                .flex_grow(share)
                .h(px(46.0))
                .text_size(px(17.0))
        };
        let speaker = if muted { "mute" } else { "sound" };
        let color = if muted {
            hue().transmit_text
        } else {
            hue().text
        };
        column()
            .flex_none()
            .px(px(10.0))
            .pt(px(8.0))
            .pb(px(8.0))
            .gap(px(4.0))
            .relative()
            .child(Self::stays(cx))
            .child(row().gap(px(7.0)).children(values))
            .child(
                row()
                    .h(px(46.0))
                    .gap(px(6.0))
                    .child(
                        row()
                            .id("mute selected")
                            .flex_none()
                            .justify_center()
                            .size(px(HIGH))
                            .cursor_pointer()
                            .child(icon(speaker, 23.0, color))
                            .on_click(Self::act(cx, Self::toggle_mute)),
                    )
                    .child(self.slider(Slider::Volume, cx))
                    .child(
                        row()
                            .flex_none()
                            .justify_end()
                            .w(px(54.0))
                            .pr(px(6.0))
                            .child(match muted {
                                true => "Muted".to_string(),
                                false => format!("{volume:.0} %"),
                            }),
                    ),
            )
            .child(
                row()
                    .gap(px(7.0))
                    .child(
                        wide("step down", "\u{2212}".into(), 1.0)
                            .on_click(Self::act(cx, |s| s.nudge(-1.0))),
                    )
                    .child(
                        wide("step", format!("{} kHz", self.step / 1e3).into(), 1.6)
                            .on_click(Self::act(cx, |s| s.open_sheet(Sheet::Step))),
                    )
                    .child(
                        wide("step up", "+".into(), 1.0).on_click(Self::act(cx, |s| s.nudge(1.0))),
                    ),
            )
    }

    pub fn close_sheet(&mut self) {
        self.phone.sheet = None;
    }

    /// What was opened over the lower part of the page.
    pub(super) fn listen_sheet(
        &self,
        sheet: Sheet,
        insets: Edges<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (title, content): (&'static str, Vec<AnyElement>) = match sheet {
            Sheet::Radios => ("Radio and receivers", self.radio_lines(cx)),
            Sheet::Saved => ("Saved frequencies", self.saved_lines(cx)),
            Sheet::Mode => ("Mode and filter", self.mode_lines(cx)),
            Sheet::Filter => ("Filter and noise", self.filter_lines(cx)),
            Sheet::Squelch => ("Squelch", self.squelch_lines(cx)),
            Sheet::Gain => ("Gain", self.gain_lines(cx)),
            Sheet::Step => ("Step", self.step_lines(cx)),
            Sheet::View => ("Spectrum and waterfall", self.view_lines(cx)),
            Sheet::Rewind => ("Rewind", self.rewind_lines(cx)),
        };
        let edit = (sheet == Sheet::Saved).then(|| {
            flat("edit saved", "Edit").on_click(Self::act(cx, |s| s.open_page(Page::Memories)))
        });
        self.sheet(insets, title, edit, content, cx)
    }

    fn radio_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut lines = Vec::new();
        for radio in &self.radios {
            let (device, running) = (radio.device, radio.running);
            let state = match radio.problem() {
                Some(problem) => problem.to_string(),
                None if running => radio.info(),
                None => "Stopped".into(),
            };
            let name = if running { "Stop" } else { "Start" };
            lines.push(
                entry(("sheet radio", device))
                    .child(square(radio.color(), 12.0).rounded(px(6.0)))
                    .child(two_lines(radio.name(), state))
                    .child(
                        chip(("run", device), name, false)
                            .on_click(Self::act(cx, move |s| s.set_running(device, !running))),
                    )
                    .on_click(Self::act(cx, move |s| {
                        if let Err(e) = s.select_radio(device) {
                            s.say(e);
                        }
                    }))
                    .into_any_element(),
            );
        }
        let several = self.receivers.len() > 1;
        for (i, rx) in self.receivers.iter().enumerate() {
            let selected = i == self.selected();
            let hz = mhz(rx.frequency + self.shown_offset(rx));
            let state = match (rx.muted, self.is_audible(rx)) {
                (true, _) => "Muted",
                (_, true) => "Listening",
                _ => "Silent",
            };
            let color = self.radio(rx.device).map_or(hue().mark, |r| r.color());
            let speaker = if rx.muted { "mute" } else { "sound" };
            let small = |id: &'static str, picture: &'static str| {
                row()
                    .id((id, i))
                    .flex_none()
                    .justify_center()
                    .size(px(HIGH))
                    .cursor_pointer()
                    .child(icon(picture, 20.0, hue().text_soft))
            };
            lines.push(
                entry(("sheet receiver", i))
                    .when(selected, |d| d.bg(rgb(hue().row_selected)))
                    .child(bold((i + 1).to_string()).w(px(12.0)).text_color(rgb(color)))
                    .child(two_lines(format!("{hz} {}", rx.mode.label()), state))
                    .child(
                        small("mute receiver", speaker).on_click(Self::act(cx, move |s| {
                            if let Some(rx) = s.receivers.get_mut(i) {
                                rx.set_muted(!rx.muted);
                            }
                            s.sync();
                        })),
                    )
                    .when(several, |d| {
                        d.child(small("close receiver", "close").on_click(Self::act(
                            cx,
                            move |s| {
                                if i < s.receivers.len() {
                                    s.close_receiver(i);
                                }
                            },
                        )))
                    })
                    .on_click(Self::act(cx, move |s| {
                        if i < s.receivers.len() {
                            s.select(i);
                        }
                    }))
                    .into_any_element(),
            );
        }
        lines.push(self.plus_line("Add receiver", cx, Self::new_receiver));
        lines.push(self.plus_line("Add or change a radio", cx, |s| {
            s.close_sheet();
            s.dialog = Some(Dialog::Radios);
        }));
        if several {
            lines.push(self.deed_line("Mute all others", "", cx, |s| {
                s.mute_all(|i, selected| i != selected)
            }));
        }
        lines.push(self.deed_line("Spectrum and waterfall", "", cx, |s| {
            s.open_sheet(Sheet::View)
        }));
        lines
    }

    /// A line that adds something.
    fn plus_line(
        &self,
        name: impl Into<SharedString>,
        cx: &mut Context<Self>,
        deed: fn(&mut Self),
    ) -> AnyElement {
        let name = name.into();
        entry(name.clone())
            .child(icon("plus", 18.0, hue().text))
            .child(name)
            .on_click(Self::act(cx, deed))
            .into_any_element()
    }

    /// A frequency that can be chosen.
    fn frequency_line(
        &self,
        id: (&'static str, usize),
        name: impl Into<SharedString>,
        (hz, mode): (f64, Mode),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let here = self
            .receiver()
            .is_some_and(|r| (r.frequency - hz).abs() < 1.0);
        entry(id)
            .when(here, |d| d.bg(rgb(hue().row_selected)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(16.0))
                    .child(name.into()),
            )
            .child(dim(mode.label()).flex_none())
            .child(row().flex_none().justify_end().w(px(86.0)).child(mhz(hz)))
            .on_click(Self::act(cx, move |s| {
                s.close_sheet();
                if s.has_receiver() {
                    s.jump_with(hz, mode)
                }
            }))
    }

    fn saved_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.phone.saved;
        let names = GROUPS.into_iter().chain(["Bands", "Before"]);
        let chips: Vec<_> = names
            .enumerate()
            .map(|(i, name)| {
                chip(name, name, i == shown).on_click(Self::act(cx, move |s| s.phone.saved = i))
            })
            .collect();
        let mut lines = vec![strip("saved groups", chips).into_any_element()];
        match shown {
            BANDS => {
                let all = AMATEUR.iter().chain(&SERVICES).enumerate();
                lines.extend(all.map(|(i, (name, mhz, mode))| {
                    let hz = (mhz * 1e6).round();
                    self.frequency_line(("band", i), *name, (hz, *mode), cx)
                        .into_any_element()
                }));
            }
            BEFORE => {
                let all = self.history.iter().enumerate();
                lines.extend(all.map(|(i, past)| {
                    let past = *past;
                    self.frequency_line(("before", i), "Listened before", (past.0, past.1), cx)
                        .on_click(Self::act(cx, move |s| {
                            s.close_sheet();
                            s.go_back_to(past)
                        }))
                        .into_any_element()
                }));
                if self.history.is_empty() {
                    lines
                        .push(remark("You have not changed the frequency yet.").into_any_element());
                }
            }
            _ => {
                if let Some(rx) = self.receiver() {
                    let name = format!("Save {} {}", mhz(rx.frequency), rx.mode.label());
                    lines.push(self.plus_line(name, cx, |s| {
                        // Where it is saved is where it can be seen.
                        s.set_choice("Group", s.phone.saved);
                        s.save_memory();
                    }));
                }
                let fits = |m: &&crate::records::Memory| shown == 0 || m.group == GROUPS[shown];
                let found: Vec<_> = self.memories.iter().filter(fits).collect();
                if found.is_empty() {
                    lines.push(remark("Nothing is saved here yet.").into_any_element());
                }
                lines.extend(found.into_iter().enumerate().map(|(i, m)| {
                    self.frequency_line(("saved", i), m.name.clone(), (m.frequency, m.mode), cx)
                        .into_any_element()
                }));
            }
        }
        lines
    }

    fn width_words(&self) -> String {
        self.receiver()
            .map_or(String::new(), |r| format!("{} kHz", r.width))
    }

    fn mode_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mode = self.receiver().map(|r| r.mode);
        let modes = [
            Mode::Nfm,
            Mode::Wfm,
            Mode::Am,
            Mode::Usb,
            Mode::Lsb,
            Mode::Cw,
        ];
        let modes = modes.map(|m| {
            chip(m.label(), m.label(), mode == Some(m))
                .on_click(Self::act(cx, move |s| s.set_mode(m)))
        });
        vec![
            chip_grid(modes.into(), 3),
            self.sheet_slider("Filter", Slider::Width, self.width_words(), cx),
            self.noise_line("Noise reduction", "Reduction", Slider::Reduction, cx),
        ]
    }

    /// Something against noise: its switch, and below it how much of it.
    fn noise_line(
        &self,
        label: &'static str,
        key: &'static str,
        slider: Slider,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = match slider {
            Slider::Reduction => format!("{:.0} dB", self.value(slider) * 0.3),
            Slider::Notch => match self.notch_frequency() {
                0.0 => "Auto".into(),
                hz => format!("{hz:.0} Hz"),
            },
            _ => format!("{:.0}", self.value(slider)),
        };
        let on = self.is_on(key);
        column()
            .flex_none()
            .child(self.switch_line(label, key, cx))
            .when(on, |d| {
                d.child(self.sheet_slider("Amount", slider, value, cx))
            })
            .into_any_element()
    }

    fn filter_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((rx, radio)) = self.receiver().zip(self.current()) else {
            return Vec::new();
        };
        let padded = |content: Div| {
            div()
                .flex_none()
                .px(px(SIDES))
                .child(content)
                .into_any_element()
        };
        vec![
            padded(self.filter(rx, radio)),
            self.sheet_slider("Width", Slider::Width, self.width_words(), cx),
            self.noise_line("Noise reduction", "Reduction", Slider::Reduction, cx),
            self.noise_line("Noise blanker", "Blanker", Slider::Blanker, cx),
            self.noise_line("Notch", "Notch", Slider::Notch, cx),
            padded(
                self.audio_spectrum(rx, radio, self.level(rx), cx)
                    .pt(px(12.0)),
            ),
        ]
    }

    fn squelch_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.sheet_slider("Squelch", Slider::Squelch, self.squelch_words(), cx),
            remark("Silent below this level. All the way to the left it is off.")
                .into_any_element(),
        ]
    }

    fn gain_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.sheet_slider("RF gain", Slider::Gain, self.gain_words(), cx),
            self.option_line("AGC", "AGC", cx),
            self.option_line("Bandwidth of the radio", "Bandwidth", cx),
        ]
    }

    fn step_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let steps = STEPS.map(|step| {
            let name = format!("{} kHz", step / 1e3);
            chip(name.clone(), name, self.step == step).on_click(Self::act(cx, move |s| {
                s.step = step;
                s.unsaved = true;
            }))
        });
        vec![
            chip_grid(steps.into(), 3),
            self.switch_line("Lock the frequency", "Frequency lock", cx),
            self.switch_line("Keep the frequency in the middle", "Center lock", cx),
        ]
    }

    fn view_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(radio) = self.current() else {
            return vec![remark("Connect a radio first.").into_any_element()];
        };
        let device = radio.device;
        let unit = if radio.is_sample() { "dBm" } else { "dB" };
        let (floor, contrast) = radio
            .scope
            .borrow()
            .colors(self.value(Slider::Floor), self.value(Slider::Contrast));
        let zoom = entry("zoom")
            .cursor_default()
            .child(div().flex_1().child("Shown"))
            .child(
                chip("wider", "\u{2212}", false)
                    .on_click(Self::act(cx, move |s| s.zoom(device, 1))),
            )
            .child(row().justify_center().w(px(82.0)).child(khz(radio.span)))
            .child(
                chip("narrower", "+", false).on_click(Self::act(cx, move |s| s.zoom(device, -1))),
            );
        let floor = format!("{floor:.0} {unit}").replace('-', "\u{2212}");
        vec![
            zoom.into_any_element(),
            self.sheet_slider("Floor", Slider::Floor, floor, cx),
            self.sheet_slider(
                "Contrast",
                Slider::Contrast,
                format!("{contrast:.0} dB"),
                cx,
            ),
            self.option_line("Speed", "Speed", cx),
            self.option_line("Colors", "Colors", cx),
            self.switch_line("Peak hold", "Peak hold", cx),
            self.switch_line("Band plan", "Band plan", cx),
            self.switch_line("Signal names", "Signal names", cx),
            self.switch_line("Level scale", "Level scale", cx),
            self.switch_line("Overview of the band", "Navigator", cx),
            self.switch_line("Persistence", "Persistence", cx),
            self.switch_line("3D view", "3D view", cx),
            self.option_line("Signal display", "Signal display", cx),
            self.option_line("Level range", "Level range", cx),
            self.option_line("Smoothing", "Smoothing", cx),
            self.option_line("Resolution", "Resolution", cx),
            self.option_line("Window", "Window", cx),
            self.deed_line("Measure a signal", "", cx, |s| {
                s.close_sheet();
                if s.has_receiver() {
                    s.toggle_measuring()
                }
            }),
            self.deed_line("What is this signal?", "", cx, |s| {
                s.close_sheet();
                if s.has_receiver() {
                    s.identify()
                }
            }),
        ]
    }

    fn rewind_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ago = self.current().and_then(Radio::seconds_ago);
        let words = match ago {
            Some(seconds) => format!("You hear what was {seconds:.0} s ago."),
            None => "You hear what is received now.".into(),
        };
        let buttons = vec![
            chip("rewind", "Back 10 s", false).on_click(Self::act(cx, Self::jump_back)),
            chip("ahead", "Ahead 10 s", false).on_click(Self::act(cx, Self::jump_ahead)),
            chip("live", "Live", ago.is_none()).on_click(Self::act(cx, Self::go_live)),
        ];
        vec![
            remark(words).into_any_element(),
            chip_grid(buttons, 3),
            self.option_line("How much is kept", crate::rewind::KEEP, cx),
            remark("The last minutes stay in memory, so you can go back to a call you missed.")
                .into_any_element(),
        ]
    }
}
