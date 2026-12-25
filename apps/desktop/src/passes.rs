// SPDX-License-Identifier: MPL-2.0

//! Records satellite passes by themselves, and tells before one begins.
//!
//! A pass is recorded with the receiver of the Satellites screen. It is tuned to the satellite when that rises, follows its
//! signal, and goes back to where it was when the satellite has set.

use std::collections::HashSet;

use gpui::SystemNotification;

use crate::choice::At;
use crate::orbit::{self, Pass, SATELLITES};
use crate::station::*;

pub const EVERY: &str = "Record every pass";
pub const REMIND: &str = "Remind me before a pass";
pub const RECORD_AS: &str = "Record passes as";
pub const RECORD_CHOICES: &[&str] = &["Sound", "Spectrum", "Both"];
/// The text in which the ticks are kept.
pub const TICKS: &str = "Ticked passes";

/// A pass is the same one if it rises within this many seconds, although newer orbit data moves it a little.
const SAME: f64 = 1200.0;

/// Ticks in the list of passes: the number of the satellite and when it rises. While every pass is recorded, these are the
/// ones that are not.
#[derive(Default, Debug, PartialEq)]
struct Ticks(Vec<(u64, f64)>);

impl Ticks {
    fn read(text: &str) -> Self {
        let one = |word: &str| {
            let (satellite, rise) = word.split_once('@')?;
            let rise = rise.parse().ok().filter(|r: &f64| r.is_finite())?;
            Some((satellite.parse().ok()?, rise))
        };
        Self(text.split_whitespace().filter_map(one).collect())
    }

    fn write(&self) -> String {
        let words: Vec<String> = self.0.iter().map(|(s, r)| format!("{s}@{r:.0}")).collect();
        words.join(" ")
    }

    fn position(&self, satellite: u64, rise: f64) -> Option<usize> {
        let same = |t: &(u64, f64)| t.0 == satellite && (t.1 - rise).abs() < SAME;
        self.0.iter().position(same)
    }

    fn toggle(&mut self, satellite: u64, rise: f64) {
        match self.position(satellite, rise) {
            Some(index) => _ = self.0.remove(index),
            None => self.0.push((satellite, rise)),
        }
    }

    /// Forgets what is long over.
    fn tidy(&mut self, now: f64) {
        self.0.retain(|t| t.1 > now - 86_400.0);
    }
}

/// The pass that is being recorded.
struct Job {
    pass: usize,
    satellite: usize,
    set: f64,
    device: usize,
    /// Which of [`RECORDINGS`] it made.
    made: Vec<usize>,
    /// Receiver and what it was tuned to, and the satellite that was followed.
    receiver: u64,
    before: (f64, Mode, f64),
    followed: usize,
}

#[derive(Default)]
pub struct Watch {
    job: Option<Job>,
    /// Passes that are over for this, also because somebody stopped the recording.
    done: HashSet<usize>,
    /// Passes whose problem was told.
    told: HashSet<usize>,
    reminded: HashSet<usize>,
    /// For the desktop.
    pub news: Vec<SystemNotification>,
}

impl Station {
    fn ticks_of_passes(&self) -> Ticks {
        Ticks::read(self.text(TICKS))
    }

    fn lowest_pass(&self) -> f64 {
        let lowest = self.option("Lowest pass").trim_end_matches('°').parse();
        lowest.unwrap_or(0.0)
    }

    /// Whether this pass is recorded when it comes.
    pub fn will_record(&self, pass: &Pass) -> bool {
        let satellite = pass.satellite();
        let every = self.is_on(EVERY)
            && pass.highest >= self.lowest_pass()
            && self.is_on(satellite.list)
            // Their pictures are too wide for the sound.
            && !(satellite.weather() && self.option(RECORD_AS) == "Sound");
        let ticks = self.ticks_of_passes();
        every != ticks.position(satellite.number, pass.rise).is_some()
    }

