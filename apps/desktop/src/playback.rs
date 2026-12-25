// SPDX-License-Identifier: MPL-2.0

//! Plays recordings. A recording of sound goes to the speakers; one of a band becomes a radio of its own, whose receiver can
//! be tuned inside the band.
//!
//! Meanwhile the other receivers are muted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::SystemTime;

use gpui::{Context, Div, div, prelude::*, px, rgb};
use perfect_sdr_engine::{
    AudioReceiver, SAMPLE_FREQUENCY, SAMPLE_NAME, Tape, band_in, file_address, has_two_channels,
    play, sample_recording, seconds_of,
};
use serde_json::{Value, json};

use crate::config::Remembered;
use crate::records::FileWish;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;

pub const REPEAT: &str = "Repeat";
const PREPARING: &str = "Preparing sample signals\u{2026}";
/// How far the buttons go, in seconds.
const JUMP: f64 = 10.0;
/// More are not listed; the newest come first.
const LISTED: usize = 200;

/// A recording in the folder.
#[derive(Clone)]
pub struct Found {
    pub path: PathBuf,
    pub changed: SystemTime,
    pub size: u64,
    /// Center in Hz if it is the recording of a band.
    pub center: Option<f64>,
    /// `None` if it cannot be played.
    pub seconds: Option<f64>,
}

/// What is being played, and what there is to play.
#[derive(Default)]
pub struct Player {
    /// The controls of a recording of sound.
    sound: Option<Tape>,
    /// The recording that is played.
    pub path: Option<PathBuf>,
    /// The same as the address of a radio, if it is the recording of a band.
    pub address: String,
    /// Frequency, mode and volume it starts with.
    pub start: Remembered,
    /// Receivers that are muted until it ends.
    silenced: Vec<u64>,
    /// What the screens had chosen and how the radios were laid out before it came.
    came_to: Option<(HashMap<Screen, u64>, Layout)>,
    /// Its sound if there is no output. Without somebody who has it, the player would end.
    unheard: Option<AudioReceiver>,
    pub found: Vec<Found>,
    /// The sample recording, while it is being made.
    sample: Option<Receiver<Result<PathBuf, String>>>,
}

impl Player {
    pub fn has_silenced(&self, receiver: u64) -> bool {
        self.silenced.contains(&receiver)
    }
}

/// `3:07`, or `1:03:07` from an hour on.
pub fn time_text(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

pub fn size_text(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} kB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// What the name of a recording says.
pub struct Named {
    /// As 2026-12-24 and 04:05, both in UTC.
    pub day: String,
    pub time: String,
    pub hz: f64,
    /// The mode, or nothing for the recording of a band.
    pub mode: Option<String>,
}

/// Reads a name such as `20261224_040506Z_145800000Hz_NFM`.
pub fn named(name: &str) -> Option<Named> {
    let mut parts = name.splitn(4, '_');
    let (day, time, rest) = (parts.next()?, parts.next()?, parts.next()?);
    let time = time.strip_suffix('Z')?;
    let digits = |t: &str, n: usize| t.len() == n && t.bytes().all(|b| b.is_ascii_digit());
    if !digits(day, 8) || !digits(time, 6) {
        return None;
    }
    let hz: f64 = rest.strip_suffix("Hz")?.parse().ok()?;
    let kind = parts.next()?;
    Some(Named {
        day: format!("{}-{}-{}", &day[..4], &day[4..6], &day[6..]),
        time: format!("{}:{}", &time[..2], &time[2..4]),
        hz,
        mode: (!kind.starts_with("IQ")).then(|| kind.to_string()),
    })
}

/// The same as `2026-12-24 04:05 UTC, 145.8000 MHz NFM`. Other names stay as they are.
pub fn title(name: &str) -> String {
    if name == SAMPLE_NAME {
        return "Sample signals, made by the app".into();
    }
    named(name).map_or_else(
        || name.to_string(),
        |n| {
            let kind = n.mode.as_deref().unwrap_or("band");
            format!("{} {} UTC, {} MHz {kind}", n.day, n.time, mhz(n.hz))
        },
    )
}

pub fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The recordings in this folder, the newest first. What is known already is not opened again.
fn list(folder: &Path, known: &[Found]) -> Vec<Found> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter(|e| {
            let path = e.path();
            let ending = path.extension().unwrap_or_default().to_ascii_lowercase();
            ending == "wav" || ending == "flac"
        })
        .filter_map(|e| {
            let about = e.metadata().ok().filter(|m| m.is_file())?;
            Some((about.modified().ok()?, about.len(), e.path()))
        })
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files.truncate(LISTED);
    let look = |(changed, size, path): (SystemTime, u64, PathBuf)| {
        let same = |f: &&Found| f.path == path && f.changed == changed && f.size == size;
        if let Some(known) = known.iter().find(same) {
            return known.clone();
        }
        let band = band_in(&path).ok();
        Found {
            center: band.map(|b| b.center),
            seconds: band.map(|b| b.seconds).or_else(|| seconds_of(&path).ok()),
            path,
            changed,
            size,
        }
    };
    files.into_iter().map(look).collect()
}

