// SPDX-License-Identifier: MPL-2.0

//! The transmitter, a part of the Listen screen where that has three columns, and a screen of its own elsewhere: what would be sent is made as a transmitter makes it, and goes into a recording, which the app
//! then receives like any other signal. So one hears how one would sound. Nothing goes on the air: there is no code that
//! reaches a transmitter.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};
use perfect_sdr_engine::{Message, TestPlan, TestTransmission};
use serde_json::{Value, json};

use crate::borders::Part;
use crate::screen::mhz;
use crate::sound;
use crate::station::*;
use crate::theme::*;

pub const TEXT: &str = "Morse text";
pub const SPEED: &str = "Morse speed";
pub const LONGEST: &str = "Longest transmission";
pub const LOWER: &str = "Lower sound while sending";

/// Where one sends compared to the receiver, and what is typed for it, both in MHz.
pub const WAY: &str = "Send on";
pub const SHIFT: &str = "Repeater shift";
pub const SEND_MHZ: &str = "Send frequency";
pub const SAME: &str = "Same";
pub const REPEATER: &str = "Repeater";
pub const OTHER: &str = "Other";

/// Amateur bands in Europe (IARU region 1), in MHz. Some countries allow less.
const HAM: [(f64, f64); 16] = [
    (1.81, 2.0),
    (3.5, 3.8),
    (7.0, 7.2),
    (10.1, 10.15),
    (14.0, 14.35),
    (18.068, 18.168),
    (21.0, 21.45),
    (24.89, 24.99),
    (28.0, 29.7),
    (50.0, 52.0),
    (144.0, 146.0),
    (430.0, 440.0),
    (1240.0, 1300.0),
    (2300.0, 2450.0),
    (5650.0, 5850.0),
    (10000.0, 10500.0),
];

/// Where and how something is sent.
#[derive(Clone, Copy)]
pub struct Place {
    pub hz: f64,
    pub mode: Mode,
    /// In Hz.
    pub width: f64,
}

/// The test that is being made, and the one before.
#[derive(Default)]
pub struct Tests {
    now: Option<(TestTransmission, Place)>,
    pub last: Option<(PathBuf, f64, Place)>,
    speaks: bool,
    /// Used without a receiver: that of the last test, or what was chosen since.
    alone: Option<Place>,
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// How far from its output a repeater listens, in MHz, in Germany and most countries around it.
pub fn usual_shift(hz: f64) -> Option<f64> {
    match hz / 1e6 {
        m if (144.0..=146.0).contains(&m) => Some(-0.6),
        m if (430.0..=440.0).contains(&m) => Some(-7.6),
        _ => None,
    }
}

/// A number as people type it, also with a comma or a real minus.
fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".").replace('\u{2212}', "-");
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}

pub fn is_ham(hz: f64) -> bool {
    HAM.iter().any(|b| (b.0..=b.1).contains(&(hz / 1e6)))
}

impl Station {
    /// Whether a test is being made at the moment.
    pub fn is_testing(&self) -> bool {
        self.tests.now.is_some()
    }

    /// Whether the microphone is on.
    pub fn is_speaking(&self) -> bool {
        self.is_testing() && self.tests.speaks
    }

    /// Seconds and loudness of the test that is being made.
    pub fn test_now(&self) -> Option<(f64, f32)> {
        let state = self.tests.now.as_ref()?.0.state();
        Some((state.seconds, state.level))
    }

    /// The name of the last test, its length in seconds and where it would have been sent.
    pub fn last_test(&self) -> Option<(String, f64, Place)> {
        let (path, seconds, place) = self.tests.last.as_ref()?;
        Some((name(path), *seconds, *place))
    }

    /// The frequency and the mode of the receiver, or those of FM on 2 m without one.
    pub fn sending_place(&self) -> Place {
        let uplink = self.qo100_downlink().and_then(|_| self.own_uplink());
        match self.receiver() {
            Some(rx) => Place {
                hz: uplink.unwrap_or_else(|| self.sending_to(rx.frequency)),
                mode: rx.mode,
                width: rx.width * 1e3,
            },
            None => {
                let alone = self.tests.alone.unwrap_or(Place {
                    hz: 145.5e6,
                    mode: Mode::Nfm,
                    width: Mode::Nfm.width() * 1e3,
                });
                Place {
                    hz: self.sending_to(alone.hz),
                    ..alone
                }
            }
        }
    }

