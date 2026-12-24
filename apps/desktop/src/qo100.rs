// SPDX-License-Identifier: MPL-2.0

//! QO-100: the converter at the dish, the lock to the beacon that takes out its drift, and the siren that stops sending.

use std::collections::HashMap;
use std::time::Instant;

use gpui::{Context, Div, div, prelude::*, px, rgb};
use perfect_sdr_engine::{BeaconLock, Refusal, SendGuard, TransponderReport};
use serde_json::{Value, json};

use crate::orbit::SATELLITES;
use crate::station::*;
use crate::theme::*;

/// The switch.
pub const LOCK: &str = "Beacon lock";
/// The text field with the frequency of the oscillator in the converter, in MHz, and what most of them have.
pub const LNB: &str = "LNB, MHz";
pub const USUAL_LNB: &str = "9750";

const NAME: &str = "QO-100";
/// The beacon in the middle of the narrow band transponder, and the edges of that, in Hz.
/// AMSAT-DL, QO-100 NB Transponder Bandplan and Operating Guidelines, read in December 2026.
const BEACON: f64 = 10_489.75e6;
const TRANSPONDER: (f64, f64) = (10_489.5e6, 10_490.0e6);
/// Where nobody may send, because there are beacons.
const BEACONS: [(f64, f64); 3] = [
    (10_489.5e6, 10_489.505e6),
    (10_489.745e6, 10_489.755e6),
    (10_489.99e6, 10_490.0e6),
];
/// The satellite sends this much higher than it receives.
const DOWN_MINUS_UP: f64 = 8_089.5e6;
/// The middle of the radio's band, beside the beacon because radios have a spike of their own there.
const BAND_BESIDE_BEACON: f64 = -50e3;
/// Ticks between two attempts to bring the beacon into the band of the radio.
const PATIENCE: u64 = 80;
/// Smaller changes in Hz are not worth tuning for.
const LEAST: f64 = 2.0;

/// What a text says about the converter in Hz, if that can be right for this satellite.
pub fn lnb(text: &str) -> Option<f64> {
    let mhz: f64 = text.trim().replace(',', ".").parse().ok()?;
    // The radio has to end up between 1 MHz and 6 GHz.
    (4_500.0..=10_488.0).contains(&mhz).then_some(mhz * 1e6)
}

/// Where to send to come out at this frequency, if a station may be there.
fn uplink(sky: f64) -> Option<f64> {
    let inside = (TRANSPONDER.0..TRANSPONDER.1).contains(&sky);
    let beacon = BEACONS.iter().any(|b| (b.0..b.1).contains(&sky));
    (inside && !beacon).then_some(sky - DOWN_MINUS_UP)
}

#[derive(Default)]
pub struct Transponder {
    /// Radios whose engine watches, with the frequency of the beacon it was given and when.
    watched: HashMap<usize, (f64, u64)>,
    moved: Option<u64>,
    pub guard: SendGuard,
}

impl Station {
    fn is_on_qo100(&self) -> bool {
        SATELLITES[self.tracked].name == NAME
    }

    /// What the converter takes off the frequencies of the followed satellite, in Hz. Only QO-100 needs one.
    pub fn converter(&self) -> f64 {
        match self.is_on_qo100() {
            true => lnb(self.text(LNB)).unwrap_or(lnb(USUAL_LNB).unwrap_or_default()),
            false => 0.0,
        }
    }

    /// What the selected receiver listens to in MHz, before the converter.
    pub fn listened_mhz(&self) -> f64 {
        self.receiver()
            .map_or(0.0, |r| (r.frequency + self.converter()) / 1e6)
    }

    fn is_on_transponder(&self, rx: &Receiver) -> bool {
        let sky = rx.frequency + self.converter();
        self.is_on_qo100() && (TRANSPONDER.0..=TRANSPONDER.1).contains(&sky)
    }

    /// The frequency a receiver is on, for the logbook: before the converter.
    pub fn on_air(&self, rx: &Receiver) -> f64 {
        match self.is_on_transponder(rx) {
            true => rx.frequency + self.converter(),
            false => rx.frequency,
        }
    }

    /// Where the selected receiver would be answered, if a station may send there.
    pub fn qo100_uplink(&self) -> Option<f64> {
        let rx = self.receiver().filter(|r| self.is_on_transponder(r))?;
        uplink(rx.frequency + self.converter())
    }

