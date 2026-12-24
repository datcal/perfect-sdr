// SPDX-License-Identifier: MPL-2.0

//! The controls of the selected receiver, at the left of the Receive screen.

use gpui::{
    Bounds, ClickEvent, Context, CursorStyle, Div, PathBuilder, Pixels, ScrollEvent, Stateful,
    canvas, div, fill, point, prelude::*, px, relative, rgb, rgba, size,
};

use crate::borders::Part;
use crate::draw::drawing;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

impl Station {
    /// A section that can be folded. Its value stays in the headline.
    fn fold(
        &self,
        name: &'static str,
        help: &'static str,
        value: String,
        content: Div,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = self.unfolded.contains(name);
        let color = if value == "Off" { 0x8d8d8d } else { TEXT };
        let arrow = drawing(9.0, move |b| {
            let line = if open {
                [(1.0, 3.0), (4.5, 6.5), (8.0, 3.0)]
            } else {
                [(3.0, 1.0), (6.5, 4.5), (3.0, 8.0)]
            };
            b.shape(&line, Some(1.5), rgb(DIM));
        });
        let head = row()
            .id("headline")
            .flex_1()
            .min_w_0()
            .h(px(27.0))
            .px(px(12.0))
            .gap(px(8.0))
            .bg(rgb(0x262626))
            .hover(|d| d.bg(rgb(BUTTON)))
            .cursor_pointer()
            .child(div().size(px(9.0)).flex_none().child(arrow))
            .child(bold(name))
            .child(div().flex_1())
            .child(div().text_color(rgb(color)).child(value))
            .on_click(Self::act(cx, move |s| {
                if !s.unfolded.remove(name) {
                    s.unfolded.insert(name);
                }
            }));
        column()
            .id(name)
            .flex_none()
            .border_t_1()
            .border_color(rgb(LINE))
            .child(row().child(head).children(self.info(help, cx)))
            .when(open, |d| {
                d.child(content.px(px(12.0)).pt(px(2.0)).pb(px(9.0)))
            })
    }