impl Radio {
    /// Where the recording is that this radio plays, in words.
    pub fn tape_words(&self) -> Option<String> {
        let Source::Live { engine, .. } = &self.source else {
            return None;
        };
        engine.tape().map(|t| words(&t))
    }
}

fn words(tape: &Tape) -> String {
    let what = if tape.is_paused() {
        "Paused"
    } else {
        "Playing"
    };
    format!(
        "{what}, {} of {}",
        time_text(tape.position()),
        time_text(tape.length())
    )
}

impl Station {
    /// The controls of what is played.
    pub fn tape(&self) -> Option<Tape> {
        match (&self.player.sound, self.radio(PLAYED).map(|r| &r.source)) {
            (Some(tape), _) => Some(tape.clone()),
            (None, Some(Source::Live { engine, .. })) => engine.tape(),
            _ => None,
        }
    }

    /// Plays a recording instead of the one that is played now.
    pub fn open_recording(&mut self, path: &Path) -> Result<(), String> {
        let because = |e: &dyn std::fmt::Display| format!("Cannot play {}: {e}", stem(path));
        if has_two_channels(path) && self.player_knows_band(path) {
            let band = band_in(path).map_err(|e| because(&e))?;
            self.close_recording();
            // What is heard now is perhaps in it.
            let (frequency, mode) = self
                .receiver()
                .map(|r| (r.received(), r.mode))
                .filter(|r| (r.0 - band.center).abs() < band.rate as f64 * 0.4)
                .unwrap_or((band.center, Mode::Nfm));
            self.player.start = Remembered {
                frequency,
                mode: mode.demodulation(),
                span: band.rate as f64,
                ..Default::default()
            };
            self.player.address = file_address(path);
            self.player.came_to = Some((self.choices_made(), self.layout));
            self.connect(PLAYED);
            if self.radio(PLAYED).is_none() {
                self.player.address.clear();
                return Err("Four radios are connected. Disconnect one to play this".into());
            }
        } else {
            let (tape, sound): (Tape, AudioReceiver) = play(path).map_err(|e| because(&e))?;
            self.close_recording();
            self.player.unheard = None;
            match self.audio.as_ref().filter(|_| !self.silent) {
                Some(audio) => _ = audio.add(sound),
                None => self.player.unheard = Some(sound),
            }
            self.player.sound = Some(tape);
        }
        self.player.path = Some(path.to_path_buf());
        for rx in &mut self.receivers {
            if rx.device != PLAYED && !rx.muted {
                rx.set_muted(true);
                self.player.silenced.push(rx.id);
            }
        }
        self.sync();
        Ok(())
    }

    /// Whether the name says the frequency. Without it, a file with two channels is music.
    fn player_knows_band(&self, path: &Path) -> bool {
        stem(path).contains("Hz")
    }

    /// How the radios are arranged without the recording that is played.
    pub fn lasting_layout(&self) -> Layout {
        match &self.player.came_to {
            // With it there were more than two radios. Another choice was made by hand.
            Some((_, before)) if self.layout == Layout::Grid => *before,
            _ => self.layout,
        }
    }

