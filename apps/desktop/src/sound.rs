// SPDX-License-Identifier: MPL-2.0

//! Where the sound of all radios is played and what is done to it, on the page Audio of the settings.
//!
//! The chosen speaker is kept by its id. Its name is kept too, to say which one is missing while it is unplugged.

use std::time::Duration;

use gpui::{Context, Div, div, prelude::*, px};
use perfect_sdr_engine::{AudioOutput, Delay, OutputState, Sound, SoundDevice, Wish};
use serde_json::{Value, json};

use crate::station::*;
use crate::theme::*;
use crate::transmit;

pub const SPEAKER: &str = "Speaker";
pub const SPEAKER_NAME: &str = "Speaker name";
pub const MICROPHONE: &str = "Microphone";
pub const MICROPHONE_NAME: &str = "Microphone name";
pub const MAIN: &str = "Main volume";
pub const LOW_CUT: &str = "Low cut";
pub const HIGH_CUT: &str = "High cut";
pub const MONO: &str = "Same in both ears";
pub const SWAPPED: &str = "Swap left and right";
const DEFAULT: &str = "System default";

/// What the output was asked for last, and how it stands.
#[derive(Default)]
pub struct Output {
    wish: Wish,
    sound: Sound,
    pub state: OutputState,
}

/// The field with the name that belongs to the field with the id.
fn name_of(kind: &str) -> &'static str {
    match kind {
        MICROPHONE => MICROPHONE_NAME,
        _ => SPEAKER_NAME,
    }
}

/// `300 Hz` or `3 kHz` in Hz.
fn hertz(text: &str) -> Option<f32> {
    let (number, unit) = text.split_once(' ')?;
    let factor = if unit == "kHz" { 1000.0 } else { 1.0 };
    Some(number.parse::<f32>().ok()? * factor)
}

impl Station {
    fn wish(&self) -> Wish {
        Wish {
            speaker: Some(self.text(SPEAKER).to_string()).filter(|id| !id.is_empty()),
            delay: match self.option("Delay") {
                "Low" => Delay::Low,
                "Safe" => Delay::Safe,
                _ => Delay::Normal,
            },
        }
    }

    fn sound(&self) -> Sound {
        Sound {
            // So that the microphone does not hear the radio.
            volume: self.value(Slider::Main) / 100.0
                * match self.is_speaking() && self.is_on(transmit::LOWER) {
                    true => 0.1,
                    false => 1.0,
                },
            low_cut: hertz(self.option(LOW_CUT)),
            high_cut: hertz(self.option(HIGH_CUT)),
            mono: self.is_on(MONO),
            swapped: self.is_on(SWAPPED),
        }
    }

    /// Opens the speaker once the settings are known.
    pub fn start_sound(&mut self) {
        // Up to version 0.11 there were two words to choose from that meant nothing.
        for kind in [SPEAKER, MICROPHONE] {
            if !self.text(kind).contains(':') {
                self.texts.insert(kind, String::new());
                self.texts.insert(name_of(kind), String::new());
            }
        }
        (self.output.wish, self.output.sound) = (self.wish(), self.sound());
        self.audio = Some(AudioOutput::start(
            self.output.wish.clone(),
            self.output.sound,
        ));
    }

    /// Hands over what was changed, by whichever way, and tells when a speaker comes or goes.
    pub fn follow_sound(&mut self) {
        let (wish, sound) = (self.wish(), self.sound());
        let Some(audio) = &self.audio else { return };
        audio.aim(self.aim_level());
        if sound != self.output.sound {
            audio.set_sound(sound);
        }
        if wish != self.output.wish {
            audio.play_on(wish.clone());
        }
        if self.opened() == Some(Dialog::Settings) && self.ticks.is_multiple_of(80) {
            audio.look();
        }
        let state = audio.state();
        let problem = state.problem.as_ref().map(|p| format!("No sound: {p}"));
        let was_missing = self.output.state.missing;
        if state.missing != was_missing && wish.speaker.is_some() {
            let name = self.text(SPEAKER_NAME);
            let text = match state.missing {
                true => format!("{name} does not play, so the sound is on the system default"),
                false => format!("The sound is on {name} again"),
            };
            self.notice = Some((text, self.ticks));
        }
        if let Some(problem) = problem
            .as_ref()
            .filter(|p| self.audio_error.as_ref() != Some(p))
        {
            log::error!(target: "audio", "{problem}");
        }
        self.audio_error = problem;
        self.output = Output { wish, sound, state };
    }

    fn devices(&self, kind: &str) -> &[SoundDevice] {
        match kind {
            MICROPHONE => &self.output.state.microphones,
            _ => &self.output.state.speakers,
        }
    }

    /// Ids and names of what there is to choose, the system default without an id. A chosen one stays in the list while it
    /// is unplugged.
    pub fn device_choices(&self, kind: &'static str) -> Vec<(String, String)> {
        let chosen = self.text(kind);
        let mut all = vec![(String::new(), DEFAULT.to_string())];
        let there = self.devices(kind).iter();
        all.extend(there.map(|d| (d.id.clone(), d.name.clone())));
        if all.iter().all(|d| d.0 != chosen) {
            let name = format!("{} (not there)", self.text(name_of(kind)));
            all.push((chosen.to_string(), name));
        }
        all
    }

