// SPDX-License-Identifier: MPL-2.0

//! Recordings that begin at a chosen time.
//!
//! The receiver of the Receive screen is tuned when the time comes, and goes back to where it was at the end. The plans are
//! kept in the settings of this computer, one word for each, so they are still there after a restart. A recording that the
//! app was closed in the middle of goes on for the rest of its time.

use gpui::{Context, Div, div, prelude::*, px, rgb};
use serde_json::{Value, json};

use crate::choice::At;
use crate::passes::RECORD_CHOICES;
use crate::screen::mhz;
use crate::station::*;
use crate::stay::{Stay, is_over};
use crate::theme::*;

/// The text in which the plans are kept.
pub const PLANS: &str = "Scheduled recordings";
pub const DATE: &str = "Scheduled date";
pub const START: &str = "Scheduled start";
pub const LENGTH: &str = "Scheduled minutes";
pub const FREQUENCY: &str = "Scheduled MHz";
/// The fields of the window, in the order of the Tab key.
pub const FIELDS: [&str; 4] = [DATE, START, LENGTH, FREQUENCY];
pub const MODE: &str = "Scheduled mode";
pub const RECORD: &str = "Scheduled recording";
pub const REPEAT: &str = "Repeat the schedule";
pub const REPEATS: &[&str] = &["Once", "Daily", "Weekly"];

const DAY: f64 = 86_400.0;
/// In minutes.
const LONGEST: u32 = 24 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// In seconds since 1970.
    pub start: f64,
    pub minutes: u32,
    /// On the air, in Hz.
    pub frequency: f64,
    pub mode: Mode,
    /// One of [`RECORD_CHOICES`].
    pub record: &'static str,
    /// One of [`REPEATS`].
    pub repeat: &'static str,
}

