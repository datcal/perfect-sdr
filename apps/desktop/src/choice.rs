// SPDX-License-Identifier: MPL-2.0

//! Which receiver each screen works with, and which receiver of a radio is heard.
//!
//! Every screen has its own choice, so that SSTV can wait for pictures on one receiver while Receive listens to another.
//! A screen on which nobody chose goes along with Receive. The windows of the parts belong to the screens the parts come
//! from. [`Station::receiver`] is the receiver of the screen that is meant at the moment, see [`At`].
//!
//! A radio plays one receiver at a time: the one that was chosen or tuned last, on whichever screen. Only SSTV leaves the
//! sound alone, because its receiver is decoded without being heard.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use perfect_sdr_engine::PictureChannel;

use crate::config::Heard;
use crate::station::{Mode, Radio, Receiver, Screen, Source, Station};

/// For whom something is done.
#[derive(Clone, Copy, Default)]
pub enum At {
    /// The window that was clicked last, which is where clicks come from.
    #[default]
    Front,
    /// The screen in the main window.
    Main,
    On(Screen),
}

#[derive(Default)]
pub struct Choice {
    at: Cell<At>,
    /// Ids of receivers. Those that are gone count as no choice.
    by: HashMap<Screen, u64>,
}

/// In the settings file, behind a receiver that has the sound of its radio.
const PLAYS: &str = "heard";

/// Every number is higher than those before.
pub fn next_number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Relaxed) + 1
}

/// In the settings file, behind the receiver of a screen.
fn mark(screen: Screen) -> String {
    format!("on:{}", screen.label().to_lowercase())
}

impl Station {
    /// The screen whose receiver is meant.
    pub fn place(&self) -> Screen {
        match self.choice.at.get() {
            At::Front => self.front.map_or(self.screen, |m| m.screen()),
            At::Main => self.screen,
            At::On(screen) => screen,
        }
    }

    /// Does something for a screen or window.
    pub fn at<T>(&mut self, at: At, run: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.choice.at.replace(at);
        let result = run(self);
        self.choice.at.set(before);
        result
    }

    /// Looks something up for a screen or window.
    pub fn seen_at<T>(&self, at: At, run: impl FnOnce(&Self) -> T) -> T {
        let before = self.choice.at.replace(at);
        let result = run(self);
        self.choice.at.set(before);
        result
    }

    /// Position of the receiver this screen works with.
    pub fn selected_on(&self, screen: Screen) -> usize {
        let find = |screen: &Screen| {
            let id = self.choice.by.get(screen)?;
            self.receivers.iter().position(|r| r.id == *id)
        };
        find(&screen)
            .or_else(|| find(&Screen::Receive))
            .unwrap_or(0)
    }

    /// Position of the receiver that is selected on the screen that is meant.
    pub fn selected(&self) -> usize {
        self.selected_on(self.place())
    }

    pub fn receiver(&self) -> Option<&Receiver> {
        self.receivers.get(self.selected())
    }

    pub fn receiver_mut(&mut self) -> Option<&mut Receiver> {
        let index = self.selected();
        self.receivers.get_mut(index)
    }

    /// The screen that is meant works with this receiver from now on. What is heard stays.
    pub fn choose_receiver(&mut self, index: usize) {
        if let Some(rx) = self.receivers.get(index) {
            self.choice.by.insert(self.place(), rx.id);
        }
    }

    /// Does something as if this receiver was selected on the screen that is meant. The choice stays.
    pub fn with_receiver(&mut self, id: u64, run: impl FnOnce(&mut Self)) {
        let place = self.place();
        let before = self.choice.by.insert(place, id);
        run(self);
        match before {
            Some(before) => self.choice.by.insert(place, before),
            None => self.choice.by.remove(&place),
        };
    }

    /// What every screen has chosen, to give back what is gone meanwhile.
    pub fn choices_made(&self) -> HashMap<Screen, u64> {
        self.choice.by.clone()
    }

    pub fn choose_again(&mut self, old: HashMap<Screen, u64>) {
        for (screen, id) in old {
            let there = |id: u64| self.receivers.iter().any(|r| r.id == id);
            let gone = self.choice.by.get(&screen).is_none_or(|now| !there(*now));
            if gone && there(id) {
                self.choice.by.insert(screen, id);
            }
        }
    }

