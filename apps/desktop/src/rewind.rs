// SPDX-License-Identifier: MPL-2.0

//! The past of a radio: scrolling back in the waterfall and listening from there, and recordings that begin earlier.
//!
//! The engine keeps the raw signal and plays it. The waterfall shows its rows from the moment that is heard.

use std::time::{Duration, Instant};

use gpui::{Div, Pixels, Point, prelude::*, px, rgb};
use perfect_sdr_engine::Engine;
use serde_json::{Value, json};

use crate::station::*;
use crate::theme::*;

/// How long the past is kept, and by how much recordings begin earlier.
pub const KEEP: &str = "Keep for rewinding";
pub const LEAD: &str = "Begin recordings earlier";
pub const KEEP_CHOICES: &[&str] = &["Off", "30 s", "1 min", "2 min"];
pub const LEAD_CHOICES: &[&str] = &["Off", "3 s", "5 s", "10 s"];

/// How far the buttons and arrow keys go, and one notch of the wheel, in seconds.
const JUMP: f64 = 10.0;
const NOTCH: f64 = 2.0;

/// Closer to the present than this is the present, in seconds.
const NOW: f64 = 0.5;

fn length(choice: &str) -> Duration {
    let (number, unit) = choice.split_once(' ').unwrap_or(("0", ""));
    let seconds = if unit == "min" { 60 } else { 1 };
    Duration::from_secs(number.parse::<u64>().unwrap_or(0) * seconds)
}

impl Radio {
    /// What the engine has kept, and what is heard if it is not the present.
    fn kept(&self) -> Option<(Instant, Instant)> {
        match &self.source {
            Source::Live { status, .. } => status.kept,
            Source::Sample { .. } => None,
        }
    }

    fn heard(&self) -> Option<Instant> {
        match &self.source {
            Source::Live { status, .. } => status.past,
            Source::Sample { .. } => None,
        }
    }

    /// The newest moment there is: now, unless the radio is stopped.
    fn newest(&self) -> Instant {
        let kept = self.kept().filter(|_| !self.running);
        kept.map_or_else(Instant::now, |k| k.1)
    }

    /// How many seconds ago what is heard was received; `None` in the present.
    pub fn seconds_ago(&self) -> Option<f64> {
        // While the waterfall is being dragged it is ahead of the sound.
        let shown = self.scope.borrow().past();
        shown.map(|t| self.newest().saturating_duration_since(t).as_secs_f64())
    }
}

impl Station {
    pub fn send_history(&self, engine: &Engine) {
        engine.set_history(length(self.option(KEEP)), length(self.option(LEAD)));
    }

    /// Keeps the waterfalls where the sound is.
    pub fn follow_past(&mut self) {
        let dragged = self.dragged_time();
        let keep = length(self.option(KEEP));
        if keep.is_zero() && !self.is_live() {
            self.go_live();
        }
        for radio in &self.radios {
            let mut scope = radio.scope.borrow_mut();
            scope.keep(keep);
            if dragged != Some(radio.device) {
                scope.follow_past(radio.heard());
            }
        }
    }

