// SPDX-License-Identifier: MPL-2.0

//! The transceiver beside the computer, such as an Icom, Kenwood or Yaesu: connecting it, and keeping its frequency and
//! mode together with those of the selected receiver.
//!
//! The switch "Transceiver" and the settings say what should be; [`Station::follow_transceiver`] makes it so.
//! Nothing here can make the radio transmit, see `crates/rig`.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};
use perfect_sdr_rig::{self as rig, Address, Connection, Rig, Status};
use serde_json::{Value, json};

use crate::ribbon::{Action::*, Entry};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;

/// The switch that connects it.
pub const SWITCH: &str = "Transceiver";
pub const WAY: &str = "Transceiver connection";
pub const HAMLIB: &str = "Hamlib";
pub const ICOM: &str = "Icom network";
pub const WAYS: &[&str] = &[HAMLIB, ICOM];
pub const ADDRESS: &str = "Transceiver address";
pub const USER: &str = "Transceiver user";
pub const PASSWORD: &str = "Transceiver password";
/// Not connected again while one of them is being typed.
const FIELDS: [&str; 3] = [ADDRESS, USER, PASSWORD];

pub const FOLLOW: &str = "Follow transceiver";
pub const FOLLOWS: &[&str] = &["Off", RECEIVER, TRANSCEIVER, BOTH];
const RECEIVER: &str = "Receiver follows";
const TRANSCEIVER: &str = "Transceiver follows";
const BOTH: &str = "Both ways";

/// The receiver moves by less than this because of the Doppler shift alone: not worth a word to the transceiver, in Hz.
const SMALL: f64 = 20.0;

/// The same mode for a transceiver.
fn for_radio(mode: Mode) -> rig::Mode {
    match mode {
        Mode::Lsb => rig::Mode::Lsb,
        Mode::Usb => rig::Mode::Usb,
        Mode::Cw => rig::Mode::Cw,
        Mode::Am => rig::Mode::Am,
        Mode::Nfm => rig::Mode::Fm,
        Mode::Wfm => rig::Mode::Wfm,
    }
}

fn for_receiver(mode: rig::Mode) -> Option<Mode> {
    Mode::ALL.into_iter().find(|m| for_radio(*m) == mode)
}

/// Strength in the words of a radio, from dB above S9.
fn strength(level: f32) -> String {
    if level >= 1.0 {
        format!("S9 +{level:.0} dB")
    } else {
        format!("S{:.0}", (9.0 + level / 6.0).floor().clamp(0.0, 9.0))
    }
}

/// Where the transceiver is tuned.
#[derive(Clone, Copy, PartialEq, Debug)]
struct There {
    hz: f64,
    /// `None` for a mode the receiver does not have.
    mode: Option<Mode>,
}

/// Where the selected receiver is tuned.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Here {
    /// What was chosen, and where the signal arrives with the Doppler shift.
    chosen: f64,
    received: f64,
    mode: Mode,
}

/// What has to be done so that both are together again.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Nothing,
    Receiver(Option<f64>, Option<Mode>),
    Transceiver(Option<f64>, Option<Mode>),
}

/// Notices which of the two was changed by hand. Only a change moves the other one, so they cannot chase each other.
#[derive(Default)]
struct Follower {
    way: &'static str,
    /// Both as they were at the last look.
    there: Option<There>,
    here: Option<Here>,
    /// The transceiver was asked for something. What it says next is its answer, even if it has rounded.
    asked: bool,
}

impl Follower {
    fn step(&mut self, way: &'static str, there: There, here: Option<Here>) -> Step {
        let (to_receiver, to_transceiver) = (
            matches!(way, RECEIVER | BOTH),
            matches!(way, TRANSCEIVER | BOTH),
        );
        let new = self.way != way || self.there.is_none();
        self.way = way;
        let before = self.there.replace(there).unwrap_or(there);
        let answer = std::mem::take(&mut self.asked);
        if new {
            // The transceiver is never moved just because it was connected.
            self.here = here;
            return match (to_receiver, here) {
                (true, Some(_)) => Step::Receiver(Some(there.hz), there.mode),
                _ => Step::Nothing,
            };
        }
        if before != there && !answer && to_receiver && here.is_some() {
            return Step::Receiver(
                (before.hz != there.hz).then_some(there.hz),
                there.mode.filter(|_| before.mode != there.mode),
            );
        }
        let (Some(old), Some(now)) = (self.here, here) else {
            self.here = here;
            return Step::Nothing;
        };
        let tuned = old.chosen != now.chosen || (old.received - now.received).abs() >= SMALL;
        if !tuned && old.mode == now.mode {
            return Step::Nothing;
        }
        self.here = here;
        let hz = Some(now.received).filter(|hz| tuned && *hz != there.hz);
        let mode = Some(now.mode).filter(|m| old.mode != *m && there.mode != Some(*m));
        if !to_transceiver || (hz.is_none() && mode.is_none()) {
            return Step::Nothing;
        }
        self.asked = true;
        Step::Transceiver(hz, mode)
    }
}

