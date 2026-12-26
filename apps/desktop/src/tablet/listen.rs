// SPDX-License-Identifier: MPL-2.0

//! The Listen screen: the receivers on top, their radios, and below them everything the chosen receiver can.

use gpui::{Context, Div, Hsla, Stateful, div, prelude::*, px, relative, rgb};

use super::*;
use crate::borders::{Border, Part};
use crate::screen::{khz, mhz};
use crate::themes::Meter;

/// Width of the left part of the values, with the frequency.
const DIALS: f32 = 388.0;

/// The places on the meter in words, from S1 to S9 +60 dB.
fn strength(part: f32) -> String {
    const S9: f32 = 0.53;
    match part {
        p if p <= S9 => format!("S{:.0}", 1.0 + p / S9 * 8.0),
        p => format!("S9 +{:.0}", (p - S9) / (1.0 - S9) * 60.0),
    }
}

/// What the tiles say.
pub(super) struct Values {
    pub filter: String,
    pub squelch: String,
    pub gain: String,
    pub reduction: String,
    pub blanker: String,
    pub notch: String,
}

impl Station {
    pub(super) fn listen_screen(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self.listen_head(cx).into_any_element();
        let panes = column()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(10.0)))
            .child(self.panes(cx))
            .into_any_element();
        let deck = self.deck(cx).map(IntoElement::into_any_element);
        [head, panes].into_iter().chain(deck).collect()
    }

    /// The receiver at the left, the waterfall, and the log with the transmitter at the right.
    pub(super) fn listen_wide(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self.listen_head(cx).into_any_element();
        let receiver = self.has_receiver_part().then(|| {
            [
                self.receiver_column(cx).into_any_element(),
                self.border(Border::Part(Part::Controls), cx)
                    .into_any_element(),
            ]
        });
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(12.0))
            .pb(px(10.0))
            .children(receiver.into_iter().flatten())
            .child(column().flex_1().min_w_0().min_h_0().child(self.panes(cx)))
            .children(self.beside(cx).into_iter().flatten());
        vec![head, body.into_any_element()]
    }

    /// The same as below the waterfall of an upright iPad, below each other.
    fn receiver_column(&self, cx: &mut Context<Self>) -> Div {
        let width = self.extent(Part::Controls);
        let frame = card().flex_none().w(px(width)).min_h_0().p(px(0.0));
        let (Some(rx), Some(radio), Some(tiles)) =
            (self.receiver(), self.current(), self.value_tiles(cx))
        else {
            return frame.p(px(14.0)).child(headline("No receiver")).child(dim(
                "Frequency, mode, filter and volume are here as soon as a radio is connected.",
            ));
        };
        let name = row()
            .flex_none()
            .gap(px(9.0))
            .child(square(radio.color(), 11.0).rounded(px(2.0)))
            .child(headline(format!("Receiver {}", self.selected() + 1)))
            .children(self.info("Frequency", cx));
        let digits = self.large_digits(width - 30.0, cx).id("frequency");
        let volume = row()
            .flex_none()
            .gap(px(12.0))
            .child(self.mute_button(rx, cx))
            .child(
                self.slide_row("", Slider::Volume, format!("{:.0} %", rx.volume), cx)
                    .flex_1()
                    .min_w_0(),
            )
            .children(self.info("Volume", cx));
        let list = column()
            .id("receiver")
            .flex_1()
            .min_h_0()
            .p(px(14.0))
            .gap(px(11.0))
            .overflow_y_scroll()
            .child(name)
            .child(self.opens("frequency", digits.relative().flex_none()))
            .child(self.level_bar().flex_none())
            .child(self.step_row(cx).flex_none())
            .child(volume)
            .child(columns(2, tiles).gap(px(8.0)))
            .child(self.ear_segments(rx, cx))
            .child(self.band_chips(cx).flex_none());
        frame.child(self.scrolls("receiver", list, cx))
    }

    fn listen_head(&self, cx: &mut Context<Self>) -> Div {
        // They say less if there are many.
        let upright = self.is_upright();
        let columns = self.has_columns();
        let narrow = upright || columns || self.receivers.len() > 3;
        let small = self.window.0 < wide(900.0);
        let chips: Vec<_> = self
            .receivers
            .iter()
            .enumerate()
            .map(|(i, rx)| {
                let on = i == self.selected();
                let color = if on { hue().selected_text } else { hue().text };
                let mut text = mhz(rx.frequency + self.shown_offset(rx));
                if !narrow || on && !small && !columns {
                    text = format!("{text} {}", rx.mode.label());
                }
                let sound = match rx.muted {
                    true => Some("mute"),
                    false => self.is_audible(rx).then_some("sound"),
                };
                let chip = pill(("receiver", i), "", on)
                    .children(
                        self.radio(rx.device)
                            .map(|r| square(r.color(), 11.0).rounded(px(2.0))),
                    )
                    .child(bold((i + 1).to_string()))
                    // The large digits below say it too.
                    .when(
                        !upright || on && (!small || self.receivers.len() < 3),
                        |d| d.child(text),
                    )
                    .children(sound.map(|picture| icon(picture, wide(17.0), color)));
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
        let add = round("add", "plus", false);
        let add = match none {
            true => self.sheet_button("the receiver", Sheet::Radios, add, cx),
            false => add.on_click(Self::act(cx, |s| s.tablet.open(Sheet::Radios))),
        };
        let live = self.is_live();
        let recording = self.is_on(RECORDINGS[0]);
        let open = self.tablet.sheet;
        let sheet = |key: &'static str, picture, sheet: Sheet, cx: &mut Context<Self>| {
            self.sheet_button(key, sheet, round(key, picture, open == Some(sheet)), cx)
        };
        self.head(None, cx)
            .child(
                row()
                    .id("receivers")
                    .flex_1()
                    .min_w_0()
                    .gap(px(tight(8.0)))
                    .overflow_x_scroll()
                    .children(chips)
                    .child(add)
                    .children(self.info("Choose receiver", cx)),
            )
            .child(
                pill("back", "", false)
                    .child(icon("back", wide(18.0), hue().text))
                    .when(!small, |d| d.child("10 s"))
                    .on_click(Self::act(cx, |s| {
                        if s.has_receiver() {
                            s.jump_back()
                        }
                    })),
            )
            .when(!live, |d| {
                d.child(
                    pill("ahead", "10 s", false)
                        .child(icon("fwd", wide(18.0), hue().text))
                        .on_click(Self::act(cx, Self::jump_ahead)),
                )
            })
            .child(pill("live", "Live", live).on_click(Self::act(cx, |s| {
                if s.has_receiver() {
                    s.go_live()
                }
            })))
            .child(sheet("saved", "mem", Sheet::Saved, cx))
            .child(sheet("view", "color", Sheet::View, cx))
            .child(sheet("more", "more", Sheet::More, cx))
            .child(record_button(recording).on_click(Self::act(cx, |s| s.toggle(RECORDINGS[0]))))
            .when(columns, |d| {
                d.child(self.part_buttons(self.window.0 >= 1250.0, cx))
            })
    }

    /// Above the spectrum of a radio.
    pub fn pane_head(&self, radio: &Radio, cx: &mut Context<Self>) -> Div {
        let device = radio.device;
        let listen = self.screen == Screen::Receive;
        let maximized = listen && self.maximized == Some(device);
        let info = match radio.problem() {
            Some(problem) => problem.to_string(),
            // There is only room for a few letters beside a picture.
            None if self.screen == Screen::Sstv => String::new(),
            None => match self.recorded(device) {
                Some(text) => format!("{}, {text}", radio.info()),
                None => radio.info(),
            },
        };
        let action = |id: &'static str, label: &'static str| {
            pill(id, label, false)
                .h(px(tight(34.0)))
                .px(px(tight(12.0)))
                .rounded(px(tight(9.0)))
                .text_size(px(normal() - 1.0))
        };
        row()
            .flex_none()
            .h(px(tight(44.0)))
            .pl(px(tight(14.0)))
            .pr(px(tight(6.0)))
            .gap(px(tight(9.0)))
            .bg(rgb(hue().panel))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(
                row()
                    .id("name")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(tight(9.0)))
                    .cursor_pointer()
                    .child(square(radio.color(), 11.0).rounded(px(2.0)))
                    .child(
                        // What is said about it makes room first.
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
                            .text_size(px(small())),
                    )
                    .on_click(Self::act(cx, move |s| {
                        // A radio without a receiver gets one there.
                        let _ = s.select_radio(device);
                        s.tablet.open(Sheet::Radios);
                    })),
            )
            .children(self.past_label(radio, cx))
            .children(self.info("Spectrum window", cx))
            .child(
                action("wider", "\u{2212}")
                    .w(px(wide(38.0)))
                    .on_click(Self::act(cx, move |s| s.zoom(device, 1))),
            )
            .child(
                row()
                    .justify_center()
                    .min_w(px(wide(58.0)))
                    .text_size(px(small()))
                    .child(khz(radio.span)),
            )
            .child(
                action("narrower", "+")
                    .w(px(wide(38.0)))
                    .on_click(Self::act(cx, move |s| s.zoom(device, -1))),
            )
            .child(
                action("run", if radio.running { "Stop" } else { "Start" })
                    .on_click(Self::act(cx, move |s| {
                        s.set_running(device, !s.radio(device).is_some_and(|r| r.running))
                    })),
            )
            .when(listen, |d| {
                d.child(
                    action("size", "")
                        .w(px(wide(38.0)))
                        .px(px(0.0))
                        .gap(px(0.0))
                        .when(maximized, |d| d.bg(rgb(hue().selected)))
                        .child(icon(
                            "full",
                            18.0,
                            match maximized {
                                true => hue().selected_text,
                                false => hue().text,
                            },
                        ))
                        .on_click(Self::act(cx, move |s| {
                            s.maximized = (!maximized).then_some(device);
                        })),
                )
            })
    }

    pub(super) fn values(&self) -> Option<Values> {
        let rx = self.receiver()?;
        let switched = |key: &str, text: String| match self.is_on(key) {
            true => text,
            false => "Off".into(),
        };
        Some(Values {
            filter: format!("{} kHz", rx.width),
            squelch: self.squelch_words(),
            gain: self.gain_words(),
            reduction: switched(
                "Reduction",
                format!("{:.0} dB", self.value(Slider::Reduction) * 0.3),
            ),
            blanker: switched("Blanker", format!("{:.0}", self.value(Slider::Blanker))),
            notch: switched("Notch", self.notch_words()),
        })
    }

    pub(super) fn notch_words(&self) -> String {
        match self.notch_frequency() {
            0.0 => "Auto".into(),
            hz => format!("{hz:.0} Hz"),
        }
    }

    /// The bar with the level and what it means in numbers, or the meter of the theme.
    pub(super) fn level_bar(&self) -> Div {
        let (Some(rx), Some(radio)) = (self.receiver(), self.current()) else {
            return div();
        };
        let level = self.level(rx);
        let part = self.fraction(level);
        let meter = match theme().meter {
            Meter::Bar => self
                .meter(part, rx.peak, radio.color(), 12.0)
                .rounded(px(tight(3.0))),
            _ => self.signal_meter(part, rx.peak, radio.color()),
        };
        let unit = if radio.is_sample() { "dBm" } else { "dB" };
        let [left, middle, right] = match level {
            Some((db, above)) => [
                strength(part),
                minus(format!("{db:.0} {unit}")),
                format!("SNR {:.0} dB", above.max(0.0)),
            ],
            None if radio.running => ["Not received now".into(), String::new(), String::new()],
            None => ["Stopped".into(), String::new(), String::new()],
        };
        column().gap(px(tight(8.0))).child(meter).child(
            row()
                .justify_between()
                .text_size(px(small()))
                .line_height(px(wide(17.0)))
                .text_color(rgb(hue().text_dim))
                .child(left)
                .child(middle)
                .child(right),
        )
    }

    /// The frequency in large digits, as wide as there is room.
    pub(super) fn large_digits(&self, width: f32, cx: &mut Context<Self>) -> Div {
        // Nine digits of 24 and two gaps, or up to two digits more.
        let hz = (self.receiver()).map_or(0.0, |r| r.frequency + self.shown_offset(r));
        let digits = match hz {
            hz if hz >= 1e10 => 288.0,
            hz if hz >= 1e9 => 262.0,
            _ => 234.0,
        };
        self.digits(self.selected(), (width / digits).min(1.5), cx)
    }

    /// The step, and a step down or up.
    fn step_row(&self, cx: &mut Context<Self>) -> Div {
        let step = |id: &'static str, label: &'static str, way: f64, cx: &mut Context<Self>| {
            pill(id, label, false)
                .w(px(wide(58.0)))
                .on_click(Self::act(cx, move |s| s.nudge(way)))
        };
        let steps = pill("step", format!("{} kHz", self.step / 1e3), false)
            .flex_1()
            .on_click(Self::act(cx, |s| s.open_keys(s.selected())));
        row()
            .gap(px(tight(7.0)))
            .child(step("down", "\u{2212}", -1.0, cx))
            .child(steps)
            .child(step("up", "+", 1.0, cx))
            .children(self.info("Step, kHz", cx))
    }

    /// What is set often, with its value. Each opens its sheet.
    fn value_tiles(&self, cx: &mut Context<Self>) -> Option<[Stateful<Div>; 8]> {
        let (rx, values) = (self.receiver()?, self.values()?);
        let open = self.tablet.sheet;
        let tiles = [
            ("Mode", rx.mode.label().to_string(), Sheet::Mode),
            ("Filter", values.filter, Sheet::Mode),
            ("Squelch", values.squelch, Sheet::Gain),
            ("RF gain", values.gain, Sheet::Gain),
            ("AGC", self.option("AGC").into(), Sheet::Gain),
            ("Noise reduction", values.reduction, Sheet::Noise),
            ("Noise blanker", values.blanker, Sheet::Noise),
            ("Notch", values.notch, Sheet::Noise),
        ];
        Some(tiles.map(|(name, value, sheet)| {
            let lit = open == Some(sheet) && self.tablet.opener == name;
            self.sheet_button(name, sheet, tile(name, value, lit), cx)
        }))
    }

    fn mute_button(&self, rx: &Receiver, cx: &mut Context<Self>) -> Stateful<Div> {
        round("mute", if rx.muted { "mute" } else { "sound" }, rx.muted)
            .on_click(Self::act(cx, Self::toggle_mute))
    }

    /// In which ear it is heard.
    fn ear_segments(&self, rx: &Receiver, cx: &mut Context<Self>) -> Stateful<Div> {
        let index = self.selected();
        let ears = [(1, "L"), (0, "Both"), (2, "R")];
        Self::segments("ear", ears, Some(rx.output), cx, move |s, ear| {
            if index < s.receivers.len() {
                s.set_output(index, ear)
            }
        })
    }

    /// Everything that is set often, below the waterfall.
    fn deck(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (rx, tiles) = (self.receiver()?, self.value_tiles(cx)?);
        let upright = self.is_upright();
        let dials = column()
            .flex_none()
            .gap(px(tight(8.0)))
            .when(upright, |d| d.w_full())
            .when(!upright, |d| d.w(px(DIALS)))
            .child(
                self.opens(
                    "frequency",
                    self.large_digits(DIALS - 14.0, cx)
                        .id("frequency")
                        .relative(),
                ),
            )
            .child(self.level_bar())
            .child(self.step_row(cx));
        let sound = row()
            .gap(px(tight(12.0)))
            .child(self.mute_button(rx, cx))
            .child(
                self.slide_row("", Slider::Volume, format!("{:.0} %", rx.volume), cx)
                    .flex_1()
                    .min_w_0(),
            )
            .children(self.info("Volume", cx))
            .child(self.ear_segments(rx, cx))
            .children(self.info("Out", cx));
        Some(
            div()
                .flex()
                .flex_none()
                .mx(px(tight(12.0)))
                .mb(px(tight(12.0)))
                .p(px(tight(14.0)))
                .gap(px(if upright { 12.0 } else { 18.0 }))
                .when(upright, |d| d.flex_col())
                .rounded(px(tight(16.0)))
                .bg(rgb(hue().panel))
                .child(dials)
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap(px(tight(6.0)))
                        .child(columns(4, tiles).gap(px(tight(8.0))))
                        .child(sound),
                ),
        )
    }

    /// Starts and stops what is recorded; also below the map of the satellites.
    pub(super) fn audio_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        record_button(self.is_on(RECORDINGS[0]))
            .on_click(Self::act(cx, |s| s.toggle(RECORDINGS[0])))
    }
}

