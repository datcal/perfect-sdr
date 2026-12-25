// SPDX-License-Identifier: MPL-2.0

//! The correction of radios whose clock runs a little too fast or too slow, on the page Radios of the settings.
//!
//! It is typed in, or found with a signal whose frequency is known.

use gpui::{Context, Div, div, prelude::*, px, rgb};
use perfect_sdr_engine::{Connection, MAX_CORRECTION};

use crate::dialogs::Deed;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;

pub const KNOWN: &str = "Known frequency, MHz";
pub const CALIBRATE: &str = "Calibrate";
/// A signal has to stand out this many dB to be measured.
const CLEAR: f32 = 10.0;

/// The correction with which a signal that seems to be at `seen` is at `known`.
fn corrected(before: f64, center: f64, seen: f64, known: f64) -> f64 {
    // The clock turns what the radio was told into the center that was really received.
    let received = known - (seen - center);
    ((1.0 + before / 1e6) * received / center - 1.0) * 1e6
}

impl Radio {
    /// Whether it has a clock that can be wrong.
    pub fn is_real(&self) -> bool {
        !self.is_sample() && !self.is_recording()
    }
}

impl Station {
    /// In ppm; 0 for sample radios.
    pub fn correction(&self, device: usize) -> f64 {
        self.config.radios.get(device).map_or(0.0, |r| r.ppm)
    }

    pub fn set_correction(&mut self, device: usize, ppm: f64) {
        if let Some(radio) = self.config.radios.get_mut(device) {
            let ppm = ppm.clamp(-MAX_CORRECTION, MAX_CORRECTION);
            // Without the sum, -0.04 would become "-0".
            radio.ppm = (ppm * 10.0).round() / 10.0 + 0.0;
            self.unsaved = true;
            self.sync();
        }
    }

    /// Measures the signal the selected receiver is on, which is really at `known`.
    pub fn calibrate(&mut self, known: f64) -> Result<f64, String> {
        let rx = self.receiver().ok_or("There is no receiver")?;
        let (device, at) = (rx.device, rx.received());
        let reach = (rx.width * 500.0).max(3e3);
        let radio = self.radio(device).ok_or("The radio is not connected")?;
        let Source::Live { status, .. } = &radio.source else {
            return Err("A sample radio needs no correction".into());
        };
        if !radio.is_real() {
            return Err("A recording cannot be corrected".into());
        }
        if status.connection != Connection::Connected || radio.searching {
            return Err("The radio does not receive this frequency at the moment".into());
        }
        let scope = radio.scope.borrow();
        if scope.past().is_some() {
            return Err("Go back to the present first".into());
        }
        let center = status.settings.center;
        let found = scope.middle(at - reach, at + reach);
        let seen = found
            .filter(|(_, above)| *above >= CLEAR)
            .ok_or("There is no clear signal at this frequency. Tune to it first")?
            .0;
        let ppm = corrected(self.correction(device), center, seen, known);
        if !(-MAX_CORRECTION..=MAX_CORRECTION).contains(&ppm) {
            return Err(format!(
                "The signal is at {} MHz, too far from {} MHz to be the same",
                mhz(seen),
                mhz(known)
            ));
        }
        drop(scope);
        self.set_correction(device, ppm);
        self.tune(known);
        Ok(self.correction(device))
    }

    fn calibrate_typed(&mut self) {
        let typed = self.text(KNOWN).trim().replace(',', ".").parse::<f64>();
        let text = match typed.ok().filter(|f| *f > 0.0) {
            None => "Type the frequency of the signal in MHz first".to_string(),
            Some(known) => match self.calibrate(known * 1e6) {
                Ok(ppm) => format!("Corrected by {ppm:+.1} ppm"),
                Err(problem) => problem,
            },
        };
        self.notice = Some((text, self.ticks));
    }

    pub fn calibrate_words(&self) -> String {
        match (self.receiver(), self.current()) {
            (Some(rx), Some(radio)) if radio.is_real() => {
                format!("{}, {} MHz", radio.name(), mhz(rx.received()))
            }
            _ => "Select a receiver of a real radio".into(),
        }
    }

    pub fn calibrate_deed(&self) -> Option<Deed> {
        let real = self.current().is_some_and(Radio::is_real);
        real.then_some((CALIBRATE, Self::calibrate_typed as _))
    }

    /// A line for each real radio.
    pub fn corrections(&self, cx: &mut Context<Self>) -> Div {
        let real = self.radios.iter().filter(|r| r.is_real());
        let lines: Vec<_> = real
            .map(|radio| {
                let device = radio.device;
                let now = self.correction(device);
                let step =
                    |id: &'static str, label: &'static str, by: f64, cx: &mut Context<Self>| {
                        button((id, device), label, false)
                            .on_click(Self::act(cx, move |s| s.set_correction(device, now + by)))
                    };
                row()
                    .gap(px(5.0))
                    .child(div().flex_1().min_w_0().truncate().child(radio.name()))
                    .child(step("much less", "-1", -1.0, cx))
                    .child(step("less", "-0.1", -0.1, cx))
                    .child(
                        row()
                            .w(px(66.0))
                            .flex_none()
                            .justify_center()
                            .child(format!("{now:.1} ppm")),
                    )
                    .child(step("more", "+0.1", 0.1, cx))
                    .child(step("much more", "+1", 1.0, cx))
                    .child(step("none", "0", -now, cx))
            })
            .collect();
        let none = lines.is_empty();
        column()
            .w_full()
            .max_w(px(420.0))
            .py(px(4.0))
            .gap(px(4.0))
            .children(lines)
            .when(none, |d| {
                d.when(!tablet(), |d| d.items_end())
                    .text_color(rgb(hue().text_soft))
                    .child("Connect a real radio first")
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_clock_of_the_radio() {
        // The clock is 30 ppm too fast, 10 of them are corrected already.
        let (clock, before) = (30.0, 10.0);
        let (center, known) = (144.9e6, 145.5e6);
        let received = center * (1.0 + clock / 1e6) / (1.0 + before / 1e6);
        let seen = known - received + center;
        assert!(seen < known);
        let ppm = corrected(before, center, seen, known);
        assert!((ppm - clock).abs() < 1e-6, "{ppm}");
        // What is right already stays.
        assert!((corrected(clock, center, known, known) - clock).abs() < 1e-6);
    }
}