    pub fn set_pass_recorded(&mut self, number: usize, record: bool) {
        let Some(pass) = self.sky.pass(number) else {
            return;
        };
        if self.will_record(pass) == record {
            return;
        }
        let mut ticks = self.ticks_of_passes();
        ticks.tidy(now());
        ticks.toggle(pass.satellite().number, pass.rise);
        self.texts.insert(TICKS, ticks.write());
        self.unsaved = true;
        self.watch.done.remove(&number);
        if !record && self.watch.job.as_ref().is_some_and(|j| j.pass == number) {
            self.end_pass();
        }
    }

    pub fn toggle_pass(&mut self, number: usize) {
        if let Some(on) = self.sky.pass(number).map(|p| self.will_record(p)) {
            self.set_pass_recorded(number, !on);
        }
    }

    /// The ticks mean the opposite after this switch, so they are forgotten.
    pub fn forget_ticks(&mut self) {
        self.texts.insert(TICKS, String::new());
    }

    /// Whether this satellite is being recorded, or will be next time, in words.
    pub fn pass_recording_words(&self, satellite: usize) -> &'static str {
        if self
            .watch
            .job
            .as_ref()
            .is_some_and(|j| j.satellite == satellite)
        {
            return "Now";
        }
        let next = self.sky.passes(now()).find(|p| p.satellite == satellite);
        match next.is_some_and(|p| self.will_record(p)) {
            true => "Next pass",
            false => "Off",
        }
    }

    /// Runs once a second.
    pub fn follow_passes(&mut self) {
        let now = now();
        self.remind(now);
        if let Some(job) = &self.watch.job {
            let runs = job
                .made
                .iter()
                .any(|index| self.recording[*index] == Some(job.device));
            if now >= job.set || !runs {
                self.end_pass();
            }
        }
        let due: Vec<(usize, usize, f64)> = self
            .sky
            .passes(now)
            .filter(|p| p.rise <= now && !self.watch.done.contains(&p.number))
            .filter(|p| self.watch.job.as_ref().is_none_or(|j| j.pass != p.number))
            .filter(|p| self.will_record(p))
            .map(|p| (p.number, p.satellite, p.set))
            .collect();
        for (pass, satellite, set) in due {
            let begun = self.at(At::On(Screen::Satellites), |s| {
                s.begin_pass(pass, satellite, set)
            });
            if let Err(problem) = begun
                && self.watch.told.insert(pass)
            {
                let name = SATELLITES[satellite].name;
                self.say(format!("{name} is up, but not recorded: {problem}"));
            }
        }
    }

    fn begin_pass(&mut self, pass: usize, satellite: usize, set: f64) -> Result<(), String> {
        if let Some(job) = &self.watch.job {
            let other = SATELLITES[job.satellite].name;
            return Err(format!("{other} is being recorded"));
        }
        let radio = self.current().ok_or("no radio is connected")?;
        let device = radio.device;
        if radio.is_sample() || radio.is_recording() {
            return Err("the Satellites screen has no real radio".into());
        }
        if !radio.running {
            return Err("the radio is stopped".into());
        }
        let wanted: &[usize] = match self.option(RECORD_AS) {
            // A picture of the weather is wider than any sound.
            _ if SATELLITES[satellite].weather() => &[1],
            "Spectrum" => &[1],
            "Both" => &[0, 1],
            _ => &[0],
        };
        if wanted.iter().any(|i| self.recording[*i].is_some()) {
            return Err("something else is being recorded".into());
        }
        let rx = self.receiver().ok_or("there is no receiver")?;
        let (receiver, before) = (rx.id, (rx.frequency, rx.mode, rx.width));
        let there = |s: &Self| SATELLITES[satellite].channel_at(s.listened_mhz()).is_some();
        if !there(self) && (self.is_on("Frequency lock") || self.is_on("Center lock")) {
            return Err("the frequency is locked".into());
        }
        let followed = self.tracked;
        self.follow(satellite);
        self.tune_to_satellite();
        if !there(self) {
            self.tracked = followed;
            return Err("the radio cannot tune to it".into());
        }
        let device = self.current().map_or(device, |r| r.device);
        self.label_recordings(device, SATELLITES[satellite].name);
        for index in wanted {
            self.start_recording(*index);
        }
        self.watch.job = Some(Job {
            pass,
            satellite,
            set,
            device,
            made: wanted.to_vec(),
            receiver,
            before,
            followed,
        });
        self.say(format!("Recording {}", SATELLITES[satellite].name));
        Ok(())
    }

    /// Ends the recording of a pass and puts everything back, unless somebody has tuned away meanwhile.
    fn end_pass(&mut self) {
        let Some(job) = self.watch.job.take() else {
            return;
        };
        self.watch.done.insert(job.pass);
        for index in job.made {
            if self.recording[index] == Some(job.device) {
                self.stop_recording(index);
            }
        }
        self.label_recordings(job.device, "");
        let same = self.tracked == job.satellite;
        if same {
            self.follow(job.followed);
        }
        let satellite = &SATELLITES[job.satellite];
        let receiver = self.receivers.iter().find(|r| r.id == job.receiver);
        if !same
            || receiver.is_none_or(|r| satellite.channel_at(r.frequency / 1e6).is_none())
            || receiver.is_some_and(|r| (r.frequency, r.mode, r.width) == job.before)
        {
            return;
        }
        let (frequency, mode, width) = job.before;
        self.at(At::On(Screen::Satellites), |s| {
            if s.receiver().is_some_and(|r| r.id == job.receiver) {
                // What was saved stays readable.
                let notice = s.notice.take();
                s.tune(frequency);
                s.set_mode(mode);
                if let Some(rx) = s.receiver_mut() {
                    rx.width = width;
                }
                s.sync();
                s.notice = notice;
            }
        });
    }

    /// Tells about the followed satellite and those that will be recorded.
    fn remind(&mut self, now: f64) {
        let Some(lead) = self
            .option(REMIND)
            .strip_suffix(" min")
            .and_then(|m| m.parse::<f64>().ok())
        else {
            return;
        };
        let soon: Vec<(usize, String, String)> = self
            .sky
            .passes(now)
            .filter(|p| p.rise > now && p.rise - now <= lead * 60.0)
            .filter(|p| !self.watch.reminded.contains(&p.number))
            .filter_map(|p| {
                let recorded = self.will_record(p);
                let followed = p.satellite == self.tracked && p.highest >= self.lowest_pass();
                if !recorded && !followed {
                    return None;
                }
                let side = |time: f64| {
                    let view = self.sky.view(p.satellite, time);
                    view.map_or("", |v| orbit::compass(v.azimuth))
                };
                let minutes = ((p.rise - now) / 60.0).ceil();
                let title = format!("{} rises in {minutes:.0} min", p.satellite().name);
                let mut text = format!(
                    "From {} to {}, {:.0}° at the highest.",
                    side(p.rise),
                    side(p.set),
                    p.highest
                );
                if recorded {
                    text += " It will be recorded.";
                }
                Some((p.number, title, text))
            })
            .collect();
        for (number, title, text) in soon {
            self.watch.reminded.insert(number);
            self.say(format!("{title}. {text}"));
            self.watch.news.push(SystemNotification {
                tag: format!("pass {number}").into(),
                title: title.into(),
                body: text.into(),
                actions: Vec::new(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_survive_a_restart_and_newer_orbits() {
        let mut ticks = Ticks::default();
        ticks.toggle(25544, 1_798_085_106.4);
        ticks.toggle(27607, 1_798_090_000.0);
        let text = ticks.write();
        assert_eq!(text, "25544@1798085106 27607@1798090000");
        let mut ticks = Ticks::read(&text);
        // The same pass, 20 seconds later than it was thought, and the next one.
        assert_eq!(ticks.position(25544, 1_798_085_126.0), Some(0));
        assert_eq!(ticks.position(25544, 1_798_090_700.0), None);
        ticks.toggle(25544, 1_798_085_126.0);
        assert_eq!(ticks.0.len(), 1);
        ticks.tidy(1_798_190_000.0);
        assert_eq!(ticks, Ticks::default());
        assert_eq!(Ticks::read("x@1 2 3@nan 4@inf"), Ticks::default());
    }
}