#[derive(Default)]
pub struct Transceiver {
    rig: Option<(Address, Rig)>,
    pub status: Status,
    follower: Follower,
}

impl Transceiver {
    /// Says goodbye to the radio, which takes a moment.
    pub fn close(&mut self) {
        if let Some((_, rig)) = self.rig.take() {
            rig.close();
        }
    }

    fn there(&self) -> Option<There> {
        let mode = self.status.mode.as_ref().and_then(|m| m.like);
        Some(There {
            hz: self.status.frequency?,
            mode: mode.and_then(for_receiver),
        })
    }

    fn ask(&self, hz: Option<f64>, mode: Option<Mode>) {
        if let Some((_, rig)) = &self.rig {
            if let Some(hz) = hz {
                rig.set_frequency(hz);
            }
            if let Some(mode) = mode {
                rig.set_mode(for_radio(mode));
            }
        }
    }
}

impl Station {
    fn transceiver_address(&self) -> Address {
        let text = |name| self.text(name).trim().to_string();
        match self.option(WAY) {
            ICOM => Address::Icom {
                host: text(ADDRESS),
                user: text(USER),
                password: self.text(PASSWORD).into(),
            },
            _ => Address::Rigctld(match text(ADDRESS) {
                empty if empty.is_empty() => "localhost".into(),
                address => address,
            }),
        }
    }

    /// Connects or disconnects as the switch says, and moves whichever has to follow. Runs all the time.
    pub fn follow_transceiver(&mut self) {
        if !self.is_on(SWITCH) {
            if self.transceiver.rig.is_some() {
                self.transceiver = Transceiver::default();
            }
            return;
        }
        if !self.editing.is_some_and(|f| FIELDS.contains(&f)) {
            let wanted = self.transceiver_address();
            if self.transceiver.rig.as_ref().map(|r| &r.0) != Some(&wanted) {
                self.transceiver = Transceiver {
                    rig: Some((wanted.clone(), Rig::connect(wanted))),
                    ..Default::default()
                };
            }
        }
        let Some((_, rig)) = &self.transceiver.rig else {
            return;
        };
        if let Some(text) = rig.take_rejected() {
            self.notice = Some((text, self.ticks));
        }
        self.transceiver.status = rig.status();
        let Some(there) = self.transceiver.there() else {
            // Much may have changed until it is connected again.
            self.transceiver.follower = Follower::default();
            return;
        };
        if !self.transceiver.status.settled {
            return;
        }
        let (way, here) = (self.option(FOLLOW), self.tuned_here());
        match self.transceiver.follower.step(way, there, here) {
            Step::Nothing => {}
            Step::Receiver(hz, mode) => self.tune_like_transceiver(hz, mode),
            Step::Transceiver(hz, mode) => self.transceiver.ask(hz, mode),
        }
    }

    fn tuned_here(&self) -> Option<Here> {
        self.receiver().map(|r| Here {
            chosen: r.frequency,
            received: r.received(),
            mode: r.mode,
        })
    }

    fn tune_like_transceiver(&mut self, hz: Option<f64>, mode: Option<Mode>) {
        let Some((shift, now)) = self.receiver().map(|r| (r.shift, r.mode)) else {
            return;
        };
        if let Some(hz) = hz {
            self.tune(hz - shift);
        }
        if let Some(mode) = mode.filter(|m| *m != now) {
            self.set_mode(mode);
        }
        self.transceiver.follower.here = self.tuned_here();
    }

    fn connected_transceiver(&self) -> Result<There, String> {
        self.transceiver
            .there()
            .ok_or("The transceiver is not connected".into())
    }

    /// Tunes the receiver to where the transceiver is, once.
    pub fn take_from_transceiver(&mut self) -> Result<(), String> {
        let there = self.connected_transceiver()?;
        self.receiver().ok_or("There is no receiver")?;
        self.tune_like_transceiver(Some(there.hz), there.mode);
        Ok(())
    }

    /// Tunes the transceiver to where the receiver is, once.
    pub fn send_to_transceiver(&mut self) -> Result<(), String> {
        let here = self.tuned_here().ok_or("There is no receiver")?;
        self.set_transceiver(Some(here.received), Some(here.mode))
    }

    fn set_transceiver(&mut self, hz: Option<f64>, mode: Option<Mode>) -> Result<(), String> {
        let there = self.connected_transceiver()?;
        // Its data modes sound the same and stay.
        self.transceiver
            .ask(hz, mode.filter(|m| there.mode != Some(*m)));
        Ok(())
    }