    /// Lets the radio of the selected receiver play that one, unless it is only there for pictures.
    pub fn play_selected(&mut self) {
        if self.place() != Screen::Sstv
            && let Some(rx) = self.receiver_mut()
        {
            rx.played = next_number();
        }
    }

    /// Opens a screen that goes on with the receiver of the present one.
    pub fn show_with_receiver(&mut self, screen: Screen) {
        let index = self.selected();
        self.show(screen);
        if self.selected_on(screen) != index {
            self.at(At::On(screen), |s| s.choose_receiver(index));
        }
    }

    /// The receiver of a radio that has sound.
    pub fn audible(&self, device: usize) -> Option<&Receiver> {
        let on = self.receivers.iter().filter(|r| r.device == device);
        // The first one if none was chosen yet.
        on.rev().max_by_key(|r| r.played)
    }

    pub fn is_audible(&self, rx: &Receiver) -> bool {
        self.audible(rx.device).is_some_and(|r| r.id == rx.id)
    }

    /// Whether a frequency is in the band this radio receives now.
    pub fn is_in_band(&self, device: usize, frequency: f64, mode: Mode) -> bool {
        self.radio(device).is_some_and(|radio| match &radio.source {
            Source::Live { status, .. } => {
                let reach = radio.rate() * 0.46 - mode.demodulation().bandwidth() / 2.0;
                (frequency - status.settings.center).abs() <= reach
            }
            Source::Sample { .. } => true,
        })
    }

    /// Where this radio looks for pictures if it is not what is heard.
    pub fn picture_channel(&self, radio: &Radio) -> Option<PictureChannel> {
        let rx = self
            .receivers
            .get(self.selected_on(self.picture_screen()))?;
        (rx.device == radio.device && !self.is_audible(rx)).then(|| PictureChannel {
            frequency: rx.received(),
            mode: rx.mode.demodulation(),
            processing: self.processing(rx),
        })
    }

    /// Before a receiver is closed: the screens that work with it take the one that moves to its place.
    pub fn leave_receiver(&mut self, index: usize) {
        let Some(gone) = self.receivers.get(index).map(|r| r.id) else {
            return;
        };
        let next = self.receivers.get(index + 1);
        let next = next.or(index.checked_sub(1).and_then(|i| self.receivers.get(i)));
        let next = next.map(|r| r.id);
        for id in self.choice.by.values_mut().filter(|id| **id == gone) {
            *id = next.unwrap_or(gone);
        }
    }

    /// The screens that work with this receiver, for other programs.
    pub fn screens_of(&self, index: usize) -> Vec<&'static str> {
        let all = Screen::ALL.into_iter();
        all.filter(|s| self.selected_on(*s) == index)
            .map(Screen::label)
            .collect()
    }

    /// What the settings file says about a receiver: the screens that chose it, and whether it is heard. `selected` stands
    /// for Receive there.
    pub fn marks_to_keep(&self, rx: &Receiver) -> Vec<String> {
        let chosen = |s: &Screen| *s != Screen::Receive && self.choice.by.get(s) == Some(&rx.id);
        let several = self
            .receivers
            .iter()
            .any(|r| r.device == rx.device && r.id != rx.id);
        let plays = several && self.is_audible(rx);
        let screens = Screen::ALL.into_iter().filter(chosen).map(mark);
        let before = self.borrowed(rx).map_or(rx.before, |stay| stay.before);
        let before = before.map(|b| b.mark());
        screens
            .chain(plays.then(|| PLAYS.into()))
            .chain(before)
            .collect()
    }

    /// Restores the choices. These were the first of the receivers that are open now.
    pub fn choose_as_kept(&mut self, kept: &[&Heard]) {
        self.choice.by.clear();
        for (index, old) in kept.iter().enumerate().take(self.receivers.len()) {
            let screens = Screen::ALL.into_iter().filter(|s| match s {
                Screen::Receive => old.selected,
                other => old.marks.contains(&mark(*other)),
            });
            let id = self.receivers[index].id;
            for screen in screens {
                self.choice.by.insert(screen, id);
            }
            // Older versions played the selected one.
            if old.selected {
                self.receivers[index].played = self.receivers[index].played.max(1);
            }
            if old.marks.iter().any(|m| m == PLAYS) {
                self.receivers[index].played = next_number();
            }
        }
    }
}
