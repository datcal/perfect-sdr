// SPDX-License-Identifier: MPL-2.0

//! The page of one signal of a satellite, on a computer: what is needed to hear it, to talk through it or to get its
//! picture. It lies below the Satellites screen, and a button at its upper left leads back.

use gpui::{Context, Div, div, prelude::*, px, rgb};

use super::desk::in_corner;
use super::*;
use crate::orbit::{Channel, Purpose, SATELLITES};
use crate::qo100;
use crate::windows::Module;

impl Station {
    /// The signal of the followed satellite whose page is open.
    pub fn signal_shown(&self) -> Option<usize> {
        let count = SATELLITES[self.tracked].channels.len();
        (desk() && self.tablet.listening && count > 0).then(|| self.tablet.signal.min(count - 1))
    }

    pub fn open_signal(&mut self, signal: usize) {
        if desk() && self.signal_shown().is_none() {
            (self.tablet.listening, self.tablet.signal) = (true, signal);
        }
    }

    /// Goes back to the satellites. Returns whether a page was open.
    pub fn leave_signal(&mut self) -> bool {
        let open = self.screen == Screen::Satellites && self.signal_shown().is_some();
        if open {
            self.tablet.listening = false;
        }
        open
    }

    fn signal(&self) -> Option<&'static Channel> {
        SATELLITES[self.tracked].channels.get(self.signal_shown()?)
    }

    /// Whether the page of a signal is open that carries pictures. The decoder then works with its receiver.
    pub fn picture_screen(&self) -> Screen {
        let open = self.signal().filter(|_| self.screen == Screen::Satellites);
        match open.is_some_and(|c| c.purpose() == Purpose::Picture) {
            true => Screen::Satellites,
            false => Screen::Sstv,
        }
    }

    /// The satellite one is talking through, for the logbook.
    pub fn talks_through(&self) -> Option<&'static str> {
        let talks = self.place() == Screen::Satellites
            && self.signal().is_some_and(|c| c.purpose().talks());
        talks.then(|| SATELLITES[self.tracked].name)
    }

    pub(super) fn satellite_signal(
        &mut self,
        signal: usize,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let satellite = &SATELLITES[self.tracked];
        let channel = &satellite.channels[signal];
        let qo100 = qo100::is_it(self.tracked);
        let head = self.way_head(satellite.name, channel, qo100, cx);
        let map = self.tablet.both.then(|| match self.is_out(Module::Map) {
            true => self.away(vec![Module::Map], cx),
            false => {
                let corner = in_corner(self.out_button(Module::Map, cx));
                self.wide_map(true, cx).children(corner)
            }
        });
        let map = map.map(|m| {
            div()
                .flex()
                .flex_none()
                .h(px((self.window.1 * 0.32).round()))
                .px(px(10.0))
                .pb(px(8.0))
                .child(m.size_full())
        });
        let body = match qo100 {
            true => self.qo100_body(cx),
            false => self.signal_body(channel, cx),
        };
        let mut parts = vec![head.into_any_element()];
        parts.extend(map.map(IntoElement::into_any_element));
        parts.push(body.into_any_element());
        parts
    }

    /// The way back, where one is, and what belongs to the whole page.
    fn way_head(
        &self,
        satellite: &'static str,
        channel: &'static Channel,
        qo100: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let back = pictured("back", "before", satellite, true)
            .on_click(Self::act(cx, |s| _ = s.leave_signal()));
        let way = row()
            .min_w_0()
            .gap(px(8.0))
            .mx(px(6.0))
            .child(
                dim("Satellites")
                    .id("way satellites")
                    .flex_none()
                    .cursor_pointer()
                    .on_click(Self::act(cx, |s| _ = s.leave_signal())),
            )
            .child(dim(MORE).flex_none())
            .child(
                dim(satellite)
                    .id("way satellite")
                    .flex_none()
                    .cursor_pointer()
                    .on_click(Self::act(cx, |s| _ = s.leave_signal())),
            )
            .child(dim(MORE).flex_none())
            .child(
                bold(channel.name)
                    .min_w_0()
                    .truncate()
                    .text_size(px(20.0))
                    .line_height(px(26.0))
                    .text_color(rgb(hue().text_strong)),
            );
        let both = self.tablet.both;
        let roomy = self.window.0 >= 1400.0;
        let parts = qo100.then(|| {
            let here = self.qo100_downlink().and_then(qo100::segment);
            let goals = Self::qo100_goals();
            let current = goals
                .iter()
                .position(|g| here.is_some_and(|h| h.from == g.1.from));
            let names = ["Whole"].into_iter().chain(goals.iter().map(|g| g.0));
            Self::segments(
                "parts",
                names.enumerate(),
                current.map(|c| c + 1),
                cx,
                |s, i| match i
                    .checked_sub(1)
                    .and_then(|i| Self::qo100_goals().get(i).copied())
                {
                    Some((_, part)) => s.go_to_segment(part),
                    None => s.show_transponder(),
                },
            )
        });
        let before = self.way_back().filter(|_| qo100 && roomy).map(|before| {
            pill("before", qo100::back_words(&before), false)
                .on_click(Self::act(cx, Self::leave_qo100))
        });
        self.head(None, cx)
            .child(back)
            .child(way)
            .child(div().flex_1())
            .children(parts)
            .children(before)
            .child(self.radio_button(cx))
            .when(roomy, |d| {
                d.child(
                    pill("map too", "Map", both)
                        .on_click(Self::act(cx, |s| s.tablet.both = !s.tablet.both)),
                )
            })
            .child(self.audio_button(cx))
    }

    fn signal_body(&mut self, channel: &'static Channel, cx: &mut Context<Self>) -> Div {
        let picture = channel.purpose() == Purpose::Picture;
        let main = div().flex().flex_1().min_h_0().gap(px(8.0));
        let panes = div().flex().flex_1().min_w_0().child(self.panes(cx));
        let main = match picture {
            true => {
                let shown = self.shown_picture();
                main.child(self.picture_main(shown, cx).flex_grow(1.3))
                    .child(panes)
            }
            false => main.child(panes),
        };
        let first = match picture {
            true => self
                .saved_card(cx)
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .into_any_element(),
            false => self
                .close_up(cx)
                .relative()
                .rounded(px(14.0))
                .overflow_hidden()
                .child(rounded_off(14.0, None))
                .into_any_element(),
        };
        let details = row()
            .items_stretch()
            .flex_none()
            .h(px((self.window.1 * 0.3).clamp(210.0, 330.0)))
            .gap(px(8.0))
            .child(first)
            .child(self.shift_card(channel, cx).flex_1().min_w_0())
            .child(self.above_card(cx).flex_1().min_w_0());
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(10.0))
            .pb(px(10.0))
            .gap(px(8.0))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap(px(8.0))
                    .child(main)
                    .when(self.is_on("Details"), |d| d.child(details)),
            )
            .child(self.signal_card(channel, cx).w(px(340.0)))
    }

    /// How far the movement shifts the signal.
    fn shift_card(&self, channel: &'static Channel, cx: &mut Context<Self>) -> Stateful<Div> {
        let view = self.sky.view(self.tracked, now());
        let up = view.filter(|v| v.elevation > 0.0);
        let shift = up.map_or("Below the horizon".into(), |v| {
            minus(format!("{:+.2} kHz", v.doppler(channel.down) * 1e3))
        });
        let arrives = up.map_or(channel.down, |v| channel.down + v.doppler(channel.down));
        let follow = |name, key: &'static str, cx: &mut Context<Self>| {
            line()
                .min_h(px(36.0))
                .py(px(0.0))
                .child(self.label(name, key, cx).flex_1())
                .child(
                    checkbox(key, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key))),
                )
        };
        card()
            .id("shift")
            .overflow_y_scroll()
            .gap(px(0.0))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(headline("Doppler"))
                    .child(
                        checkbox("Doppler", self.is_on("Doppler"))
                            .on_click(Self::act(cx, |s| s.toggle("Doppler"))),
                    ),
            )
            .child(self.fact("Shift now", "Doppler", shift, cx))
            .child(self.fact(
                "It sends on",
                "Doppler",
                format!("{:.4} MHz", channel.down),
                cx,
            ))
            .child(self.fact(
                "Arrives here on",
                "Doppler",
                format!("{arrives:.4} MHz"),
                cx,
            ))
            .child(follow("Tune when it rises", "Follow receive", cx).border_b_0())
    }

    /// Where the satellite is and how long it can be heard.
    fn above_card(&self, cx: &mut Context<Self>) -> Div {
        let (pass, moment) = (self.pass_in_view(), now());
        let [look, when, azimuth, far] = self.pass_words(pass, moment);
        let size = (self.window.1 * 0.3).clamp(210.0, 330.0) - 90.0;
        card()
            .overflow_hidden()
            .child(
                row()
                    .flex_none()
                    .gap(px(8.0))
                    .child(headline(self.time_left(pass, moment)))
                    .children(self.info("Sky plot", cx)),
            )
            .child(
                row()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex_none()
                            .size(px(size.min(self.window.0 * 0.1)))
                            .child(self.sky_plot(pass, moment)),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.0))
                            .children(look)
                            .children(when)
                            .children(azimuth.map(dim))
                            .children(far.map(dim)),
                    ),
            )
    }

    /// Receive, what the signal is for, and the other signals of the satellite.
    fn signal_card(&self, channel: &'static Channel, cx: &mut Context<Self>) -> Stateful<Div> {
        let part = card()
            .id("signal")
            .flex_none()
            .min_h_0()
            .overflow_y_scroll();
        let Some(rx) = self.receiver() else {
            return part.child("There is no receiver.").child(
                chip("add", "Add a radio", false)
                    .on_click(Self::act(cx, |s| s.tablet.open(Sheet::Radios))),
            );
        };
        let purpose = channel.purpose();
        let near =
            (self.listened_mhz() - channel.down).abs() * 1e3 <= (channel.width / 2.0).max(3.0);
        let away = (!near).then(|| {
            column()
                .gap(px(8.0))
                .child(
                    dim(format!(
                        "The receiver is not on this signal, which is on {:.4} MHz.",
                        channel.down
                    ))
                    .whitespace_normal(),
                )
                .child(
                    chip("tune", "Tune here", true)
                        .on_click(Self::act(cx, move |s| s.listen_to_channel(channel))),
                )
        });
        let lines = match purpose {
            Purpose::Repeater | Purpose::Transponder => self.talk_lines(channel, cx),
            Purpose::Picture => vec![
                above("Picture mode").into_any_element(),
                self.picture_modes(cx).into_any_element(),
                chip("save picture", "Save this picture", false)
                    .on_click(Self::act(cx, |s| {
                        if !s.is_picture_saved() {
                            s.save_this_picture();
                        }
                    }))
                    .into_any_element(),
            ],
            Purpose::Weather => vec![
                self.switch_row("Record spectrum", "Record spectrum", cx)
                    .into_any_element(),
                hint("The app does not turn this signal into a picture. Record the spectrum and open it in a program that does.")
                    .into_any_element(),
            ],
            Purpose::Beacon | Purpose::Voice => vec![
                self.mode_segments(cx).into_any_element(),
                self.switch_row("Record audio", "Record audio", cx)
                    .into_any_element(),
            ],
            Purpose::Data => vec![
                self.switch_row("Record audio", "Record audio", cx)
                    .into_any_element(),
                self.switch_row("Record spectrum", "Record spectrum", cx)
                    .into_any_element(),
                hint("The app does not decode this signal. Record it for a program that does.")
                    .into_any_element(),
            ],
        };
        let all = SATELLITES[self.tracked].channels.iter().enumerate();
        let others: Vec<_> = all
            .filter(|(_, c)| !std::ptr::eq(*c, channel))
            .map(|(i, c)| {
                let ways = if c.sends() { ", RX+TX" } else { "" };
                line()
                    .id(("other", i))
                    .cursor_pointer()
                    .child(two_lines(
                        c.name,
                        format!("{}{ways}, {:.4} MHz", c.purpose().label(), c.down),
                    ))
                    .child(dim(MORE).flex_none())
                    .on_click(Self::act(cx, move |s| {
                        if s.has_radio() {
                            s.listen_to_channel(c)
                        }
                    }))
            })
            .collect();
        let part = part
            .child(
                row()
                    .flex_none()
                    .child(headline(purpose.label()).flex_1())
                    .children(self.out_button(Module::Frequencies, cx)),
            )
            .child(self.large_digits(308.0, cx))
            .children(away)
            .child(self.level_bar())
            .child(
                row()
                    .flex_none()
                    .gap(px(10.0))
                    .child(
                        round("mute", if rx.muted { "mute" } else { "sound" }, rx.muted)
                            .on_click(Self::act(cx, Self::toggle_mute)),
                    )
                    .child(
                        self.slide_row("", Slider::Volume, format!("{:.0} %", rx.volume), cx)
                            .flex_1()
                            .min_w_0(),
                    ),
            )
            .children(lines)
            .when(!others.is_empty(), |d| {
                d.child(above(format!("Also from {}", SATELLITES[self.tracked].name)).pt(px(8.0)))
                    .child(column().flex_none().children(others))
            });
        self.scrolls("signal", part, cx)
    }

    /// What one needs to talk: where to send, a test of the microphone, and the logbook.
    fn talk_lines(&self, channel: &'static Channel, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let send = self.send_frequency().map(|hz| {
            line()
                .min_h(px(44.0))
                .py(px(0.0))
                .whitespace_nowrap()
                .child(
                    self.label("You send on", "Follow send", cx)
                        .flex_1()
                        .text_color(rgb(hue().text_dim)),
                )
                .child(
                    bold(format!("{:.4} MHz", hz / 1e6))
                        .text_size(px(18.0))
                        .text_color(rgb(hue().text_strong)),
                )
        });
        let how = match (channel.purpose(), channel.straight) {
            (Purpose::Transponder, false) => {
                "It moves with the receiver and with the Doppler shift. The satellite turns the band around: send LSB to be heard in USB."
            }
            (Purpose::Transponder, true) => {
                "It moves with the receiver and with the Doppler shift. Send in the same mode as you hear."
            }
            _ => {
                "Corrected for the Doppler shift. Set it on your transceiver, the app does not send yet."
            }
        };
        let speaking = self.is_speaking();
        let mut lines: Vec<AnyElement> = Vec::new();
        lines.extend(send.map(IntoElement::into_any_element));
        lines.push(hint(how).into_any_element());
        if channel.purpose() == Purpose::Transponder {
            lines.push(self.mode_segments(cx).into_any_element());
        }
        lines.extend([
            self.slide_row(
                "Mic gain",
                Slider::Microphone,
                format!("{:.0} %", self.value(Slider::Microphone)),
                cx,
            )
            .into_any_element(),
            self.speak_button(if speaking { 76.0 } else { 56.0 }, cx)
                .into_any_element(),
            chip("hear", "Listen to the last test", false)
                .on_click(Self::act(cx, Self::hear_test))
                .into_any_element(),
            above("Log this contact").into_any_element(),
        ]);
        lines.extend(self.contact_lines(cx));
        lines
    }
}

fn hint(text: &'static str) -> Div {
    dim(text).text_size(px(small())).whitespace_normal()
}