fn known(all: &[&'static str], wanted: &str) -> Option<&'static str> {
    all.iter().copied().find(|a| a.eq_ignore_ascii_case(wanted))
}

fn mode_of(name: &str) -> Option<Mode> {
    let mut all = Mode::ALL.into_iter();
    all.find(|m| m.label().eq_ignore_ascii_case(name.trim()))
}

impl Plan {
    fn end(&self) -> f64 {
        self.start + f64::from(self.minutes) * 60.0
    }

    fn write(&self) -> String {
        format!(
            "{:.0}/{}/{:.0}/{}/{}/{}",
            self.start,
            self.minutes,
            self.frequency,
            self.mode.label(),
            self.record,
            self.repeat
        )
    }

    fn read(word: &str) -> Option<Self> {
        let mut parts = word.split('/');
        let plan = Self {
            start: parts.next()?.parse().ok()?,
            minutes: parts.next()?.parse().ok()?,
            frequency: parts.next()?.parse().ok()?,
            mode: mode_of(parts.next()?)?,
            record: known(RECORD_CHOICES, parts.next()?)?,
            repeat: known(REPEATS, parts.next()?)?,
        };
        let sound = plan.start.is_finite()
            && plan.frequency.is_finite()
            && (1..=LONGEST).contains(&plan.minutes);
        sound.then_some(plan)
    }

    /// The same at the next time that is not over, or nothing if it does not come again.
    fn next(&self, now: f64) -> Option<Self> {
        let every = match self.repeat {
            "Daily" => DAY,
            "Weekly" => 7.0 * DAY,
            _ => return None,
        };
        let missed = ((now - self.end()) / every).floor().max(0.0) + 1.0;
        Some(Self {
            start: self.start + missed * every,
            ..self.clone()
        })
    }

    pub fn when(&self) -> String {
        format!("{} {} UTC", date_at(self.start), &clock_at(self.start)[..5])
    }

    pub fn what(&self) -> String {
        format!("{} MHz {}", mhz(self.frequency), self.mode.label())
    }
}

fn read(text: &str) -> Vec<Plan> {
    let mut plans: Vec<Plan> = text.split_whitespace().filter_map(Plan::read).collect();
    plans.sort_by(|a, b| a.start.total_cmp(&b.start));
    plans
}

/// Seconds since 1970 of a date as 2026-12-24 and a time as 19:30, both in UTC.
fn moment(date: &str, time: &str) -> Result<f64, String> {
    let wrong_date = || format!("\"{date}\" is no date such as 2026-12-24");
    let wrong_time = || format!("\"{time}\" is no time such as 19:30");
    let numbers = |text: &str, mark| -> Option<Vec<i64>> {
        text.trim().split(mark).map(|n| n.parse().ok()).collect()
    };
    let Some(&[year, month, day]) = numbers(date, '-').as_deref() else {
        return Err(wrong_date());
    };
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(wrong_date());
    }
    // Years that start in March put the leap day at the end.
    let (y, m) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 719_468;
    let start = days as f64 * DAY;
    // There is no 30th of February.
    if date_at(start) != format!("{year:04}-{month:02}-{day:02}") {
        return Err(wrong_date());
    }
    match numbers(time, ':').as_deref() {
        Some(&[hour @ 0..=23, minute @ 0..=59]) => Ok(start + (hour * 3600 + minute * 60) as f64),
        _ => Err(wrong_time()),
    }
}

/// The recording that runs now.
struct Job {
    plan: Plan,
    device: usize,
    /// Which of [`RECORDINGS`] it made.
    made: Vec<usize>,
    /// How the receiver was.
    before: Stay,
}

#[derive(Default)]
pub struct Schedule {
    job: Option<Job>,
    /// Those that are over although their time is not, because somebody stopped the recording.
    done: Vec<Plan>,
    /// Those that were recorded, at least in part.
    begun: Vec<Plan>,
    /// Those whose problem was told.
    told: Vec<Plan>,
}

impl Station {
    pub fn plans(&self) -> Vec<Plan> {
        read(self.text(PLANS))
    }

    fn keep_plans(&mut self, plans: &[Plan]) {
        let words: Vec<String> = plans.iter().map(Plan::write).collect();
        self.texts.insert(PLANS, words.join(" "));
        self.unsaved = true;
    }

    fn add_plan(&mut self, plan: Plan) -> Result<String, String> {
        if !(1..=LONGEST).contains(&plan.minutes) {
            return Err("A recording lasts 1 to 1440 minutes".into());
        }
        if !(1e3..=1e11).contains(&plan.frequency) {
            return Err("This frequency is not possible".into());
        }
        let plan = match plan.end() <= now() {
            true => plan.next(now()).ok_or("This time is over")?,
            false => plan,
        };
        let mut plans = self.plans();
        if plans.contains(&plan) {
            return Err("This recording is in the list already".into());
        }
        let words = format!("{} will be recorded at {}", plan.what(), plan.when());
        plans.push(plan);
        self.keep_plans(&plans);
        Ok(words)
    }

    pub fn delete_plan(&mut self, plan: &Plan) {
        let mut plans = self.plans();
        plans.retain(|p| p != plan);
        self.keep_plans(&plans);
        if self.schedule.job.as_ref().is_some_and(|j| j.plan == *plan) {
            self.end_scheduled();
        }
    }

    /// Whether this is recorded at the moment.
    pub fn is_planned_now(&self, plan: &Plan) -> bool {
        self.schedule.job.as_ref().is_some_and(|j| j.plan == *plan)
    }

    /// Opens the window with the times, or the page with the recordings on a phone.
    pub fn show_schedule(&mut self) {
        self.prepare_plan();
        if self.phone.on {
            return self.show_recordings();
        }
        self.dialog = Some(Dialog::Schedule);
    }

    /// Puts the next full hour and what the receiver is tuned to into the fields.
    pub fn prepare_plan(&mut self) {
        let hour = (now() / 3600.0).floor() * 3600.0 + 3600.0;
        self.texts.insert(DATE, date_at(hour));
        self.texts.insert(START, clock_at(hour)[..5].into());
        if self.text(LENGTH).is_empty() {
            self.texts.insert(LENGTH, "60".into());
        }
        let tuned = self.receiver().map(|r| (self.on_air(r), r.mode));
        if let Some((hz, mode)) = tuned {
            self.texts.insert(FREQUENCY, format!("{}", hz / 1e6));
            self.options.insert(MODE, mode.label());
        }
    }

    pub fn add_typed_plan(&mut self) {
        let result = self.keep_typed_plan();
        self.tell(result);
    }

    /// Adds what is in the fields, and says when it is recorded.
    pub fn keep_typed_plan(&mut self) -> Result<String, String> {
        let typed = || -> Result<Plan, String> {
            let frequency = self.text(FREQUENCY).trim().replace(',', ".");
            let frequency: f64 = frequency
                .parse()
                .map_err(|_| "The frequency is no number in MHz")?;
            let minutes = self.text(LENGTH).trim().parse();
            Ok(Plan {
                start: moment(self.text(DATE), self.text(START))?,
                minutes: minutes.map_err(|_| "The length is no number of minutes")?,
                frequency: (frequency * 1e6).round(),
                mode: mode_of(self.option(MODE)).unwrap_or(Mode::Nfm),
                record: self.option(RECORD),
                repeat: self.option(REPEAT),
            })
        };
        typed().and_then(|plan| self.add_plan(plan))
    }

    /// Runs once a second.
    pub fn follow_schedule(&mut self) {
        let now = now();
        let plans = self.plans();
        if let Some(job) = &self.schedule.job {
            let runs = job
                .made
                .iter()
                .any(|index| self.recording[*index] == Some(job.device));
            if now >= job.plan.end() || !runs || !plans.contains(&job.plan) {
                self.end_scheduled();
            }
        }
        if plans.iter().any(|p| p.end() <= now) {
            for plan in plans.iter().filter(|p| p.end() <= now) {
                if !self.schedule.begun.contains(plan) {
                    let words = format!("Not recorded: {} at {}", plan.what(), plan.when());
                    log::warn!(target: "recording", "{words}");
                    self.say(words);
                }
            }
            let left = plans.iter().filter_map(|p| match p.end() <= now {
                true => p.next(now),
                false => Some(p.clone()),
            });
            let left: Vec<Plan> = left.collect();
            self.keep_plans(&left);
            let Schedule {
                done, begun, told, ..
            } = &mut self.schedule;
            for list in [done, begun, told] {
                list.retain(|p| p.end() > now);
            }
        }
        let running = self.schedule.job.as_ref().map(|j| &j.plan);
        let due = plans.into_iter().find(|p| {
            p.start <= now && now < p.end() && Some(p) != running && !self.schedule.done.contains(p)
        });
        let Some(plan) = due else { return };
        let begun = self.at(At::On(Screen::Receive), |s| s.begin_scheduled(&plan));
        if let Err(problem) = begun
            && !self.schedule.told.contains(&plan)
        {
            self.say(format!("{} is not recorded: {problem}", plan.what()));
            self.schedule.told.push(plan);
        }
    }

    fn begin_scheduled(&mut self, plan: &Plan) -> Result<(), String> {
        let wanted: &[usize] = match plan.record {
            "Spectrum" => &[1],
            "Both" => &[0, 1],
            _ => &[0],
        };
        if self.schedule.job.is_some() || wanted.iter().any(|i| self.recording[*i].is_some()) {
            return Err("something else is being recorded".into());
        }
        let radio = self.current().ok_or("no radio is connected")?;
        if radio.is_sample() || radio.is_recording() {
            return Err("the Receive screen has no real radio".into());
        }
        if !radio.running {
            return Err("the radio is stopped".into());
        }
        let before = self.stay().ok_or("there is no receiver")?;
        let goal = self.at_radio(plan.frequency);
        if before.frequency != goal && (self.is_on("Frequency lock") || self.is_on("Center lock")) {
            return Err("the frequency is locked".into());
        }
        self.jump_with(plan.frequency, plan.mode);
        if self.receiver().is_none_or(|r| r.frequency != goal) {
            return Err("the radio cannot tune to it".into());
        }
        let device = self.current().ok_or("no radio is connected")?.device;
        for index in wanted {
            self.start_recording(*index);
        }
        self.schedule.begun.push(plan.clone());
        self.schedule.job = Some(Job {
            plan: plan.clone(),
            device,
            made: wanted.to_vec(),
            before,
        });
        self.say(format!(
            "Recording {} until {} UTC",
            plan.what(),
            &clock_at(plan.end())[..5]
        ));
        Ok(())
    }

    /// Ends the recording and puts the receiver back, unless somebody has tuned away meanwhile.
    fn end_scheduled(&mut self) {
        let Some(job) = self.schedule.job.take() else {
            return;
        };
        for index in job.made {
            if self.recording[index] == Some(job.device) {
                self.stop_recording(index);
            }
        }
        let goal = (self.at_radio(job.plan.frequency), job.plan.mode);
        let runs = self.radio(job.device).is_some_and(|r| r.running);
        if is_over(now(), job.plan.end(), runs) {
            self.schedule.done.push(job.plan);
        }
        let rx = self.receivers.iter().find(|r| r.id == job.before.receiver);
        if rx.is_some_and(|r| (r.frequency, r.mode) == goal) {
            self.at(At::On(Screen::Receive), |s| s.return_receiver(&job.before));
        }
    }

    /// How this receiver was before the recording that has it now.
    pub fn schedule_borrowed(&self, rx: &Receiver) -> Option<&Stay> {
        let job = self.schedule.job.as_ref()?;
        let goal = (self.at_radio(job.plan.frequency), job.plan.mode);
        (job.before.receiver == rx.id && (rx.frequency, rx.mode) == goal).then_some(&job.before)
    }

    /// The window with the times.
    pub fn schedule_list(&self, cx: &mut Context<Self>) -> Div {
        let plans = self.plans();
        let none = plans.is_empty();
        let running = self.schedule.job.as_ref().map(|j| &j.plan);
        let lines = plans.iter().enumerate().map(|(i, plan)| {
            let gone = plan.clone();
            let cell = |width: f32, text: String| div().w(px(width)).flex_none().child(text);
            let last = match Some(plan) == running {
                true => "Recording now",
                false => plan.repeat,
            };
            row()
                .flex_none()
                .when(!phone(), |d| d.h(px(34.0)))
                .when(phone(), |d| d.flex_wrap().py(px(6.0)))
                .gap(px(10.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .whitespace_nowrap()
                .child(cell(152.0, plan.when()))
                .child(cell(58.0, format!("{} min", plan.minutes)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(either(130.0, 0.0)))
                        .truncate()
                        .child(plan.what()),
                )
                .child(cell(66.0, plan.record.into()))
                .child(cell(98.0, last.into()))
                .child(
                    button(("delete plan", i), "Delete", false)
                        .flex_none()
                        .on_click(Self::act(cx, move |s| s.delete_plan(&gone))),
                )
        });
        let lines: Vec<_> = lines.collect();
        let mut field = |label: &'static str, name: &'static str, width: f32| {
            column()
                .w(px(width))
                .child(
                    self.label(label, name, cx)
                        .text_color(rgb(hue().text_dim))
                        .h(px(20.0)),
                )
                .child(self.field(name, "", cx))
        };
        let fields = [
            field("Date, UTC", DATE, 118.0),
            field("Start, UTC", START, 90.0),
            field("Minutes", LENGTH, 90.0),
            field("MHz", FREQUENCY, 130.0),
        ];
        let choices = [("Mode", MODE), ("Record", RECORD), ("Repeat", REPEAT)];
        let choices = choices.map(|(label, key)| {
            let chosen = self.option(key);
            let buttons: Vec<_> = Self::entries(key)
                .into_iter()
                .map(|o| {
                    button(
                        (key, o.len() * 100 + o.as_bytes()[0] as usize),
                        o,
                        chosen == o,
                    )
                    .on_click(Self::act(cx, move |s| s.set_option(key, o)))
                })
                .collect();
            row()
                .when(phone(), |d| d.flex_wrap())
                .gap(px(5.0))
                .child(self.label(label, key, cx).w(px(90.0)).flex_none())
                .children(buttons)
        });
        column()
            .px(px(14.0))
            .py(px(10.0))
            .gap(px(10.0))
            .child(
                self.scrolls(
                    "plans",
                    column()
                        .id("plans")
                        .max_h(px(238.0))
                        .overflow_y_scroll()
                        .children(lines)
                        .when(none, |d| d.child(dim("Nothing is planned yet."))),
                    cx,
                ),
            )
            .child(row().when(phone(), |d| d.flex_wrap()).items_end().gap(px(10.0)).children(fields))
            .children(choices)
            .child(
                row()
                    .gap(px(14.0))
                    .justify_between()
                    .child(div().flex_1().min_w_0().child(dim(format!(
                        "It is {} UTC. The app has to run and a radio has to be connected. The receiver of the Receive screen is \
                         tuned when the time comes, and goes back afterwards.",
                        &clock()[..5]
                    ))))
                    .child(
                        button("add plan", "Add", true)
                            .flex_none()
                            .on_click(Self::act(cx, Self::add_typed_plan)),
                    ),
            )
    }

    /// For the settings.
    pub fn schedule_words(&self) -> String {
        match self.plans().first() {
            Some(next) => format!("{}, {}", next.when(), next.what()),
            None => "Nothing planned".into(),
        }
    }

    /// For other programs.
    pub fn schedule_state(&self) -> Value {
        let running = self.schedule.job.as_ref().map(|j| &j.plan);
        let plans = self.plans();
        let plans = plans.iter().enumerate().map(|(i, p)| {
            json!({
                "number": i,
                "date": date_at(p.start),
                "time": &clock_at(p.start)[..5],
                "minutes": p.minutes,
                "frequency_hz": p.frequency,
                "mode": p.mode.label(),
                "record": p.record,
                "repeat": p.repeat,
                "recording_now": Some(p) == running,
            })
        });
        plans.collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn schedule_command(
        &mut self,
        action: Option<&str>,
        number: Option<usize>,
        (date, time): (Option<String>, Option<String>),
        minutes: Option<usize>,
        frequency: Option<f64>,
        mode: Option<Mode>,
        record: Option<String>,
        repeat: Option<String>,
    ) -> Result<Value, String> {
        let one = |given: Option<String>, all: &'static [&'static str]| match given {
            Some(name) => known(all, name.trim())
                .ok_or(format!("\"{name}\" is not one of {}", all.join(", "))),
            None => Ok(all[0]),
        };
        match action {
            None | Some("list") => {}
            Some("add") => {
                let tuned = self.receiver().map(|r| (self.on_air(r), r.mode));
                let plan = Plan {
                    start: moment(
                        &date.unwrap_or_else(crate::station::date),
                        &time.ok_or("add needs the time")?,
                    )?,
                    minutes: minutes.map_or(60, |m| u32::try_from(m).unwrap_or(u32::MAX)),
                    frequency: frequency
                        .or(tuned.map(|t| t.0))
                        .ok_or("There is no receiver, so frequency_hz is needed")?
                        .round(),
                    mode: mode
                        .or(tuned.map(|t| t.1))
                        .ok_or("There is no receiver, so mode is needed")?,
                    record: one(record, RECORD_CHOICES)?,
                    repeat: one(repeat, REPEATS)?,
                };
                self.add_plan(plan)?;
            }
            Some("delete") => {
                let number = number.ok_or("delete needs the number from the list")?;
                let plan = self.plans().get(number).cloned();
                self.delete_plan(&plan.ok_or(format!("There is no recording {number}"))?);
            }
            Some(_) => return Err("action must be list, add or delete".into()),
        }
        Ok(json!({ "schedule": self.schedule_state() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(start: f64, repeat: &'static str) -> Plan {
        Plan {
            start,
            minutes: 30,
            frequency: 145.5e6,
            mode: Mode::Nfm,
            record: "Sound",
            repeat,
        }
    }

    #[test]
    fn understands_dates_and_times() {
        assert_eq!(moment("1970-01-01", "00:00"), Ok(0.0));
        assert_eq!(moment("2026-12-24", "04:05"), Ok(1_798_085_100.0));
        let leap = moment("2028-02-29", "23:59").unwrap();
        assert_eq!(
            (date_at(leap).as_str(), &clock_at(leap)[..5]),
            ("2028-02-29", "23:59")
        );
        for (date, time) in [
            ("2026-02-29", "10:00"),
            ("2026-13-01", "10:00"),
            ("24.12.2026", "10:00"),
            ("2026-12-24", "24:00"),
            ("2026-12-24", "7"),
            ("", ""),
        ] {
            assert!(moment(date, time).is_err(), "{date} {time}");
        }
    }

    #[test]
    fn plans_survive_a_restart() {
        let plans = [
            plan(2_000_000_000.0, "Once"),
            plan(2_000_100_000.0, "Weekly"),
        ];
        let text = plans.each_ref().map(Plan::write).join(" ");
        assert_eq!(read(&text), plans);
        assert_eq!(
            read("1/2 x 5/0/1/NFM/Sound/Once inf/5/1/NFM/Sound/Once"),
            []
        );
    }

    #[test]
    fn comes_again_at_the_same_time() {
        let start = 2_000_000_000.0;
        assert_eq!(plan(start, "Once").next(start + 1800.0), None);
        let daily = plan(start, "Daily");
        assert_eq!(daily.next(start + 1800.0).unwrap().start, start + DAY);
        // The app was closed for some days, and is opened in the middle of it.
        let next = daily.next(start + 3.0 * DAY + 60.0).unwrap();
        assert_eq!(next.start, start + 3.0 * DAY);
        let weekly = plan(start, "Weekly").next(start + 1800.0).unwrap();
        assert_eq!(weekly.start, start + 7.0 * DAY);
    }
}