    /// Listens to what this radio received at a moment; `None` or one that is hardly over is the present.
    pub fn rewind(&mut self, device: usize, time: Option<Instant>) {
        let shown = self.scroll_to(device, time);
        if shown.is_some() {
            self.leave_scan_for(device, "because its radio plays the past");
        }
        let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source) else {
            return;
        };
        engine.rewind(shown);
    }

    /// Only moves the waterfall, and returns where it is now.
    fn scroll_to(&mut self, device: usize, time: Option<Instant>) -> Option<Instant> {
        let off = self.option(KEEP) == "Off";
        let radio = self.radio(device)?;
        let time = time.filter(|t| (radio.newest() - *t).as_secs_f64() > NOW);
        let problem = match radio.kept() {
            _ if time.is_none() => None,
            _ if radio.is_sample() => Some("Sample radios have no past to listen to".into()),
            _ if off => Some(format!("Switched off: Settings, Recording, {KEEP}")),
            None => Some("Nothing has been received yet".into()),
            Some(_) => None,
        };
        if let Some(problem) = problem {
            self.notice = Some((problem, self.ticks));
            return None;
        }
        let oldest = radio.kept().map(|k| k.0);
        let time = time.map(|t| oldest.map_or(t, |o| t.max(o)));
        radio.scope.borrow_mut().show_past(time);
        time
    }

    /// Goes back by so many seconds from what is heard, or ahead if they are negative.
    pub fn rewind_by(&mut self, device: usize, seconds: f64) {
        let Some(radio) = self.radio(device) else {
            return;
        };
        let from = radio.scope.borrow().past().unwrap_or(radio.newest());
        let step = Duration::from_secs_f64(seconds.abs());
        let time = if seconds > 0.0 {
            from.checked_sub(step)
        } else {
            Some(from + step).filter(|t| *t < radio.newest())
        };
        self.rewind(device, time);
    }

    /// The same for the radio of the selected receiver.
    pub fn jump_back(&mut self) {
        if let Some(device) = self.current().map(|r| r.device) {
            self.rewind_by(device, JUMP);
        }
    }

    pub fn jump_ahead(&mut self) {
        if let Some(device) = self.current().map(|r| r.device) {
            self.rewind_by(device, -JUMP);
        }
    }

    pub fn go_live(&mut self) {
        let devices: Vec<usize> = self.radios.iter().map(|r| r.device).collect();
        devices.into_iter().for_each(|d| self.rewind(d, None));
    }

    pub fn is_live(&self) -> bool {
        self.radios
            .iter()
            .all(|r| r.scope.borrow().past().is_none())
    }

    /// Whether the wheel goes through the time here, and not through the frequencies.
    pub fn wheel_rewinds(&self, device: usize, position: Point<Pixels>, shift: bool) -> bool {
        self.radio(device).is_some_and(|r| {
            let scope = r.scope.borrow();
            scope.on_time_scale(position) || (shift && scope.time_at(position).is_some())
        })
    }

    /// Down is further into the past, as in any list.
    pub fn wheel(&mut self, device: usize, steps: f64) {
        self.rewind_by(device, -steps * NOTCH);
    }

    /// Moves the waterfall with the mouse, which has moved so far down since it was at `from`.
    pub fn drag_time(&mut self, device: usize, from: Instant, moved: Pixels) {
        let Some(row) = self.radio(device).map(|r| r.scope.borrow().row_time()) else {
            return;
        };
        let way = row.mul_f32(f32::from(moved).abs());
        let time = if moved < px(0.0) {
            from.checked_sub(way)
        } else {
            Some(from + way)
        };
        let now = Instant::now();
        self.scroll_to(device, time.map(|t| t.min(now)));
    }

    /// What is at the top of the waterfall of this radio.
    pub fn shown_time(&self, device: usize) -> Option<Instant> {
        let radio = self.radio(device)?;
        let past = radio.scope.borrow().past();
        Some(past.unwrap_or(radio.newest()))
    }

    /// Listens to what was at this place of the waterfall.
    pub fn listen_from(&mut self, device: usize, frequency: f64, time: Instant) {
        self.tune_radio(device, frequency);
        // From a little before the row, or the first syllable would be missing.
        self.rewind(device, time.checked_sub(Duration::from_secs(1)));
    }

    /// Stands in the head of a radio whose past is heard, and leads back.
    pub fn past_label(&self, radio: &Radio, cx: &mut gpui::Context<Self>) -> Option<Div> {
        let device = radio.device;
        let seconds = radio.seconds_ago()?;
        Some(
            row()
                .flex_none()
                .gap(px(6.0))
                .child(div_text(format!("{seconds:.0} s ago")).text_color(rgb(hue().text_strong)))
                .child(
                    button("live", "Back to live", true)
                        .h(px(tap(20.0)))
                        .on_click(Self::act(cx, move |s| s.rewind(device, None))),
                )
                .children(self.info("Live", cx)),
        )
    }

    /// For other programs: goes there and tells where it is.
    pub fn rewind_state(&self, device: usize) -> Value {
        let radio = self.radio(device);
        let kept = radio.and_then(|r| Some((r.newest(), r.kept()?.0)));
        let whole = |s: f64| (s * 10.0).round() / 10.0;
        json!({
            "radio": device,
            "heard_seconds_ago": whole(radio.and_then(Radio::seconds_ago).unwrap_or(0.0)),
            "kept_seconds": kept.map_or(0.0, |(now, oldest)| {
                whole(now.saturating_duration_since(oldest).as_secs_f64())
            }),
            "message": self.notice.as_ref().map(|n| n.0.as_str()),
        })
    }

    pub fn rewind_to_seconds(&mut self, device: usize, seconds: f64) -> Result<Value, String> {
        if !(0.0..=3600.0).contains(&seconds) {
            return Err("seconds_ago must be 0 to 3600".into());
        }
        let newest = self.radio(device).ok_or("The radio is gone")?.newest();
        let time = newest.checked_sub(Duration::from_secs_f64(seconds));
        self.rewind(device, time);
        if seconds > NOW && self.is_live() {
            let reason = self.notice.as_ref().map(|n| n.0.clone());
            return Err(reason.unwrap_or("There is no past to listen to".into()));
        }
        Ok(self.rewind_state(device))
    }
}

fn div_text(text: String) -> Div {
    gpui::div().whitespace_nowrap().child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_lengths() {
        let lengths =
            |all: &[&str]| -> Vec<u64> { all.iter().map(|c| length(c).as_secs()).collect() };
        assert_eq!(lengths(KEEP_CHOICES), [0, 30, 60, 120]);
        assert_eq!(lengths(LEAD_CHOICES), [0, 3, 5, 10]);
    }
}
