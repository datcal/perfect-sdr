// SPDX-License-Identifier: MPL-2.0

//! How a receiver was before the app tuned it by itself: for a satellite that rises, a pass or a time to record, a scan.
//!
//! When that is over it goes back, unless somebody has tuned it away meanwhile. The settings file says all the time how
//! it was before, so that closing the app in between loses nothing.

use crate::orbit::SATELLITES;
use crate::qo100::Before;
use crate::station::{Mode, Receiver, Station};

#[derive(Clone, Debug, PartialEq)]
pub struct Stay {
    /// Id of the receiver.
    pub receiver: u64,
    pub frequency: f64,
    pub mode: Mode,
    /// In kHz.
    pub width: f64,
    /// Width of the part of the band that was shown, in Hz.
    span: f64,
    /// If it was on QO-100, how it was before that.
    pub before: Option<Before>,
}

impl Stay {
    /// How this receiver is now, while so much of the band is shown.
    pub fn of(rx: &Receiver, span: f64) -> Self {
        Self {
            receiver: rx.id,
            frequency: rx.frequency,
            mode: rx.mode,
            width: rx.width,
            span,
            before: rx.before,
        }
    }

    pub fn is_as(&self, rx: &Receiver) -> bool {
        (self.frequency, self.mode, self.width) == (rx.frequency, rx.mode, rx.width)
    }
}

/// Whether a receiver is still where the app has tuned it for this satellite.
pub fn is_at_satellite(satellite: usize, rx: &Receiver) -> bool {
    SATELLITES[satellite]
        .channel_at(rx.frequency / 1e6)
        .is_some()
}

/// Whether a recording that the app began by itself is over for good. If only its radio has stopped, the rest is recorded
/// when that is back.
pub fn is_over(now: f64, end: f64, radio_runs: bool) -> bool {
    now >= end || radio_runs
}

impl Station {
    /// How the selected receiver is now.
    pub fn stay(&self) -> Option<Stay> {
        let rx = self.receiver()?;
        // What a scan is listening to is not a place to come back to.
        if let Some(before) = self.scan.borrowed(rx) {
            return Some(before.clone());
        }
        Some(Stay::of(rx, self.radio(rx.device)?.span))
    }

    /// Puts a receiver back, also if another one is selected by now.
    pub fn return_receiver(&mut self, stay: &Stay) {
        let Some(rx) = self.receivers.iter().find(|r| r.id == stay.receiver) else {
            return;
        };
        if stay.is_as(rx) {
            return;
        }
        let device = rx.device;
        if self.is_audible(rx) {
            // What was said before stays readable.
            let notice = self.notice.take();
            self.with_receiver(stay.receiver, |s| s.tune(stay.frequency));
            let refused = std::mem::replace(&mut self.notice, notice);
            let there = |r: &Receiver| r.id == stay.receiver && r.frequency == stay.frequency;
            if !self.receivers.iter().any(there) {
                self.notice = refused;
                return;
            }
        }
        if let Some(rx) = self.receivers.iter_mut().find(|r| r.id == stay.receiver) {
            (rx.frequency, rx.mode, rx.width) = (stay.frequency, stay.mode, stay.width);
            rx.before = stay.before;
        }
        if stay.before.is_some()
            && let Some(radio) = self.radio_mut(device)
        {
            radio.span = stay.span.min(radio.rate());
            radio.fit();
        }
        self.unsaved = true;
        self.sync();
    }

    /// How this receiver was, while the app has it somewhere else.
    pub fn borrowed(&self, rx: &Receiver) -> Option<&Stay> {
        let went = self
            .went_to
            .as_ref()
            .filter(|(satellite, _)| is_at_satellite(*satellite, rx))
            .map(|w| &w.1);
        let jobs = [
            went,
            self.watch.borrowed(rx),
            self.schedule_borrowed(rx),
            self.scan.borrowed(rx),
        ];
        jobs.into_iter().flatten().find(|s| s.receiver == rx.id)
    }

    /// Tunes to the followed satellite because it rises.
    pub fn go_to_satellite(&mut self) {
        let before = self.stay();
        self.tune_to_satellite();
        if let (Some(before), Some(rx)) = (before, self.receiver())
            && before.receiver == rx.id
            && !before.is_as(rx)
        {
            self.went_to = Some((self.tracked, before));
        }
    }

    /// After the satellite has set, or when another one is chosen.
    pub fn come_from_satellite(&mut self) {
        let Some((satellite, stay)) = self.went_to.take() else {
            return;
        };
        let rx = self.receivers.iter().find(|r| r.id == stay.receiver);
        if rx.is_some_and(|r| is_at_satellite(satellite, r)) {
            self.return_receiver(&stay);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_every_change() {
        let mut rx = Receiver::new(0, 99.7e6, Mode::Wfm, 50.0);
        rx.width = 150.0;
        let stay = Stay::of(&rx, 2.4e6);
        assert!(stay.is_as(&rx));
        // A recording on the same frequency brings only the usual filter.
        rx.width = Mode::Wfm.width();
        assert!(!stay.is_as(&rx));
    }

    #[test]
    fn a_radio_that_comes_back_records_the_rest() {
        assert!(!is_over(100.0, 200.0, false));
        // Somebody has stopped the recording, or its time is over.
        assert!(is_over(100.0, 200.0, true));
        assert!(is_over(200.0, 200.0, false));
    }

    #[test]
    fn knows_who_has_tuned_away() {
        let iss = SATELLITES.iter().position(|s| s.name == "ISS").unwrap();
        let at = |hz| is_at_satellite(iss, &Receiver::new(0, hz, Mode::Nfm, 50.0));
        assert!(at(145.8e6));
        assert!(!at(99.7e6));
    }
}