    /// The chosen microphone, in words.
    pub fn microphone_name(&self) -> String {
        match self.text(MICROPHONE_NAME) {
            "" => DEFAULT.into(),
            name => name.into(),
        }
    }

    pub fn choose_device(&mut self, kind: &'static str, id: String) {
        let device = self.devices(kind).iter().find(|d| d.id == id);
        if let Some(name) = device.map(|d| d.name.clone()) {
            self.texts.insert(name_of(kind), name);
        } else if id.is_empty() {
            self.texts.insert(name_of(kind), String::new());
        }
        self.texts.insert(kind, id);
        self.unsaved = true;
    }

    /// For other programs, which see the names.
    pub fn choose_by_name(&mut self, kind: &'static str, wanted: &str) -> Result<(), String> {
        let all = self.device_choices(kind);
        let same = |d: &&(String, String)| d.1.eq_ignore_ascii_case(wanted) || d.0 == wanted;
        match all.iter().find(same) {
            Some((id, _)) => {
                self.choose_device(kind, id.clone());
                Ok(())
            }
            None => {
                let names: Vec<&str> = all.iter().map(|d| d.1.as_str()).collect();
                Err(format!(
                    "There is no {kind} \"{wanted}\". Possible: {}",
                    names.join(", ")
                ))
            }
        }
    }

    pub fn test_sound(&mut self) {
        let problem = match &self.audio {
            _ if self.silent => Some("The app was started without sound (--mute)".to_string()),
            _ if self.audio_error.is_some() => self.audio_error.clone(),
            Some(audio) => {
                audio.test();
                None
            }
            None => None,
        };
        if let Some(problem) = problem {
            self.notice = Some((problem, self.ticks));
        }
    }

    /// Where the sound goes, in words.
    pub fn output_words(&self) -> String {
        let state = &self.output.state;
        if let Some(problem) = &self.audio_error {
            return problem.clone();
        }
        let place = state.playing.as_deref().unwrap_or(DEFAULT);
        let channels = match state.channels {
            1 => "mono".to_string(),
            2 => "stereo".to_string(),
            n => format!("{n} channels"),
        };
        format!("{place}, {} kHz, {channels}", state.rate as f32 / 1000.0)
    }

    pub fn gap_words(&self) -> String {
        let reserve: Duration = self.output.wish.delay.reserve();
        format!(
            "{}, with {} ms in reserve",
            self.output.state.gaps,
            reserve.as_millis()
        )
    }

    pub fn sound_state(&self) -> Value {
        let state = &self.output.state;
        let names = |devices: &[SoundDevice]| -> Vec<String> {
            devices.iter().map(|d| d.name.clone()).collect()
        };
        json!({
            "speaker": state.playing.as_deref().unwrap_or(DEFAULT),
            "chosen_is_missing": state.missing,
            "rate": state.rate,
            "channels": state.channels,
            "reserve_ms": self.output.wish.delay.reserve().as_millis() as u64,
            "gaps": state.gaps,
            "speakers": names(&state.speakers),
            "microphones": names(&state.microphones),
        })
    }

    /// One line for each speaker or microphone, because their names are long.
    pub fn device_list(&self, kind: &'static str, cx: &mut Context<Self>) -> Div {
        let chosen = self.text(kind).to_string();
        let lines = self.device_choices(kind).into_iter().enumerate();
        let lines: Vec<_> = lines
            .map(|(i, (id, name))| {
                button((kind, i), "", id == chosen)
                    .w_full()
                    .justify_start()
                    .child(div().min_w_0().truncate().child(name))
                    .on_click(Self::act(cx, move |s| s.choose_device(kind, id.clone())))
            })
            .collect();
        column()
            .w(px(either(390.0, 380.0)))
            .py(px(4.0))
            .gap(px(3.0))
            .children(lines)
    }

    /// Two bars from -60 dB to full scale.
    pub fn output_meter(&self) -> Div {
        let bars = self.output.state.peaks.map(|peak| {
            let level = (20.0 * peak.max(1e-6).log10() + 60.0) / 60.0;
            let color = if peak > 1.0 {
                hue().transmit
            } else {
                hue().slider
            };
            self.meter(level, level.clamp(0.0, 1.0), color, 6.0)
        });
        column().w(px(300.0)).gap(px(3.0)).children(bars)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cut_is_a_frequency() {
        for (name, highest) in [(LOW_CUT, 300.0), (HIGH_CUT, 8000.0)] {
            let all = Station::entries(name);
            assert_eq!(all[0], "Off");
            assert_eq!(hertz(all[0]), None);
            let cuts: Vec<f32> = all[1..].iter().map(|e| hertz(e).unwrap()).collect();
            assert!(cuts.is_sorted());
            assert_eq!(cuts.last(), Some(&highest));
        }
    }
}