    /// The frequency of the receiver, or that of the last test without one.
    pub fn sending_from(&self) -> f64 {
        match self.receiver() {
            Some(rx) => rx.frequency,
            None => self.tests.alone.map_or(145.5e6, |a| a.hz),
        }
    }

    /// Whether one can choose where to send: only the three columns show it, and QO-100 has its own rule.
    pub fn chooses_way(&self) -> bool {
        self.has_columns() && self.receiver().is_some() && self.qo100_downlink().is_none()
    }

    /// Without a receiver there is nothing to send on the frequency of.
    pub fn sending_way(&self) -> &'static str {
        match self.receiver() {
            _ if !self.has_columns() => SAME,
            None => OTHER,
            Some(_) => self.option(WAY),
        }
    }

    fn sending_to(&self, hz: f64) -> f64 {
        let to = match self.sending_way() {
            REPEATER => {
                let shift = number(self.text(SHIFT)).or(usual_shift(hz));
                hz + shift.unwrap_or(0.0) * 1e6
            }
            OTHER => number(self.text(SEND_MHZ)).map_or(hz, |m| m * 1e6),
            _ => hz,
        };
        // What is being typed is not always a frequency yet.
        if (1e5..=250e9).contains(&to) { to } else { hz }
    }

    pub fn send_there(&mut self, way: &'static str) {
        self.set_option(WAY, way);
        if way == OTHER {
            self.edit(SEND_MHZ);
        }
    }

    /// What the large button does: Morse code in CW and the voice in all others. Again ends it.
    pub fn send_or_stop(&mut self) {
        match self.sending_place().mode == Mode::Cw && !self.is_testing() {
            true => self.send_morse(),
            false => self.toggle_speaking(),
        }
    }

    /// After so many seconds a test ends.
    pub fn longest_test(&self) -> f64 {
        let minutes = self.option(LONGEST).split(' ').next();
        60.0 * minutes.and_then(|n| n.parse().ok()).unwrap_or(3.0)
    }

    /// The mode for a test without a receiver.
    pub fn test_mode(&self) -> Option<Mode> {
        let here = self.screen == Screen::Transmit || self.can_send_here();
        let alone = here && self.receiver().is_none();
        alone.then(|| self.sending_place().mode)
    }

    pub fn set_test_mode(&mut self, mode: Mode) {
        self.tests.alone = Some(Place {
            mode,
            width: mode.width() * 1e3,
            ..self.sending_place()
        });
    }

    /// How much louder the voice becomes: nothing at the left, as it is in the middle, ten times at the right.
    fn microphone_gain(&self) -> f32 {
        match self.value(Slider::Microphone) {
            0.0 => 0.0,
            value => 10f32.powf(value / 50.0 - 1.0),
        }
    }

    fn start_test(&mut self, message: Message) {
        let place = self.sending_place();
        self.tests.speaks = matches!(message, Message::Voice(_));
        let plan = TestPlan {
            folder: self.recordings_folder(),
            frequency: place.hz,
            mode: place.mode.demodulation(),
            width: place.width,
            message,
            longest: Duration::from_secs_f64(self.longest_test()),
        };
        match TestTransmission::start(plan, self.microphone_gain()) {
            Ok(test) => self.tests.now = Some((test, place)),
            Err(e) => self.say(e),
        }
    }

    /// Starts or ends speaking.
    pub fn toggle_speaking(&mut self) {
        if let Some((test, _)) = &self.tests.now {
            test.stop();
            return;
        }
        if self.remote {
            // A program must not listen to the room.
            return self.say("The microphone can only be switched on by hand, in the app");
        }
        #[cfg(target_os = "ios")]
        crate::ios::ask_microphone();
        #[cfg(not(target_os = "ios"))]
        self.speak();
    }

    /// Goes on when the microphone may be opened.
    pub fn speak(&mut self) {
        if self.is_testing() {
            return;
        }
        // The mode and the frequency of the recording that is heard go on.
        self.tests.alone = Some(self.sending_place());
        self.close_recording();
        let id = self.text(sound::MICROPHONE).to_string();
        self.start_test(Message::Voice(Some(id).filter(|id| !id.is_empty())));
        #[cfg(target_os = "ios")]
        if !self.is_testing() {
            crate::ios::listen_only();
        }
    }

    pub fn send_morse(&mut self) {
        if self.is_testing() {
            return self.say("Another test is not finished yet");
        }
        let speed = self.option(SPEED).split(' ').next();
        let speed = speed.and_then(|n| n.parse().ok()).unwrap_or(20.0);
        self.start_test(Message::Morse(self.text(TEXT).to_string(), speed));
    }

    /// Receives the last test.
    pub fn hear_test(&mut self) {
        let Some((path, _, place)) = self.tests.last.clone() else {
            return self.say("Make a test first");
        };
        if self.is_testing() {
            return self.say("Another test is not finished yet");
        }
        // The screen of a satellite would take it for a signal from there.
        self.show(Screen::Transmit);
        if let Err(e) = self.open_recording(&path) {
            return self.say(e);
        }
        if let Some(index) = self.receivers.iter().position(|r| r.device == PLAYED) {
            self.select(index);
            self.tune(place.hz);
            self.set_mode(place.mode);
        }
    }

    /// Runs with every refresh.
    pub fn follow_test(&mut self) {
        let gain = self.microphone_gain();
        let Some((test, place)) = &self.tests.now else {
            return;
        };
        test.set_gain(gain);
        let (state, mut place) = (test.state(), *place);
        let Some(done) = state.done else { return };
        self.tests.now = None;
        #[cfg(target_os = "ios")]
        if self.tests.speaks {
            crate::ios::listen_only();
        }
        match done {
            Ok(path) => {
                if !self.tests.speaks {
                    place.mode = Mode::Cw;
                }
                self.say(match phone() {
                    true => "The test is recorded. Touch Play to hear it".into(),
                    false => format!("Test recorded, {}. Press Listen to receive it", name(&path)),
                });
                self.tests.last = Some((path, state.seconds, place));
            }
            Err(e) => self.say(e),
        }
    }

    /// For other programs.
    pub fn test_state(&self) -> Value {
        json!({
            "running": self.is_testing(),
            "last": self.tests.last.as_ref().map(|(path, seconds, place)| json!({
                "file": path, "seconds": seconds, "frequency_hz": place.hz,
            })),
            "on_the_air": false,
        })
    }

    /// What the button for the voice says, what is to be known about it, and how loud the voice is.
    pub fn speak_words(&self) -> (String, &'static str, f32) {
        let state = self.tests.now.as_ref().map(|t| t.0.state());
        let on = self.is_speaking();
        let level = state.as_ref().map_or(0.0, |s| s.level);
        let label = match &state {
            Some(s) if on => format!("Stop, {:.0} s", s.seconds.floor()),
            _ => "Speak a test".into(),
        };
        let hint = match (on, level) {
            (true, l) if l > 1.0 => "Too loud: turn the microphone down or step back.",
            (true, l) if l < 0.03 => "Nothing is heard. Is it the right microphone?",
            (true, _) => "Good. Press again to stop.",
            _ => "Records your signal as it would be sent, to listen to it afterwards.",
        };
        (label, hint, level)
    }

    /// How loud the voice is, from -40 dB to full scale.
    pub fn speak_meter(&self, level: f32) -> Div {
        let shown = (20.0 * level.max(1e-4).log10() + 40.0) / 40.0;
        let color = if level > 1.0 {
            hue().transmit
        } else {
            hue().slider
        };
        self.meter(shown, shown.clamp(0.0, 1.0), color, 9.0)
    }

    /// The button for the voice with the level below it. Also on the screen of QO-100.
    pub fn speak_controls(&self, cx: &mut Context<Self>) -> Div {
        let on = self.is_speaking();
        let (label, hint, level) = self.speak_words();
        let gain = self.value(Slider::Microphone);
        column()
            .flex_none()
            .gap(px(8.0))
            .child(
                div()
                    .id("speak")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(56.0))
                    .rounded(px(theme().radius))
                    .bg(rgb(if on {
                        hue().transmit
                    } else {
                        hue().transmit_ready
                    }))
                    .text_color(rgb(hue().text_strong))
                    .text_size(px(17.0))
                    .font_weight(MEDIUM)
                    .cursor_pointer()
                    .child(label)
                    .on_click(Self::act(cx, Self::toggle_speaking)),
            )
            .child(self.speak_meter(level))
            .child(dim(hint))
            .child(self.slider_row("Mic gain", Slider::Microphone, format!("{gain:.0}%"), cx))
    }

    /// Whether one may send there.
    pub fn sending_verdict(&self) -> String {
        match self.qo100_send() {
            Some(Err(why)) => why.to_string(),
            Some(Ok(_)) => "Allowed by the QO-100 band plan".into(),
            None if is_ham(self.sending_place().hz) => "Inside a ham band".into(),
            None => "Outside the ham bands".into(),
        }
    }

    pub fn transmit(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let place = self.sending_place();
        let verdict = self.sending_verdict();
        let mode = place.mode.label();
        let last = self.tests.last.as_ref();
        self.side(
            "transmit controls",
            Part::Transmit,
            "Test transmitter: nothing goes on the air",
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
                        .child(format!("{} MHz {mode}", mhz(place.hz))),
                )
                .child(dim(verdict)),
        )
        .child(rule())
        .child(self.title("Voice", "Speak a test", cx))
        .child(self.speak_controls(cx))
        .child(
            row()
                .flex_none()
                .justify_between()
                .gap(px(8.0))
                .child(dim(self.microphone_name()).min_w_0().truncate())
                .child(
                    button("microphone", "Microphone", false)
                        .flex_none()
                        .on_click(Self::act(cx, |s| s.open_settings("Transmit"))),
                ),
        )
        .child(rule())
        .child(self.title("Morse code", TEXT, cx))
        .child(self.field(TEXT, "CQ CQ DE YOURCALL K", cx).flex_none())
        .child(
            row()
                .flex_none()
                .flex_wrap()
                .gap(px(5.0))
                .children(Self::entries(SPEED).into_iter().map(|speed| {
                    button(speed, speed, self.option(SPEED) == speed)
                        .on_click(Self::act(cx, move |s| s.set_option(SPEED, speed)))
                }))
                .child(
                    button("morse", "Make the signal", true)
                        .on_click(Self::act(cx, Self::send_morse)),
                ),
        )
        .child(rule())
        .child(self.title("Last test", "Last test", cx))
        .child(match last {
            Some((path, seconds, place)) => column()
                .flex_none()
                .gap(px(6.0))
                .child(format!("{} MHz, {seconds:.0} s", mhz(place.hz)))
                .child(dim(name(path)).min_w_0().truncate())
                .child(
                    row()
                        .gap(px(5.0))
                        .child(
                            button("listen", "Listen", true)
                                .on_click(Self::act(cx, Self::hear_test)),
                        )
                        .child(
                            button("folder", "Show in folder", false)
                                .on_click(Self::act(cx, |s| s.open_recordings = true)),
                        ),
                ),
            None => dim("None yet"),
        })
        .child(rule())
        .child(dim(
            "Sending on the air needs a radio that can transmit, such as a Pluto+. The app does not work with one yet.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_where_repeaters_listen() {
        assert_eq!(usual_shift(145.6e6), Some(-0.6));
        assert_eq!(usual_shift(438.8e6), Some(-7.6));
        assert_eq!(usual_shift(14.2e6), None);
        assert_eq!(number(" \u{2212}0,6 "), Some(-0.6));
        assert_eq!(number("-"), None);
    }

    #[test]
    fn knows_the_ham_bands() {
        assert!(is_ham(145.5e6) && is_ham(7.1e6) && is_ham(2400.1e6));
        assert!(!is_ham(100e6) && !is_ham(27.2e6) && !is_ham(156.8e6));
        for (_, hz, _) in crate::ribbon::AMATEUR {
            assert!(is_ham(hz * 1e6), "{hz}");
        }
    }
}