    pub fn controls(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let panel = column()
            .id("controls")
            .flex_none()
            .w(px(self.extent(Part::Controls)))
            .bg(rgb(PANEL))
            .overflow_y_scroll();
        let (Some(rx), Some(radio)) = (self.receiver(), self.current()) else {
            return panel.p(px(12.0)).child(dim("No receiver"));
        };
        let sample = radio.is_sample();
        let unit = if sample { "dBm" } else { "dB" };
        let level = self.level(rx);

        let head = row()
            .gap(px(8.0))
            .child(square(radio.color, 10.0))
            .child(bold(format!("Receiver {}", self.selected + 1)))
            .child(dim(radio.name()).min_w_0().truncate())
            .children(self.info("Frequency", cx))
            .child(div().flex_1())
            .children(self.out_button(Module::Controls, cx))
            .children(self.inside.is_none().then(|| {
                close("close controls")
                    .mr(px(-8.0))
                    .on_click(Self::act(cx, |s| s.toggle("Controls")))
            }));

        let (strength, snr) = match level {
            None => ("Stopped".to_string(), String::new()),
            Some((db, above)) if above > 3.0 => {
                (format!("{db:.0} {unit}"), format!("SNR {above:.0} dB"))
            }
            Some((db, _)) => (format!("{db:.0} {unit}"), String::new()),
        };
        let scale = [
            (0.0, "S1"),
            (0.123, "3"),
            (0.246, "5"),
            (0.37, "7"),
            (0.53, "9"),
            (0.69, "+20"),
            (0.845, "+40"),
            (1.0, "+60"),
        ];
        let s_meter = column()
            .child(self.meter(self.fraction(level), rx.peak, radio.color, 11.0))
            .child(
                div()
                    .relative()
                    .h(px(20.0))
                    .text_size(px(12.0))
                    .line_height(px(14.0))
                    .text_color(rgb(DIM))
                    .children(scale.map(|(x, text)| {
                        let shift = if x == 0.0 {
                            0.0
                        } else if x == 1.0 {
                            -28.0
                        } else {
                            -14.0
                        };
                        let place = div()
                            .absolute()
                            .left(relative(x))
                            .ml(px(shift))
                            .w(px(28.0))
                            .flex()
                            .flex_col();
                        let place = if x == 0.0 {
                            place.items_start()
                        } else if x == 1.0 {
                            place.items_end()
                        } else {
                            place.items_center()
                        };
                        place
                            .child(div().w(px(1.0)).h(px(4.0)).mt(px(1.0)).bg(rgb(0x8d8d8d)))
                            .child(text)
                    })),
            );
        let number = |s: Slider| self.value(s);
        let amount = |text: String, width: f32| {
            row()
                .justify_end()
                .w(px(width))
                .flex_none()
                .whitespace_nowrap()
                .text_color(rgb(VALUE))
                .child(text)
        };
        let volume = row()
            .gap(px(8.0))
            .child(
                button("mute", if rx.muted { "Muted" } else { "Mute" }, rx.muted)
                    .w(px(58.0))
                    .flex_none()
                    .on_click(Self::act(cx, |s| {
                        if let Some(rx) = s.receivers.get_mut(s.selected) {
                            rx.muted = !rx.muted;
                        }
                        s.sync();
                    })),
            )
            .child(self.slider(Slider::Volume, cx))
            .child(amount(format!("{:.0} %", rx.volume), 40.0))
            .children(self.info("Volume", cx));

        let squelch = match number(Slider::Squelch) {
            0.0 => "Off".into(),
            v if sample => format!("{:.0} dBm", v - 128.0),
            v => format!("{:.0} dB", v * 0.8 - 80.0),
        };
        let gain = match (&radio.source, number(Slider::Gain)) {
            (_, 0.0) => "Auto".into(),
            (Source::Sample { .. }, v) => format!("{:.1} dB", v * 0.496),
            (Source::Live { status, .. }, v) => {
                let steps = status.receiver.as_ref().map_or(29, |r| r.gain_count) as f32;
                match (v / 100.0 * steps).round() {
                    0.0 => "Auto".into(),
                    step => format!("{step:.0} of {steps:.0}"),
                }
            }
        };
        let (floor, contrast) = radio
            .scope
            .borrow()
            .colors(number(Slider::Floor), number(Slider::Contrast));

        let grid = |buttons: Vec<Stateful<Div>>, columns: usize| {
            let mut buttons = buttons
                .into_iter()
                .map(|b| b.flex_1().px(px(0.0)))
                .peekable();
            let mut lines = Vec::new();
            while buttons.peek().is_some() {
                lines.push(
                    row()
                        .gap(px(4.0))
                        .children(buttons.by_ref().take(columns).collect::<Vec<_>>()),
                );
            }
            column().gap(px(4.0)).children(lines)
        };
        let modes = [
            Mode::Am,
            Mode::Nfm,
            Mode::Wfm,
            Mode::Usb,
            Mode::Lsb,
            Mode::Cw,
        ]
        .map(|m| {
            button(m.label(), m.label(), m == rx.mode)
                .on_click(Self::act(cx, move |s| s.set_mode(m)))
        });
        let speeds = ["Off", "Fast", "Medium", "Slow"].map(|o| {
            button(o, o, self.option("AGC") == o)
                .on_click(Self::act(cx, move |s| s.set_option("AGC", o)))
        });
        let single = |slider: Slider, text: &String, cx: &mut Context<Self>| {
            column().child(
                row()
                    .gap(px(10.0))
                    .child(self.slider(slider, cx))
                    .child(amount(text.clone(), 64.0)),
            )
        };
        let switched = |key: &'static str, slider: Slider, text: String, cx: &mut Context<Self>| {
            let on = button("on", "On", self.is_on(key))
                .flex_none()
                .on_click(Self::act(cx, move |s| s.toggle(key)));
            column().child(
                row()
                    .gap(px(10.0))
                    .child(on)
                    .child(self.slider(slider, cx))
                    .child(amount(text, 44.0)),
            )
        };
        let state = |key: &str, text: String| if self.is_on(key) { text } else { "Off".into() };

        let reduction = format!("{:.0} dB", number(Slider::Reduction) * 0.3);
        let blanker = format!("{:.0}", number(Slider::Blanker));
        let notch = format!("{:.0}", number(Slider::Notch));
        let filter = column()
            .child(self.filter(rx, radio))
            .child(row().child(self.slider(Slider::Width, cx)));
        let waterfall = column()
            .child(self.slider_row("Floor", Slider::Floor, format!("{floor:.0} {unit}"), cx))
            .child(self.slider_row(
                "Contrast",
                Slider::Contrast,
                format!("{contrast:.0} dB"),
                cx,
            ));
        let (squelch_row, gain_row) = (
            single(Slider::Squelch, &squelch, cx),
            single(Slider::Gain, &gain, cx),
        );
        let reduction_row = switched("Reduction", Slider::Reduction, reduction.clone(), cx);
        let blanker_row = switched("Blanker", Slider::Blanker, blanker.clone(), cx);
        let notch_row = switched("Notch", Slider::Notch, notch, cx);