fn record_button(on: bool) -> Stateful<Div> {
    let red = if on { 0xffffff } else { hue().transmit_text };
    pill("record", "", false)
        .gap(px(tight(6.0)))
        .when(on, |d| d.bg(rgb(hue().transmit)))
        .text_color(rgb(red))
        .child(
            div()
                .flex_none()
                .size(px(tight(11.0)))
                .rounded_full()
                .bg(rgb(red)),
        )
        .child("REC")
}

/// A value with its name. A value that is off is less bright.
pub(super) fn tile(name: &'static str, value: String, on: bool) -> Stateful<Div> {
    let off = value == "Off";
    let (back, label, text) = match on {
        true => (
            hue().selected,
            Hsla::from(rgb(hue().selected_text)).opacity(0.7),
            hue().selected_text,
        ),
        false if off => (hue().header, rgb(hue().text_dim).into(), hue().text_faint),
        false => (hue().header, rgb(hue().text_dim).into(), hue().text_strong),
    };
    column()
        .id(name)
        .relative()
        .justify_center()
        .min_h(px(tight(58.0)))
        .px(px(tight(13.0)))
        .py(px(tight(7.0)))
        .gap(px(2.0))
        .rounded(px(tight(12.0)))
        .overflow_hidden()
        .whitespace_nowrap()
        .cursor_pointer()
        .bg(rgb(back))
        .child(
            div()
                .text_size(px(letters(12.5)))
                .line_height(px(wide(16.0)))
                .text_color(label)
                .child(name),
        )
        .child(
            div()
                .max_w(relative(1.0))
                .truncate()
                .text_size(px(normal() + 2.0))
                .line_height(px(wide(22.0)))
                .when(!off, |d| d.font_weight(BOLD))
                .text_color(rgb(text))
                .child(value),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_the_strength() {
        for (part, text) in [
            (0.0, "S1"),
            (0.265, "S5"),
            (0.53, "S9"),
            (0.765, "S9 +30"),
            (1.0, "S9 +60"),
        ] {
            assert_eq!(strength(part), text);
        }
    }
}