    /// What the engine of this radio knows about the transponder.
    fn transponder_report(&self, device: usize) -> Option<TransponderReport> {
        self.transponder.watched.get(&device)?;
        match &self.radio(device)?.source {
            Source::Live { engine, .. } => engine.transponder(),
            Source::Sample { .. } => None,
        }
    }

    fn selected_report(&self) -> Option<TransponderReport> {
        let rx = self.receiver().filter(|r| self.is_on_transponder(r))?;
        self.transponder_report(rx.device)
    }

    /// Drift of converter and radio in Hz, also the last one while the beacon is gone.
    fn drift(&self, report: &TransponderReport) -> Option<f64> {
        Some(report.lock.frequency()? - (BEACON - self.converter()))
    }

    /// How far a receiver on the transponder has to move because of the drift. `None` leaves it to the Doppler shift.
    pub fn beacon_shift(&self, rx: &Receiver) -> Option<f64> {
        if !self.is_on_qo100() {
            return None;
        }
        let known = self
            .transponder_report(rx.device)
            .filter(|_| self.is_on(LOCK) && self.is_on_transponder(rx))
            .and_then(|r| self.drift(&r));
        let new = known.unwrap_or(0.0).round();
        let same = known.is_some() && (new - rx.shift).abs() < LEAST;
        Some(if same { rx.shift } else { new })
    }

    /// Lets the engines watch the transponder while somebody listens to it, and stops sending when the siren sounds.
    pub fn follow_transponder(&mut self) {
        let beacon = BEACON - self.converter();
        let mut watched = std::mem::take(&mut self.transponder.watched);
        watched.retain(|device, _| self.radio(*device).is_some());
        let mut far = None;
        for radio in &self.radios {
            let Source::Live { engine, .. } = &radio.source else {
                continue;
            };
            let device = radio.device;
            // A scan moves the radio by itself.
            let wanted = !self.scans_with(device)
                && self
                    .receivers
                    .iter()
                    .any(|rx| rx.device == device && self.is_on_transponder(rx));
            if !wanted {
                if watched.remove(&device).is_some() {
                    engine.watch_transponder(None);
                }
                continue;
            }
            // Asks again if the radio was connected anew and does not know about it.
            let known = watched.get(&device).is_some_and(|(hz, since)| {
                *hz == beacon && (engine.transponder().is_some() || self.ticks < since + PATIENCE)
            });
            if !known {
                engine.watch_transponder(Some(beacon));
                watched.insert(device, (beacon, self.ticks));
            }
            if radio.running
                && engine
                    .transponder()
                    .is_some_and(|r| r.lock == BeaconLock::OutOfBand)
                && self
                    .transponder
                    .moved
                    .is_none_or(|t| self.ticks > t + PATIENCE)
                && !self.is_on("Center lock")
            {
                engine.set_center(beacon + BAND_BESIDE_BEACON);
                far = Some(self.ticks);
            }
        }
        self.transponder.watched = watched;
        if far.is_some() {
            self.transponder.moved = far;
            // The band has moved, not the receivers.
            self.sync();
        }

        // The siren is only noticed on what is heard.
        if self.transmitting && self.receiver().is_some_and(|r| !self.is_audible(r)) {
            self.play_selected();
            self.sync();
        }
        let siren = self.selected_report().is_some_and(|r| r.siren.is_some());
        let sending = self.transmitting;
        if self
            .transponder
            .guard
            .update(Instant::now(), sending, siren)
        {
            self.transmitting = false;
            self.on.remove("Allow transmitting");
            self.notice = Some((
                "LEILA: your signal is too strong. Sending has stopped".into(),
                self.ticks,
            ));
        }
    }

    /// Whether sending may be allowed again. Whoever does it has to have turned down the power.
    pub fn release_siren(&mut self) -> bool {
        self.transponder.guard.release()
    }

