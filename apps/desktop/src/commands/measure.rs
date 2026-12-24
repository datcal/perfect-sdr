// SPDX-License-Identifier: MPL-2.0

//! Measuring and identifying signals for other programs.

use perfect_sdr_engine::Progress;
use serde_json::{Value, json};

use super::{Given, Tool, tenth, tool};
use crate::measure::{facts, fit_text};
use crate::scope::Area;
use crate::station::Station;

pub const TOOL: Tool = tool(
    "measure",
    false,
    "Marks a part of the band with a box, as the mouse does while Measure is on, and measures in it: width of the signal, \
     strongest level, distance to the noise. With identify=true it also finds out what kind of signal is received there \
     now, such as narrow FM, Morse code or data with its speed. That takes about 3 seconds, up to 20 if nothing is sent: \
     call it again without arguments for the answer. The kind is a guess, and nothing is decoded. Needs a real radio.",
    &[
        (
            "radio",
            "string",
            "Its id from state. Default: the radio of the selected receiver",
        ),
        ("low_hz", "number", "Lower edge of the box"),
        ("high_hz", "number", "Upper edge of the box"),
        (
            "at_hz",
            "number",
            "Instead of the edges: finds the signal at this frequency and draws the box around it",
        ),
        (
            "from_s",
            "number",
            "Measures the past in the waterfall: how many seconds ago it began. Default: the present",
        ),
        ("to_s", "number", "How many seconds ago it ended, 0 is now"),
        ("identify", "boolean", "Find out what kind of signal it is"),
        (
            "listen",
            "boolean",
            "Tune to the signal that was identified, with the mode for it",
        ),
        ("clear", "boolean", "Take the box away"),
    ],
);

impl Station {
    pub(super) fn measure_command(&mut self, given: &Given) -> Result<Value, String> {
        if given.truth("clear")? == Some(true) {
            self.clear_box();
        }
        let (low, high) = (given.number("low_hz")?, given.number("high_hz")?);
        let edges = match (low, high, given.number("at_hz")?) {
            (Some(low), Some(high), None) if low < high => Some((low, high)),
            (None, None, Some(hz)) => {
                let device = self.connected(given.text("radio")?)?;
                let radio = self.radio(device).ok_or("The radio is gone")?;
                let found = radio.scope.borrow().signal_at(hz, 1_000.0);
                Some(found.ok_or("There is no signal at this frequency")?)
            }
            (None, None, None) => None,
            _ => return Err("measure needs low_hz below high_hz, or only at_hz".into()),
        };
        let times = (given.number("from_s")?, given.number("to_s")?);
        if let Some((low, high)) = edges {
            let device = self.connected(given.text("radio")?)?;
            let radio = self.radio(device).ok_or("The radio is gone")?;
            let rows = match times {
                (None, None) => None,
                (Some(from), to) => Some(
                    radio
                        .scope
                        .borrow()
                        .rows_between(from as f32, to.unwrap_or(0.0) as f32)
                        .ok_or("from_s must be longer ago than to_s, and still in the waterfall")?,
                ),
                (None, Some(_)) => return Err("to_s needs from_s".into()),
            };
            let area = Area {
                low,
                high,
                rows,
                levels: None,
            };
            if radio.scope.borrow().measure(&area).is_none() {
                return Err("The radio does not receive this part of the band".into());
            }
            self.mark(device, area);
        } else if times != (None, None) {
            return Err("from_s and to_s need the edges of the box".into());
        }
        if given.truth("identify")? == Some(true) {
            self.identify();
        }
        if given.truth("listen")? == Some(true) {
            self.listen_to_found();
        }
        Ok(self.measure_state())
    }

    fn measure_state(&self) -> Value {
        let Some((device, area)) = self.measuring.marked else {
            return json!({"box": null, "notice": self.notice.as_ref().map(|n| &n.0)});
        };
        let scope = self.radio(device).map(|r| r.scope.borrow());
        let measures = scope.as_ref().and_then(|s| s.measure(&area));
        let measured = measures.map(|m| {
            json!({
                "strongest_db": tenth(m.peak),
                "strongest_hz": m.peak_at.round(),
                "noise_db": tenth(m.noise),
                "signal_width_hz": m.signal.map(|s| s.0.round()),
                "signal_middle_hz": m.signal.map(|s| s.1.round()),
            })
        });
        let duration = scope.as_ref().and_then(|s| s.duration(&area));
        json!({
            "radio": device,
            "box": {
                "low_hz": area.low.round(),
                "high_hz": area.high.round(),
                "duration_s": duration.map(|d| (d.as_secs_f64() * 100.0).round() / 100.0),
            },
            "measured": measured,
            "identified": self.answer().map(|a| identified(&a)),
            "notice": self.notice.as_ref().map(|n| &n.0),
        })
    }
}

fn identified(progress: &Progress) -> Value {
    let found = match progress {
        Progress::Listening(_) => return json!({"state": "listening, ask again in 3 seconds"}),
        Progress::Nothing => return json!({"state": "no signal came"}),
        Progress::Interrupted => return json!({"state": "the radio does not receive this now"}),
        Progress::Found(found) => found,
    };
    let guesses: Vec<Value> = found
        .finding
        .guesses
        .iter()
        .map(|g| json!({"kind": g.kind.label(), "fit": (g.fit as f64 * 100.0).round() / 100.0, "in_words": fit_text(g.fit)}))
        .collect();
    json!({
        "state": "done",
        "guesses": guesses,
        "facts": facts(&found.finding),
        "middle_hz": found.frequency.round(),
        "tune_to_hz": found.carrier.round(),
        "mode": found.finding.mode().map(|m| m.label()),
        "width_hz": found.finding.width.round(),
        "signal_to_noise_db": tenth(found.finding.snr_db),
        "changes_per_second": found.finding.symbol_rate,
    })
}
