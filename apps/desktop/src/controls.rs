// SPDX-License-Identifier: MPL-2.0

//! The controls of the selected receiver, at the left of the Receive screen.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, ClickEvent, Context, CursorStyle, Div, FontWeight, PathBuilder, Pixels, ScrollEvent,
    Stateful, TextAlign, canvas, div, fill, point, prelude::*, px, relative, rgb, size,
};

use perfect_sdr_engine::HEARD_STEP;

use crate::borders::Part;
use crate::choice::At;
use crate::draw::{Brush, drawing, section};
use crate::station::*;
use crate::theme::*;
use crate::themes::{Digits, Meter, mix};
use crate::windows::Module;

/// Places of the levels on the meters.
const SCALE: [(f32, &str); 8] = [
    (0.0, "S1"),
    (0.123, "3"),
    (0.246, "5"),
    (0.37, "7"),
    (0.53, "9"),
    (0.69, "+20"),
    (0.845, "+40"),
    (1.0, "+60"),
];

/// Which segments are lit for each digit: top, right above, right below, bottom, left below, left above, middle.
const SEGMENTS: [u8; 10] = [
    0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111,
    0b1111111, 0b1101111,
];

/// A digit in an area of 24 by 46. The dark segments stay faintly visible.
fn seven_segments(b: &mut Brush, lit: u8, color: u32) {
    let (left, right, top, middle, bottom) = (4.5, 18.5, 6.0, 22.5, 39.0);
    let ends = [
        [(left, top), (right, top)],
        [(right, top), (right, middle)],
        [(right, middle), (right, bottom)],
        [(left, bottom), (right, bottom)],
        [(left, middle), (left, bottom)],
        [(left, top), (left, middle)],
        [(left, middle), (right, middle)],
    ];
    // Leans a little to the right.
    let lean = |(x, y): (f32, f32)| (x + (middle - y) * 0.09, y);
    for (i, [a, c]) in ends.into_iter().enumerate() {
        let color = match lit >> i & 1 {
            1 => clear(color, 0xff),
            _ => clear(hue().text_strong, 0x14),
        };
        // Pointed ends that do not quite touch each other.
        let (gap, half) = (0.7, 1.55);
        let shape = if a.1 == c.1 {
            let (x0, x1, y) = (a.0 + gap, c.0 - gap, a.1);
            [
                (x0, y),
                (x0 + half, y - half),
                (x1 - half, y - half),
                (x1, y),
                (x1 - half, y + half),
                (x0 + half, y + half),
            ]
        } else {
            let (y0, y1, x) = (a.1 + gap, c.1 - gap, a.0);
            [
                (x, y0),
                (x + half, y0 + half),
                (x + half, y1 - half),
                (x, y1),
                (x - half, y1 - half),
                (x - half, y0 + half),
            ]
        };
        b.shape(&shape.map(lean), None, color);
    }
}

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
        let color = if value == "Off" {
            hue().text_faint
        } else {
            hue().text
        };
        let arrow = drawing(9.0, move |b| {
            let line = if open {
                [(1.0, 3.0), (4.5, 6.5), (8.0, 3.0)]
            } else {
                [(3.0, 1.0), (6.5, 4.5), (3.0, 8.0)]
            };
            b.shape(&line, Some(1.5), rgb(hue().text_dim));
        });
        let head = row()
            .id("headline")
            .flex_1()
            .min_w_0()
            .h(px(tap(27.0)))
            .px(px(12.0))
            .gap(px(8.0))
            .bg(rgb(hue().section))
            .hover(|d| d.bg(rgb(hue().button)))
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
            .border_color(rgb(hue().line))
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
            .bg(rgb(hue().panel))
            .overflow_y_scroll();
        let (Some(rx), Some(radio)) = (self.receiver(), self.current()) else {
            return panel
                .p(px(12.0))
                .gap(px(8.0))
                .child(bold("No receiver"))
                .child(dim(
                    "Frequency, mode, filter, volume and noise reduction of the selected receiver are here as soon as a radio \
                     is connected.",
                ));
        };
        let sample = radio.is_sample();
        let unit = if sample { "dBm" } else { "dB" };
        let level = self.level(rx);

        let head = row()
            .gap(px(8.0))
            .child(square(radio.color(), 10.0))
            .child(bold(format!("Receiver {}", self.selected() + 1)))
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
            // The radio is on, but somewhere else.
            None if radio.running => ("Not received now".to_string(), String::new()),
            None => ("Stopped".to_string(), String::new()),
            Some((db, above)) if above > 3.0 => {
                (format!("{db:.0} {unit}"), format!("SNR {above:.0} dB"))
            }
            Some((db, _)) => (format!("{db:.0} {unit}"), String::new()),
        };
        let s_meter = self.signal_meter(self.fraction(level), rx.peak, radio.color());
        let number = |s: Slider| self.value(s);
        let amount = |text: String, width: f32| {
            row()
                .justify_end()
                .w(px(width))
                .flex_none()
                .whitespace_nowrap()
                .text_color(rgb(hue().text_soft))
                .child(text)
        };
        let volume = row()
            .gap(px(8.0))
            .child(
                button("mute", if rx.muted { "Muted" } else { "Mute" }, rx.muted)
                    .w(px(58.0))
                    .flex_none()
                    .on_click(Self::act(cx, |s| {
                        if let Some(rx) = s.receiver_mut() {
                            rx.set_muted(!rx.muted);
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
            _ if radio.is_direct() => "Fixed".into(),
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

        if phone() {
            let title = |name: &'static str, value: String, cx: &mut Context<Self>| {
                row()
                    .h(px(30.0))
                    .justify_between()
                    .child(self.title(name, name, cx))
                    .child(div().text_color(rgb(hue().text_soft)).child(value))
            };
            let part = || {
                column()
                    .flex_none()
                    .px(px(12.0))
                    .py(px(5.0))
                    .border_t_1()
                    .border_color(rgb(hue().line))
            };
            let switched = |name: &'static str, slider, value: String, cx: &mut Context<Self>| {
                row()
                    .h(px(tap(26.0)))
                    .gap(px(10.0))
                    .child(
                        checkbox(name, self.is_on(name))
                            .ml(px(-11.0))
                            .mr(px(-10.0))
                            .on_click(Self::act(cx, move |s| s.toggle(name))),
                    )
                    .child(self.label(name, name, cx).flex_none().w(px(90.0)))
                    .child(self.slider(slider, cx))
                    .child(amount(value, 62.0))
            };
            let speeds = ["Off", "Fast", "Medium", "Slow"].map(|o| {
                button(o, o, self.option("AGC") == o)
                    .flex_1()
                    .px(px(0.0))
                    .on_click(Self::act(cx, move |s| s.set_option("AGC", o)))
            });
            let notch = match self.notch_frequency() {
                0.0 => "Auto".into(),
                hz => format!("{hz:.0} Hz"),
            };
            let reduction = format!("{:.0} dB", number(Slider::Reduction) * 0.3);
            let blanker = format!("{:.0}", number(Slider::Blanker));
            let floor = format!("{floor:.0} {unit}");
            let contrast = format!("{contrast:.0} dB");
            let volume = format!("{:.0} %", rx.volume);
            return self.scrolls(
                "controls",
                panel
                    .child(
                        part()
                            .child(title("Filter", format!("{} kHz", rx.width), cx))
                            .child(self.filter(rx, radio))
                            .child(row().child(self.slider(Slider::Width, cx))),
                    )
                    .child(
                        part()
                            .child(self.slider_row("Volume", Slider::Volume, volume, cx))
                            .child(self.slider_row("Squelch", Slider::Squelch, squelch, cx))
                            .child(self.slider_row("RF gain", Slider::Gain, gain, cx)),
                    )
                    .child(
                        part().child(
                            row()
                                .gap(px(4.0))
                                .child(self.label("AGC", "AGC", cx).flex_none().w(px(56.0)))
                                .children(speeds),
                        ),
                    )
                    .child(
                        part()
                            .child(switched("Reduction", Slider::Reduction, reduction, cx))
                            .child(switched("Blanker", Slider::Blanker, blanker, cx))
                            .child(switched("Notch", Slider::Notch, notch, cx)),
                    )
                    .child(
                        part()
                            .child(self.slider_row("Floor", Slider::Floor, floor, cx))
                            .child(self.slider_row("Contrast", Slider::Contrast, contrast, cx)),
                    )
                    .child(
                        part()
                            .pb(px(28.0))
                            .child(self.audio_spectrum(rx, radio, level, cx)),
                    ),
                cx,
            );
        }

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
                    .child(amount(text, 48.0)),
            )
        };
        let state = |key: &str, text: String| if self.is_on(key) { text } else { "Off".into() };

        let reduction = format!("{:.0} dB", number(Slider::Reduction) * 0.3);
        let blanker = format!("{:.0}", number(Slider::Blanker));
        let notch = match self.notch_frequency() {
            0.0 => "Auto".into(),
            hz => format!("{hz:.0} Hz"),
        };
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
        let notch_row = switched("Notch", Slider::Notch, notch.clone(), cx);

        self.scrolls(
            "controls",
            panel
                .child(
                    column()
                        .flex_none()
                        .px(px(12.0))
                        .py(px(6.0))
                        .gap(px(7.0))
                        .child(
                            column()
                                .child(head)
                                .child(self.digits(self.selected(), 1.0, cx)),
                        )
                        .child(
                            column().child(s_meter).child(
                                row().justify_between().mt(px(3.0)).child(strength).child(
                                    self.label(snr, "Signal level", cx)
                                        .text_color(rgb(hue().text_dim)),
                                ),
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
                .child(self.fold("Notch", "Notch", state("Notch", notch), notch_row, cx))
                .child(self.fold(
                    "Waterfall",
                    "Waterfall",
                    self.option("Colors").into(),
                    waterfall,
                    cx,
                )),
            cx,
        )
    }

    /// What is heard, by tone. Made up for the sample radios.
    fn audio_spectrum(
        &self,
        rx: &Receiver,
        radio: &Radio,
        level: Option<(f32, f32)>,
        cx: &mut Context<Self>,
    ) -> Div {
        const WIDTH: f32 = 262.0;
        // From 100 Hz to 5 kHz, each octave with the same width.
        let place = |hz: f32| (hz / 100.0).ln() / 50f32.ln();
        let curve: Vec<(f32, f32)> = match &radio.source {
            Source::Sample { .. } => {
                let loud = !rx.muted && level.is_some_and(|l| l.1 > 10.0);
                let time = (self.ticks / 6 % 997) as f32;
                let height = |x: f32| {
                    let voice = (-((x - 80.0 - 18.0 * (time * 0.13).sin()) / 62.0).powi(2)).exp();
                    if loud {
                        48.0 * voice * (0.55 + 0.45 * (x * 0.31 + time * 0.21).sin().abs())
                            + 3.0 * (x + time).sin().abs()
                    } else {
                        1.5 * (x * 1.9 + time).sin().abs()
                    }
                };
                (0..=52)
                    .map(|i| i as f32 * 5.0)
                    .map(|x| (x, 60.0 - height(x)))
                    .collect()
            }
            // Only one receiver of a radio is heard.
            Source::Live { engine, .. }
                if radio.running && self.audible(radio.device).is_some_and(|r| r.id == rx.id) =>
            {
                let heard = engine.heard();
                heard
                    .iter()
                    .enumerate()
                    .map(|(i, level)| (place(i as f32 * HEARD_STEP), level))
                    .filter(|(x, _)| (0.0..=1.0).contains(x))
                    // From -85 dB at the bottom to -5 dB at the top.
                    .map(|(x, level)| (x * WIDTH, 60.0 - ((level + 85.0) * 0.75).clamp(0.0, 60.0)))
                    .collect()
            }
            Source::Live { .. } => Vec::new(),
        };
        let silent = curve.is_empty();
        let color = radio.color();
        let picture = drawing(WIDTH, move |b| {
            for hz in [300.0, 1000.0, 3000.0] {
                b.rect(place(hz) * WIDTH, 0.0, 1.0, 62.0, rgb(theme().grid));
            }
            for y in [21.0, 42.0] {
                b.rect(0.0, y, WIDTH, 1.0, rgb(theme().grid));
            }
            let (Some(first), Some(last)) = (curve.first(), curve.last()) else {
                return;
            };
            let mut area = curve.clone();
            area.extend([(last.0, 62.0), (first.0, 62.0)]);
            b.shape(&area, None, gpui::Hsla::from(rgb(color)).opacity(0.22));
            b.shape(&curve, Some(1.2), rgb(color));
        });
        let tone = |hz: f32, text: &'static str| {
            div()
                .absolute()
                .left(relative(place(hz)))
                .ml(px(-14.0))
                .child(text)
        };
        column()
            .child(
                div()
                    .relative()
                    .h(px(62.0))
                    .overflow_hidden()
                    .bg(rgb(theme().plot))
                    .child(picture)
                    .when(silent, |d| {
                        d.child(dim("Not heard now").absolute().left(px(8.0)).top(px(22.0)))
                    }),
            )
            .child(
                row()
                    .relative()
                    .pt(px(1.0))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim))
                    .child(self.label("Audio", "Audio spectrum", cx))
                    .child(tone(300.0, "300 Hz"))
                    .child(tone(1000.0, "1 kHz"))
                    .child(tone(3000.0, "3 kHz")),
            )
    }

    /// The signal meter in the style of the theme. `level` and `peak` go from 0 to 1.
    pub fn signal_meter(&self, level: f32, peak: f32, color: u32) -> Div {
        let level = level.clamp(0.0, 1.0);
        let tall = |height: f32| div().w_full().h(px(height));
        match theme().meter {
            Meter::Bar => {
                let scale = SCALE.map(|(x, text)| {
                    let (shift, place) = if x == 0.0 {
                        (0.0, div().items_start())
                    } else if x == 1.0 {
                        (-28.0, div().items_end())
                    } else {
                        (-14.0, div().items_center())
                    };
                    let tick = div().w(px(1.0)).h(px(4.0)).mt(px(1.0));
                    place
                        .absolute()
                        .left(relative(x))
                        .ml(px(shift))
                        .w(px(28.0))
                        .flex()
                        .flex_col()
                        .child(tick.bg(rgb(hue().text_faint)))
                        .child(text)
                });
                column().child(self.meter(level, peak, color, 11.0)).child(
                    div()
                        .relative()
                        .h(px(20.0))
                        .text_size(px(small()))
                        .line_height(px(14.0))
                        .text_color(rgb(hue().text_dim))
                        .children(scale),
                )
            }
            Meter::Segments => tall(41.0).child(drawing(276.0, move |b| {
                let colors = theme().levels;
                let s = b.scale;
                for i in 0..34 {
                    let height = 9.0 + i as f32 * 0.5;
                    let color = match i {
                        _ if i as f32 / 34.0 >= level => hue().button,
                        29.. => colors[2],
                        19.. => colors[1],
                        _ => colors[0],
                    };
                    b.rect(
                        i as f32 * 8.1,
                        (26.0 - height) / s,
                        5.6,
                        height / s,
                        rgb(color),
                    );
                }
                for (x, text, align) in [
                    (0.0, "S1", TextAlign::Left),
                    (68.0, "5", TextAlign::Center),
                    (146.0, "9", TextAlign::Center),
                    (190.0, "+20", TextAlign::Center),
                    (274.0, "+60", TextAlign::Right),
                ] {
                    b.text(text, (x, 40.0 / s), small(), align, hue().text_dim, None);
                }
            })),
            Meter::Arc => tall(104.0).child(section((0.0, 0.0, 262.0, 104.0), false, move |b| {
                let middle = (131.0, 92.0);
                let at = |radius: f32, part: f32| {
                    let (sin, cos) = ((-88.0 + part * 176.0f32).to_radians()).sin_cos();
                    (middle.0 + radius * sin, middle.1 - radius * cos)
                };
                for (i, color) in theme().levels.into_iter().enumerate() {
                    let part = |n: usize| (i as f32 + n as f32 / 24.0) / 3.0;
                    let ring: Vec<_> = (0..=24)
                        .map(|n| at(84.0, part(n)))
                        .chain((0..=24).rev().map(|n| at(64.0, part(n))))
                        .collect();
                    b.shape(&ring, None, rgb(color));
                }
                let (tip, side) = (at(72.0, level), at(3.0, level + 90.0 / 176.0));
                let (dx, dy) = (side.0 - middle.0, side.1 - middle.1);
                let needle = [tip, side, (middle.0 - dx, middle.1 - dy)];
                b.shape(&needle, None, rgb(hue().text));
                b.circle(middle, 10.5, None, rgb(hue().text));
                b.circle(middle, 7.5, None, rgb(hue().panel));
                let mut label = |x: f32, text: &str| {
                    b.text(
                        text,
                        (x, 97.0),
                        small(),
                        TextAlign::Center,
                        hue().text_dim,
                        None,
                    )
                };
                label(32.0, "S1");
                label(231.0, "+60");
            })),
            Meter::Needle => {
                let [face, ink, strong] = theme().face;
                let dial = section((0.0, 0.0, 262.0, 112.0), false, move |b| {
                    let at = |radius: f32, part: f32| {
                        let (sin, cos) = ((-40.0 + part * 80.0f32).to_radians()).sin_cos();
                        (131.0 + radius * sin, 160.0 - radius * cos)
                    };
                    let line = |from: f32, to: f32| -> Vec<_> {
                        (0..=24)
                            .map(|n| at(124.0, from + (to - from) * n as f32 / 24.0))
                            .collect()
                    };
                    b.shape(&line(0.0, 0.53), Some(1.8), rgb(ink));
                    b.shape(&line(0.53, 1.0), Some(2.4), rgb(strong));
                    for (from, to, color) in [(0.0, 0.53, ink), (0.53, 1.0, strong)] {
                        for i in 0..=8 {
                            let part = from + (to - from) * i as f32 / 8.0;
                            let long = if i % 2 == 0 { 133.0 } else { 129.0 };
                            b.shape(&[at(124.0, part), at(long, part)], Some(1.4), rgb(color));
                        }
                    }
                    for (i, (x, text)) in SCALE.into_iter().enumerate() {
                        let color = if i > 4 { strong } else { ink };
                        let place = at(139.0, x.clamp(0.01, 0.98));
                        let text = text.trim_start_matches('S');
                        b.text(text, place, small(), TextAlign::Center, color, None);
                    }
                    b.shape(&[at(0.0, level), at(136.0, level)], Some(2.0), rgb(ink));
                    b.ellipse((131.0, 113.0), (35.0, 19.0), 0.0, None, rgb(ink));
                });
                tall(112.0)
                    .overflow_hidden()
                    .rounded(px(4.0))
                    .bg(shade(mix(face, 0x000000, 0.3), mix(face, 0xffffff, 0.55)))
                    .child(dial)
            }
        }
    }

    /// The large frequency of a receiver. Wheel and click change single digits. `scale` is 1 in the controls.
    pub fn digits(&self, index: usize, scale: f32, cx: &mut Context<Self>) -> Div {
        let rx = self.receivers.get(index);
        let hz = rx.map_or(0.0, |r| r.frequency + self.shown_offset(r));
        let here = At::On(self.place());
        let look = theme();
        let height = 46.0 * scale;
        let big = row()
            .mt(px(2.0))
            .mx(px(-3.0))
            .h(px(height))
            .text_size(px(look.numbers_size * scale))
            .line_height(px(height))
            .font_family(look.numbers.clone())
            .font_weight(FontWeight(look.numbers_weight));
        if !self.entry.is_empty() && index == self.selected() {
            return big
                .pl(px(3.0))
                .child(self.entry.clone())
                .child(dim("MHz").ml(px(8.0)).text_size(px(18.0 * scale)));
        }
        let text = format!("{hz:09.0}");
        let count = text.len();
        let first = text.find(|c| c != '0').unwrap_or(count);
        // Where the digits are in this window, to tell the upper half from the lower one.
        let middle = Rc::new(Cell::new(None));
        let digits: Vec<_> = text
            .chars()
            .enumerate()
            .map(|(i, digit)| {
                let place = count - 1 - i;
                let worth = 10f64.powi(place as i32);
                let color = if i < first {
                    hue().mark
                } else if place < 3 {
                    hue().text_dim
                } else {
                    hue().text_strong
                };
                let middle = middle.clone();
                let cell = div()
                    .id(("digit", place))
                    .relative()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(px(24.0 * scale))
                    .h(px(height))
                    .rounded(px(look.radius.min(4.0)))
                    .cursor(CursorStyle::ResizeUpDown)
                    .text_color(rgb(color))
                    .when(place == 6 || place == 3, |d| d.mr(px(9.0 * scale)));
                let cell = match look.digits {
                    Digits::Plain => cell
                        .hover(|d| d.bg(rgb(hue().button_hover)))
                        .child(digit.to_string()),
                    Digits::Tiles => {
                        // A drum: lighter in the middle, with a line where two digits meet.
                        let tile =
                            |top: u32, bottom: u32| div().w_full().flex_1().bg(shade(top, bottom));
                        let light = mix(hue().well, hue().text, 0.16);
                        cell.hover(|d| d.opacity(0.8))
                            .child(
                                column()
                                    .absolute()
                                    .top(px(2.0 * scale))
                                    .bottom(px(2.0 * scale))
                                    .left(px(1.0))
                                    .right(px(1.0))
                                    .rounded(px(3.0))
                                    .overflow_hidden()
                                    .child(tile(hue().well, light))
                                    .child(tile(light, hue().well)),
                            )
                            .child(div().relative().child(digit.to_string()))
                    }
                    Digits::SevenSegment => {
                        let lit = SEGMENTS[digit.to_digit(10).unwrap_or(0) as usize];
                        cell.hover(|d| d.bg(rgb(hue().button_hover)))
                            .child(drawing(24.0, move |b| seven_segments(b, lit, color)))
                    }
                };
                cell.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    // A finger touches the whole line, see below.
                    if phone() {
                        return;
                    }
                    let down = middle.get().is_some_and(|y| event.position().y > y);
                    this.shift(index, if down { -worth } else { worth });
                    cx.notify();
                }))
                .on_scroll(cx.listener(
                    move |this, event: &ScrollEvent, _, cx| {
                        cx.stop_propagation();
                        let steps = this.scroll_steps(&event.delta);
                        if steps != 0.0 {
                            this.at(here, |s| s.shift(index, steps * worth));
                            cx.notify();
                        }
                    },
                ))
            })
            .collect();
        big.relative()
            .child(
                canvas(
                    move |bounds, _, _| middle.set(Some(bounds.center().y)),
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(digits)
            // The digits are too small for a finger.
            .when(phone(), |d| {
                d.child(
                    div()
                        .id("type a frequency")
                        .absolute()
                        .size_full()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_keys(index);
                            cx.notify();
                        })),
                )
            })
    }

    fn shift(&mut self, index: usize, hz: f64) {
        if index != self.selected() && index < self.receivers.len() {
            self.select(index);
        }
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
        let color = radio.color();
        div().w_full().h(px(66.0)).bg(rgb(theme().plot)).child(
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
                            rgb(theme().grid),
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
                        window.paint_path(area, clear(hue().text_strong, 0x21));
                        window.paint_path(outline, rgb(hue().text_soft));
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