    /// Why sending is refused, for the screen.
    pub fn siren_words(&self) -> Option<&'static str> {
        self.transponder.guard.refusal().map(|r| match r {
            Refusal::TooStrong => "LEILA stopped you. Turn down the power, then allow it again.",
            Refusal::SirenHere => "LEILA's siren sounds here. Wait.",
        })
    }

    /// The lines below the frequencies of QO-100.
    pub fn beacon_lines(&self, cx: &mut Context<Self>) -> Vec<Div> {
        if !self.is_on_qo100() {
            return Vec::new();
        }
        let report = self.selected_report();
        let on = self.is_on(LOCK);
        let minus = |text: String| text.replace('-', "\u{2212}");
        let state = match report.map(|r| r.lock) {
            None => "Not listening here",
            Some(BeaconLock::Searching) => "Searching",
            Some(BeaconLock::Locked(_)) if on => "Locked",
            Some(BeaconLock::Locked(_)) => "Found, not used",
            Some(BeaconLock::Lost(_)) => "Lost, searching",
            Some(BeaconLock::OutOfBand) => "Outside the band",
        };
        let drift = report.and_then(|r| self.drift(&r));
        let level = report.and_then(|r| r.beacon_db);
        let over = report.and_then(|r| r.over_beacon_db);
        let loud = over.is_some_and(|o| o > 0.5);
        let siren = report.is_some_and(|r| r.siren.is_some());
        let line = |label: Div, value: String, strong: bool| {
            row()
                .h(px(28.0))
                .px(px(6.0))
                .justify_between()
                .border_t_1()
                .border_color(rgb(hue().line))
                .child(label.text_color(rgb(hue().text_dim)))
                .child(
                    div()
                        .when(strong, |d| {
                            d.font_weight(MEDIUM).text_color(rgb(hue().text_strong))
                        })
                        .child(value),
                )
        };
        let unknown = || "\u{2013}".to_string();
        vec![
            line(self.label("Beacon", LOCK, cx), state.into(), true),
            line(
                self.label("Drift", "Drift", cx),
                drift.map_or_else(unknown, |d| minus(format!("{:+.3} kHz", d / 1e3))),
                false,
            ),
            line(
                self.label("Beacon above noise", "Beacon above noise", cx),
                level.map_or_else(unknown, |l| format!("{l:.0} dB")),
                false,
            ),
            line(
                self.label("Here against beacon", "Here against beacon", cx),
                over.map_or_else(unknown, |o| {
                    let words = if loud { ", too strong" } else { "" };
                    minus(format!("{o:+.0} dB{words}"))
                }),
                loud,
            ),
            line(
                self.label("LEILA", "LEILA", cx),
                match (siren, report.is_some()) {
                    (true, _) => "Siren".into(),
                    (_, true) => "Quiet".into(),
                    _ => unknown(),
                },
                siren,
            ),
        ]
    }

    /// The same for other programs; null while nobody listens to the transponder.
    pub fn transponder_state(&self) -> Value {
        let Some(report) = self.selected_report() else {
            return Value::Null;
        };
        let state = match report.lock {
            BeaconLock::Searching => "searching",
            BeaconLock::Locked(_) => "locked",
            BeaconLock::Lost(_) => "lost, searching",
            BeaconLock::OutOfBand => "outside the received band",
        };
        json!({
            "beacon": state,
            "corrects_drift": self.is_on(LOCK),
            "drift_hz": self.drift(&report).map(f64::round),
            "beacon_above_noise_db": report.beacon_db.map(f32::round),
            "signal_here_over_beacon_db": report.over_beacon_db.map(f32::round),
            "leila_siren": report.siren.is_some(),
            "sending_refused": self.siren_words(),
            "listening_hz": (self.listened_mhz() * 1e6).round(),
            "uplink_hz": self.qo100_uplink().map(f64::round),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_where_nobody_may_send() {
        assert_eq!(uplink(10_489.65e6), Some(2_400.15e6));
        for beacon in [10_489.502e6, BEACON, 10_489.995e6, 10_490.1e6, 10_489.4e6] {
            assert_eq!(uplink(beacon), None, "{beacon}");
        }
    }

    #[test]
    fn reads_the_converter() {
        assert_eq!(lnb(USUAL_LNB), Some(9.75e9));
        assert_eq!(lnb(" 9749,98 "), Some(9_749.98e6));
        for wrong in ["", "10", "LNB", "10600"] {
            assert_eq!(lnb(wrong), None, "{wrong}");
        }
        assert!(SATELLITES.iter().any(|s| s.name == NAME));
    }
}