        panel
            .child(
                column()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(6.0))
                    .gap(px(7.0))
                    .child(column().child(head).child(self.digits(rx.frequency, cx)))
                    .child(
                        column().child(s_meter).child(
                            row()
                                .justify_between()
                                .mt(px(3.0))
                                .child(strength)
                                .child(self.label(snr, "Signal level", cx).text_color(rgb(DIM))),
                        ),
                    )
                    .child(volume)
                    .child(self.audio_spectrum(rx, radio, level, cx)),
            )
            .child(self.fold(
                "Mode",
                "Mode",
                rx.mode.label().into(),
                grid(modes.into(), 3),
                cx,
            ))
            .child(self.fold("Filter", "Filter", format!("{} kHz", rx.width), filter, cx))
            .child(self.fold(
                "AGC",
                "AGC",
                self.option("AGC").into(),
                grid(speeds.into(), 4),
                cx,
            ))
            .child(self.fold("RF gain", "RF gain", gain, gain_row, cx))
            .child(self.fold("Squelch", "Squelch", squelch, squelch_row, cx))
            .child(self.fold(
                "Noise reduction",
                "Reduction",
                state("Reduction", reduction),
                reduction_row,
                cx,
            ))
            .child(self.fold(
                "Noise blanker",
                "Blanker",
                state("Blanker", blanker),
                blanker_row,
                cx,
            ))
            .child(self.fold("Notch", "Notch", state("Notch", "On".into()), notch_row, cx))
            .child(self.fold(
                "Waterfall",
                "Waterfall",
                self.option("Colors").into(),
                waterfall,
                cx,
            ))
    }

    /// What is heard, by tone. Made up for the sample radios; the sound of a real one is not measured yet.
    fn audio_spectrum(
        &self,
        rx: &Receiver,
        radio: &Radio,
        level: Option<(f32, f32)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let sample = radio.is_sample();
        let loud = sample && !rx.muted && level.is_some_and(|l| l.1 > 10.0);
        let time = (self.ticks / 6 % 997) as f32;
        let color = radio.color;
        let picture = drawing(262.0, move |b| {
            for x in [40.0, 95.0, 150.0, 205.0] {
                b.rect(x, 0.0, 1.0, 62.0, rgb(0x262626));
            }
            for y in [21.0, 42.0] {
                b.rect(0.0, y, 262.0, 1.0, rgb(0x262626));
            }
            if !sample {
                return;
            }
            let curve = (0..=52).map(|i| {
                let x = i as f32 * 5.0;
                let voice = (-((x - 80.0 - 18.0 * (time * 0.13).sin()) / 62.0).powi(2)).exp();
                let height = if loud {
                    48.0 * voice * (0.55 + 0.45 * (x * 0.31 + time * 0.21).sin().abs())
                        + 3.0 * (x + time).sin().abs()
                } else {
                    1.5 * (x * 1.9 + time).sin().abs()
                };
                (x, 60.0 - height)
            });
            let curve: Vec<_> = curve.collect();
            let mut area = curve.clone();
            area.extend([(262.0, 62.0), (0.0, 62.0)]);
            b.shape(&area, None, gpui::Hsla::from(rgb(color)).opacity(0.22));
            b.shape(&curve, Some(1.2), rgb(color));
        });
        column()
            .child(
                div()
                    .relative()
                    .h(px(62.0))
                    .overflow_hidden()
                    .bg(rgb(0x000000))
                    .child(picture)
                    .when(!sample, |d| {
                        d.child(
                            dim("Not measured yet")
                                .absolute()
                                .left(px(8.0))
                                .top(px(22.0)),
                        )
                    }),
            )
            .child(
                row()
                    .justify_between()
                    .pt(px(1.0))
                    .text_size(px(12.0))
                    .text_color(rgb(DIM))
                    .child(self.label("Audio", "Audio spectrum", cx))
                    .child("300 Hz")
                    .child("1 kHz")
                    .child("3 kHz"),
            )
    }

    fn digits(&self, hz: f64, cx: &mut Context<Self>) -> Div {
        let big = row()
            .mt(px(2.0))
            .mx(px(-3.0))
            .h(px(46.0))
            .text_size(px(40.0))
            .line_height(px(46.0));
        if !self.entry.is_empty() {
            return big
                .pl(px(3.0))
                .child(self.entry.clone())
                .child(dim("MHz").ml(px(8.0)).text_size(px(18.0)));
        }
        let text = format!("{hz:09.0}");
        let count = text.len();
        let first = text.find(|c| c != '0').unwrap_or(count);
        let places = self.places.clone();
        let digits: Vec<_> = text
            .chars()
            .enumerate()
            .map(|(i, digit)| {
                let place = count - 1 - i;
                let worth = 10f64.powi(place as i32);
                let color = if i < first {
                    0x5a5a5a
                } else if place < 3 {
                    DIM
                } else {
                    0xffffff
                };
                div()
                    .id(("digit", place))
                    .flex()
                    .justify_center()
                    .w(px(24.0))
                    .h(px(46.0))
                    .rounded(px(2.0))
                    .cursor(CursorStyle::ResizeUpDown)
                    .hover(|d| d.bg(rgb(0x3b3b3b)))
                    .text_color(rgb(color))
                    .when(place == 6 || place == 3, |d| d.mr(px(9.0)))
                    .child(digit.to_string())
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        let middle = this
                            .places
                            .borrow()
                            .get(&Place::Digits)
                            .map(|b| b.center().y);
                        let down = middle.is_some_and(|y| event.position().y > y);
                        this.shift(if down { -worth } else { worth });
                        cx.notify();
                    }))
                    .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                        cx.stop_propagation();
                        let steps = this.scroll_steps(&event.delta);
                        if steps != 0.0 {
                            this.shift(steps * worth);
                            cx.notify();
                        }
                    }))
            })
            .collect();
        big.relative()
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Digits, bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(digits)
    }

    fn shift(&mut self, hz: f64) {
        if let Some(frequency) = self.receiver().map(|r| r.frequency) {
            self.tune(frequency + hz);
        }
    }

    /// The channel filter drawn over the signal.
    fn filter(&self, rx: &Receiver, radio: &Radio) -> Div {
        let (low, high) = rx.edges();
        let middle = rx.frequency + (low + high) / 2.0;
        // The widest filter takes 208 of 262 pixels.
        let half = rx.mode.widest() * 1e3 * 131.0 / 208.0;
        let levels = radio
            .scope
            .borrow()
            .section(middle - half, middle + half, 88);
        let filter = (rx.width / rx.mode.widest() * 104.0) as f32;
        let color = radio.color;
        div().w_full().h(px(66.0)).bg(rgb(0x000000)).child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, (), window, _| {
                    let at = |x: f32, y: f32| {
                        point(
                            bounds.origin.x + bounds.size.width * (x / 262.0),
                            bounds.origin.y + px(y),
                        )
                    };
                    let line = |from: gpui::Point<Pixels>, w: Pixels, h: Pixels| {
                        fill(
                            Bounds {
                                origin: from,
                                size: size(w, h),
                            },
                            rgb(0x262626),
                        )
                    };
                    for x in [44.0, 87.0, 131.0, 175.0, 218.0] {
                        window.paint_quad(line(at(x, 0.0), px(1.0), px(66.0)));
                    }
                    for y in [22.0, 44.0] {
                        window.paint_quad(line(at(0.0, y), bounds.size.width, px(1.0)));
                    }
                    let shape = [
                        (-filter - 7.0, 66.0),
                        (-filter, 9.0),
                        (filter, 9.0),
                        (filter + 7.0, 66.0),
                    ];
                    let (mut area, mut outline) =
                        (PathBuilder::fill(), PathBuilder::stroke(px(1.0)));
                    for (i, (x, y)) in shape.into_iter().enumerate() {
                        let p = at((131.0 + x).clamp(0.0, 262.0), y);
                        if i == 0 {
                            area.move_to(p);
                            outline.move_to(p);
                        } else {
                            area.line_to(p);
                            outline.line_to(p);
                        }
                    }
                    area.close();
                    if let (Ok(area), Ok(outline)) = (area.build(), outline.build()) {
                        window.paint_path(area, rgba(0xffffff21));
                        window.paint_path(outline, rgb(0xd0d0d0));
                    }
                    let mut curve = PathBuilder::stroke(px(1.2));
                    for (i, level) in levels.iter().enumerate() {
                        let p = at(i as f32 * 3.0 + 1.0, (56.0 - level * 0.8).clamp(3.0, 64.0));
                        if i == 0 {
                            curve.move_to(p)
                        } else {
                            curve.line_to(p)
                        }
                    }
                    if let Ok(curve) = curve.build() {
                        window.paint_path(curve, rgb(color));
                    }
                },
            )
            .size_full(),
        )
    }
}