    pub fn close_recording(&mut self) {
        if let Some(tape) = self.player.sound.take() {
            tape.close();
        }
        if self.radio(PLAYED).is_some() {
            self.disconnect(PLAYED);
        }
        self.layout = self.lasting_layout();
        if let Some((choices, _)) = self.player.came_to.take() {
            self.choose_again(choices);
        }
        self.player.path = None;
        self.player.address.clear();
        for id in std::mem::take(&mut self.player.silenced) {
            if let Some(rx) = self.receivers.iter_mut().find(|r| r.id == id) {
                rx.set_muted(false);
            }
        }
        self.sync();
    }

    /// Runs with every refresh.
    pub fn follow_player(&mut self) {
        if let Some(tape) = self.tape() {
            tape.set_repeat(self.is_on(REPEAT) || self.plays_sample());
        }
        self.follow_sample();
        // Its radio was closed like any other.
        if self.player.path.is_some() && self.player.sound.is_none() && self.radio(PLAYED).is_none()
        {
            self.close_recording();
        }
        if (self.shows_recordings() || self.opened() == Some(Dialog::Recordings))
            && self.ticks.is_multiple_of(40)
        {
            self.list_recordings();
        }
    }

    fn plays_sample(&self) -> bool {
        let path = self.player.path.as_deref();
        path.is_some_and(|p| stem(p) == SAMPLE_NAME)
    }