    pub fn or_say(&mut self, done: Result<(), String>) {
        if let Err(e) = done {
            self.notice = Some((e, self.ticks));
        }
    }

    /// What it is doing, in a few words.
    pub fn transceiver_words(&self) -> String {
        if !self.is_on(SWITCH) {
            return "Not connected".into();
        }
        let status = &self.transceiver.status;
        match &status.connection {
            Connection::Connecting => "Connecting".into(),
            Connection::Connected => status.name.clone().unwrap_or("Connected".into()),
            Connection::Retrying(reason) => format!("Trying again: {reason}"),
            Connection::Refused(reason) => reason.clone(),
        }
    }

    /// For the status bar, while it is switched on.
    pub fn transceiver_line(&self) -> Option<String> {
        let status = &self.transceiver.status;
        let name = status.name.as_deref().unwrap_or(SWITCH);
        self.is_on(SWITCH).then(|| match status.frequency {
            Some(hz) => format!("{name}: {} MHz", mhz(hz)),
            None => format!("{SWITCH}: {}", self.transceiver_words()),
        })
    }

    /// The tab Transceiver.
    pub fn transceiver_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let entry = |name, picture, action| -> Entry { (name, picture, name, action) };
        vec![
            self.pictures(
                "Connection",
                vec![
                    ("Connect", "own", "Connect transceiver", Switch(SWITCH)),
                    (
                        "Settings",
                        "dsp",
                        "Transceiver settings",
                        Do(|s| s.open_settings(SWITCH)),
                    ),
                ],
                cx,
            ),
            self.group(SWITCH, self.transceiver_display(), cx),
            self.choices(FOLLOW, FOLLOW, FOLLOWS, cx),
            self.pictures(
                "Once",
                vec![
                    entry(
                        "Take over",
                        "back",
                        Do(|s| {
                            let done = s.take_from_transceiver();
                            s.or_say(done);
                        }),
                    ),
                    entry(
                        "Send to radio",
                        "fwd",
                        Do(|s| {
                            let done = s.send_to_transceiver();
                            s.or_say(done);
                        }),
                    ),
                ],
                cx,
            ),
        ]
    }

    /// Frequency, mode and meter of the radio, or why there are none.
    fn transceiver_display(&self) -> Div {
        let status = &self.transceiver.status;
        let content = column().w(px(270.0)).gap(px(4.0)).justify_center();
        let Some(hz) = status.frequency else {
            return content.child(
                div()
                    .text_color(rgb(hue().text_soft))
                    .line_clamp(3)
                    .child(self.transceiver_words()),
            );
        };
        let mode = status.mode.as_ref().map(|m| m.name.clone());
        let level = status.level;
        content
            .child(
                row()
                    .justify_between()
                    .child(
                        bold(format!("{} MHz", mhz(hz)))
                            .text_size(px(17.0))
                            .line_height(px(22.0)),
                    )
                    .children(mode.map(bold)),
            )
            .children(level.map(|l| {
                // From S0 to S9 +60 dB.
                let part = (l + 54.0) / 114.0;
                self.meter(part, part, hue().text_soft, 8.0)
            }))
            .child(
                row()
                    .justify_between()
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim))
                    .child(self.transceiver_words())
                    .children(level.map(strength)),
            )
    }

    pub fn transceiver_state(&self) -> Value {
        let status = &self.transceiver.status;
        json!({
            "on": self.is_on(SWITCH),
            "connected": status.connection == Connection::Connected,
            "status": self.transceiver_words(),
            "frequency_hz": status.frequency,
            "mode": status.mode.as_ref().map(|m| m.name.as_str()),
            "db_above_s9": status.level.map(|l| (l * 10.0).round() / 10.0),
            "follow": self.option(FOLLOW),
        })
    }

    /// The tool `transceiver`.
    pub fn transceiver_command(
        &mut self,
        action: Option<&str>,
        frequency: Option<f64>,
        mode: Option<Mode>,
    ) -> Result<Value, String> {
        match action {
            None | Some("state") => {}
            Some("connect" | "disconnect") => {
                if self.is_on(SWITCH) != (action == Some("connect")) {
                    self.toggle(SWITCH);
                }
                self.follow_transceiver();
            }
            Some("take_over") => self.take_from_transceiver()?,
            Some("send") => self.send_to_transceiver()?,
            Some(_) => {
                return Err("action must be state, connect, disconnect, take_over or send".into());
            }
        }
        if frequency.is_some_and(|hz| !(1e3..=1e12).contains(&hz)) {
            return Err("frequency_hz is not possible".into());
        }
        if frequency.is_some() || mode.is_some() {
            self.set_transceiver(frequency, mode)?;
        }
        Ok(self.transceiver_state())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there(hz: f64) -> There {
        There {
            hz,
            mode: Some(Mode::Usb),
        }
    }

    fn here(hz: f64) -> Option<Here> {
        Some(Here {
            chosen: hz,
            received: hz,
            mode: Mode::Usb,
        })
    }

    #[test]
    fn connecting_never_moves_the_transceiver() {
        for way in FOLLOWS {
            let step = Follower::default().step(way, there(14.2e6), here(7.1e6));
            let taken = Step::Receiver(Some(14.2e6), Some(Mode::Usb));
            let expected = if [RECEIVER, BOTH].contains(way) {
                taken
            } else {
                Step::Nothing
            };
            assert_eq!(step, expected, "{way}");
        }
    }

    #[test]
    fn the_one_that_is_turned_moves_the_other() {
        let mut f = Follower::default();
        f.step(BOTH, there(14.2e6), here(14.2e6));
        assert_eq!(f.step(BOTH, there(14.2e6), here(14.2e6)), Step::Nothing);

        let step = f.step(BOTH, there(14.201e6), here(14.2e6));
        assert_eq!(step, Step::Receiver(Some(14.201e6), None));
        f.here = here(14.201e6);
        assert_eq!(f.step(BOTH, there(14.201e6), here(14.201e6)), Step::Nothing);

        let step = f.step(BOTH, there(14.201e6), here(14.205_004e6));
        assert_eq!(step, Step::Transceiver(Some(14.205_004e6), None));
        // It rounds. That is no reason to move the receiver.
        let answer = there(14.205e6);
        assert_eq!(f.step(BOTH, answer, here(14.205_004e6)), Step::Nothing);
        assert_eq!(f.step(BOTH, answer, here(14.205_004e6)), Step::Nothing);
        // A turn of the knob after that is.
        let step = f.step(BOTH, there(14.205_01e6), here(14.205_004e6));
        assert_eq!(step, Step::Receiver(Some(14.205_01e6), None));
    }

    #[test]
    fn each_way_goes_only_one_way() {
        let mut f = Follower::default();
        f.step(RECEIVER, there(14.2e6), here(14.2e6));
        assert_eq!(f.step(RECEIVER, there(14.2e6), here(7e6)), Step::Nothing);
        f.step(TRANSCEIVER, there(14.2e6), here(7e6));
        assert_eq!(f.step(TRANSCEIVER, there(3.7e6), here(7e6)), Step::Nothing);
        let step = f.step(TRANSCEIVER, there(3.7e6), here(7.05e6));
        assert_eq!(step, Step::Transceiver(Some(7.05e6), None));
        f.step("Off", there(7.05e6), here(7.05e6));
        assert_eq!(f.step("Off", there(3.7e6), here(10e6)), Step::Nothing);
    }

    #[test]
    fn the_doppler_shift_is_passed_on_in_steps() {
        let mut f = Follower::default();
        let shifted = |shift| {
            Some(Here {
                chosen: 145.8e6,
                received: 145.8e6 + shift,
                mode: Mode::Nfm,
            })
        };
        let radio = There {
            hz: 145.8e6,
            mode: Some(Mode::Nfm),
        };
        f.step(TRANSCEIVER, radio, shifted(0.0));
        assert_eq!(f.step(TRANSCEIVER, radio, shifted(12.0)), Step::Nothing);
        let step = f.step(TRANSCEIVER, radio, shifted(24.0));
        assert_eq!(step, Step::Transceiver(Some(145.800_024e6), None));
    }

    #[test]
    fn data_modes_of_the_transceiver_stay() {
        let mut f = Follower::default();
        f.step(BOTH, there(14.074e6), here(14.074e6));
        // Frequency only, although the transceiver is in USB for data.
        let step = f.step(BOTH, there(14.074e6), here(14.08e6));
        assert_eq!(step, Step::Transceiver(Some(14.08e6), None));
        f.step(BOTH, there(14.08e6), here(14.08e6));
        let receiver = here(14.08e6).map(|r| Here {
            mode: Mode::Cw,
            ..r
        });
        let step = f.step(BOTH, there(14.08e6), receiver);
        assert_eq!(step, Step::Transceiver(None, Some(Mode::Cw)));
    }

    #[test]
    fn strengths() {
        for (level, text) in [
            (-54.0, "S0"),
            (-60.0, "S0"),
            (-12.0, "S7"),
            (0.0, "S9"),
            (20.0, "S9 +20 dB"),
        ] {
            assert_eq!(strength(level), text);
        }
    }

    #[test]
    fn every_mode_has_its_twin() {
        for mode in Mode::ALL {
            assert_eq!(for_receiver(for_radio(mode)), Some(mode));
        }
    }
}