    /// What the button for the sample signals says. The first time it takes a while to make them.
    pub fn sample_label(&self) -> &'static str {
        match self.player.sample {
            Some(_) => PREPARING,
            None => "Try sample signals",
        }
    }

    /// Plays signals that the app makes itself, so that everything can be tried without a radio.
    pub fn play_sample(&mut self) {
        if self.player.sample.is_some() || self.plays_sample() {
            return;
        }
        let folder = self.recordings_folder();
        let (sender, result) = channel();
        std::thread::spawn(move || _ = sender.send(sample_recording(&folder)));
        self.player.sample = Some(result);
        self.say(PREPARING);
    }

    fn follow_sample(&mut self) {
        let Some(result) = &self.player.sample else {
            return;
        };
        let made = match result.try_recv() {
            Err(TryRecvError::Empty) => return,
            made => made.unwrap_or_else(|_| Err("The sample recording cannot be made".into())),
        };
        self.player.sample = None;
        if let Err(problem) = made.and_then(|path| self.open_recording(&path)) {
            return self.say(problem);
        }
        self.show(Screen::Receive);
        if let Some(index) = self.receivers.iter().position(|r| r.device == PLAYED) {
            self.select(index);
            self.tune(SAMPLE_FREQUENCY);
            self.set_mode(Mode::Nfm);
        }
        self.list_recordings();
    }

    fn shows_recordings(&self) -> bool {
        self.dialog == Some(Dialog::Recordings) || self.has_recordings_page()
    }

    /// Deletes a file from the list for good.
    pub fn delete_recording(&mut self, path: &Path) -> Result<String, String> {
        let fresh = |f: &Found| f.changed.elapsed().is_ok_and(|e| e.as_secs() < 10);
        let grows = self.player.found.iter().any(|f| f.path == path && fresh(f));
        if grows && self.recording.iter().any(Option::is_some) {
            return Err("This is being recorded now. Stop it first".into());
        }
        if self.player.path.as_deref() == Some(path) {
            self.close_recording();
        }
        std::fs::remove_file(path).map_err(|e| format!("{}: {e}", stem(path)))?;
        self.list_recordings();
        Ok("The recording is deleted".into())
    }

    pub fn list_recordings(&mut self) {
        self.player.found = list(&self.recordings_folder(), &self.player.found);
    }

    pub fn show_recordings(&mut self) {
        self.list_recordings();
        if self.open_recordings_page() {
            return;
        }
        self.dialog = Some(Dialog::Recordings);
    }

    pub fn toggle_playing(&mut self) {
        match self.tape() {
            Some(tape) => tape.set_paused(!tape.is_paused()),
            None => self.show_recordings(),
        }
    }

    pub fn is_playing(&self) -> bool {
        self.tape().is_some_and(|t| !t.is_paused())
    }

    fn jump_in_recording(&mut self, seconds: f64) {
        match self.tape() {
            Some(tape) => tape.go_to(tape.position() + seconds),
            None => self.say("No recording is open"),
        }
    }

    pub fn play_back(&mut self) {
        self.jump_in_recording(-JUMP);
    }

    pub fn play_forward(&mut self) {
        self.jump_in_recording(JUMP);
    }

    /// 0 to 100.
    pub fn played_part(&self) -> f32 {
        self.tape()
            .filter(|t| t.length() > 0.0)
            .map_or(0.0, |t| (t.position() / t.length() * 100.0) as f32)
    }

    pub fn play_from_part(&mut self, percent: f32) {
        if let Some(tape) = self.tape() {
            tape.go_to(tape.length() * percent as f64 / 100.0);
        }
    }

    /// For the status bar, while a recording of sound is played. One of a band says it at its radio.
    pub fn playing_line(&self) -> Option<String> {
        let tape = self.player.sound.as_ref()?;
        Some(format!("{}: {}", self.playing_title()?, words(tape)))
    }

    fn playing_title(&self) -> Option<String> {
        self.player.path.as_deref().map(|p| title(&stem(p)))
    }

    pub fn try_recording(&mut self, path: &Path) {
        if let Err(problem) = self.open_recording(path) {
            self.say(problem);
        }
    }

    /// The path the person chose in a window of the desktop.
    pub fn play_chosen(&mut self, path: &Path) {
        self.try_recording(path);
    }

    /// The window with the recordings.
    pub fn recording_list(&self, cx: &mut Context<Self>) -> Div {
        let lines = self.player.found.iter().enumerate().map(|(i, found)| {
            let on = self.player.path.as_ref() == Some(&found.path);
            let path = found.path.clone();
            let length = found.seconds.map_or("Cannot be played".into(), time_text);
            row()
                .flex_none()
                .h(px(either(52.0, 34.0)))
                .gap(px(10.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .whitespace_nowrap()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .map(|d| match phone() {
                            true => d.whitespace_normal(),
                            false => d.truncate(),
                        })
                        .child(title(&stem(&found.path))),
                )
                .child(
                    row()
                        .w(px(either(74.0, 110.0)))
                        .flex_none()
                        .justify_end()
                        .text_color(rgb(hue().text_soft))
                        .child(length),
                )
                .child(
                    row()
                        .when(phone(), |d| d.hidden())
                        .w(px(70.0))
                        .flex_none()
                        .justify_end()
                        .text_color(rgb(hue().text_dim))
                        .child(size_text(found.size)),
                )
                .child(
                    button(("play file", i), if on { "Close" } else { "Play" }, on)
                        .w(px(66.0))
                        .flex_none()
                        .on_click(Self::act(cx, move |s| match on {
                            true => s.close_recording(),
                            false => s.try_recording(&path),
                        })),
                )
        });
        let lines: Vec<_> = lines.collect();
        let none = lines.is_empty();
        let folder = self.recordings_folder();
        column()
            .px(px(14.0))
            .py(px(10.0))
            .gap(px(8.0))
            .child(
                self.scrolls("recordings", column()
                    .id("recordings")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(lines)
                    .when(none, |d| {
                        d.child(dim(
                            "There are no recordings yet. Record sound or spectrum in the tab Recording first.",
                        ))
                    }), cx),
            )
            .children(self.tape_controls(cx))
            .child(
                row()
                    .flex_none()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(hue().text_dim))
                            .child(crate::files::short(&folder.to_string_lossy())),
                    )
                    .child(
                        button("other file", "Other file", false).on_click(Self::act(cx, |s| {
                            s.file_wish = Some(FileWish::Recording)
                        })),
                    )
                    .child(
                        button("sample", "Sample signals", false)
                            .on_click(Self::act(cx, Self::play_sample)),
                    )
                    .child(
                        button("open folder", "Open folder", false)
                            .on_click(Self::act(cx, |s| s.open_recordings = true)),
                    ),
            )
    }

    fn tape_controls(&self, cx: &mut Context<Self>) -> Option<Div> {
        let tape = self.tape()?;
        let time = format!(
            "{} of {}",
            time_text(tape.position()),
            time_text(tape.length())
        );
        let play = if tape.is_paused() { "Play" } else { "Pause" };
        let press = |label: &'static str, on: bool, run: fn(&mut Self), cx: &mut Context<Self>| {
            button(("tape", label.len()), label, on)
                .flex_none()
                .on_click(Self::act(cx, run))
        };
        let slider = self.slider(Slider::Position, cx);
        // On a phone it has a line of its own, or it would be too short for a finger.
        let place = row().flex_1().gap(px(8.0)).child(slider).child(
            row()
                .flex_none()
                .text_color(rgb(hue().text_soft))
                .child(time),
        );
        let (above, between) = match phone() {
            true => (Some(place.flex_none()), None),
            false => (None, Some(place)),
        };
        Some(
            column()
                .flex_none()
                .gap(px(6.0))
                .child(div().truncate().children(self.playing_title()))
                .children(above)
                .child(
                    row()
                        .gap(px(8.0))
                        .child(press("Back 10 s", false, Self::play_back, cx))
                        .child(press(play, false, Self::toggle_playing, cx).w(px(58.0)))
                        .child(press("Forward 10 s", false, Self::play_forward, cx))
                        .children(between)
                        .child(press(REPEAT, self.is_on(REPEAT), |s| s.toggle(REPEAT), cx)),
                ),
        )
    }

    /// For other programs.
    pub fn playback_state(&self) -> Value {
        let Some((tape, path)) = self.tape().zip(self.player.path.as_ref()) else {
            return Value::Null;
        };
        let whole = |s: f64| (s * 10.0).round() / 10.0;
        json!({
            "file": path,
            "radio": self.radio(PLAYED).map(|r| r.device),
            "paused": tape.is_paused(),
            "position_seconds": whole(tape.position()),
            "length_seconds": whole(tape.length()),
            "repeat": self.is_on(REPEAT) || self.plays_sample(),
        })
    }

    pub fn playback_command(
        &mut self,
        action: Option<&str>,
        file: Option<&str>,
        seconds: Option<f64>,
    ) -> Result<Value, String> {
        if let Some(file) = file {
            // A name from the list, or a path.
            self.open_recording(&self.recordings_folder().join(file))?;
            if let Some(tape) = self.tape().filter(|_| action == Some("pause")) {
                tape.set_paused(true);
            }
        }
        if let Some(seconds) = seconds {
            // The engine of a band that was just opened begins in a moment.
            let tape = self.tape().ok_or("Nothing is played yet; try again")?;
            tape.go_to(seconds);
        }
        match action {
            None | Some("list") => {}
            Some("play" | "pause") if file.is_some() => {}
            Some(way @ ("play" | "pause")) => self
                .tape()
                .ok_or("No recording is open")?
                .set_paused(way == "pause"),
            Some("close") => self.close_recording(),
            Some("sample") => self.play_sample(),
            Some(_) => return Err("action must be list, play, pause, close or sample".into()),
        }
        self.list_recordings();
        let files: Vec<Value> = self
            .player
            .found
            .iter()
            .map(|f| {
                json!({
                    "file": f.path.file_name().unwrap_or_default().to_string_lossy(),
                    "seconds": f.seconds.map(f64::round),
                    "center_hz": f.center,
                    "bytes": f.size,
                })
            })
            .collect();
        Ok(json!({
            "playing": self.playback_state(),
            "folder": self.recordings_folder(),
            "files": files,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_when_and_where() {
        assert_eq!(
            title("20261224_040506Z_145800000Hz_NFM"),
            "2026-12-24 04:05 UTC, 145.8000 MHz NFM"
        );
        assert_eq!(
            title("20261224_040506Z_145000000Hz_IQ_2"),
            "2026-12-24 04:05 UTC, 145.0000 MHz band"
        );
        assert_eq!(title(SAMPLE_NAME), "Sample signals, made by the app");
        for other in ["my contact", "2026_x_y_z", "20261224_ä40506_1Hz_AM", ""] {
            assert_eq!(title(other), other);
        }
    }

    #[test]
    fn writes_times_and_sizes() {
        assert_eq!(time_text(187.9), "3:07");
        assert_eq!(time_text(3787.0), "1:03:07");
        assert_eq!(size_text(1), "1 kB");
        assert_eq!(size_text(4_200_000), "4.2 MB");
        assert_eq!(size_text(2_900_000_000), "2.9 GB");
    }
}
