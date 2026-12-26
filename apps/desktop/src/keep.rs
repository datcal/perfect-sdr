// SPDX-License-Identifier: MPL-2.0

//! Which switches, options, sliders and texts are the same after a restart.
//!
//! Only what differs from the start is written, so a later version can choose better starting values for the rest.
//! Every switch and option takes part by itself; the lists here name those that must not.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::cards;
use crate::catalog;
use crate::commands::{LAYOUTS, SLIDERS, switches};
use crate::layouts;
use crate::orbit::SATELLITES;
use crate::own;
use crate::panels::CHOICES;
use crate::qo100;
use crate::schedule;
use crate::station::*;
use crate::sync;
use crate::tablet::quick_log;
use crate::themes;

/// Switches that start the same way every time, so that nothing is recorded or opened to others by itself.
const NEVER: [&str; 5] = [
    qo100::AIM,
    "Record audio",
    "Record spectrum",
    "Repeat",
    "Control through MCP",
];

/// What has a place of its own in the settings file.
const ELSEWHERE: [&str; 5] = [
    "Peak hold",
    "Signal names",
    "Show info buttons",
    "Colors",
    "Theme",
];

/// Filters of the logbook, which would hide contacts after a start, and what was looked for.
const PASSING: [&str; 14] = [
    crate::address::FIND,
    crate::shared::FIND,
    quick_log::LINE,
    quick_log::TYPED,
    catalog::FIND,
    "Search",
    "Band",
    "Contact mode",
    "Card state",
    own::LOGGED_AS,
    own::NEW,
    own::OF_CONTACT,
    crate::records::PILE,
    "Group",
];

const STEP: &str = "Step, kHz";
const LAYOUT: &str = "Layout";
const FOLLOWED: &str = "Followed satellite";

fn is_kept(name: &str) -> bool {
    let view = VIEW_OPTIONS.iter().chain(&VIEW_SWITCHES);
    let mut others = NEVER.iter().chain(&ELSEWHERE).chain(&PASSING).chain(view);
    !others.any(|o| *o == name)
        && !FORM.contains(&name)
        && !cards::TYPED.contains(&name)
        && !ADDRESSES.contains(&name)
        && ![crate::phone::NEW, crate::phone::PORT].contains(&name)
        && !sync::SECRETS.contains(&name)
        && name != layouts::NAME
        && name != schedule::MODE
        && !schedule::FIELDS.contains(&name)
        && name != "Moment in the pass"
}

/// The controls as they are right after the start.
#[derive(Default)]
pub struct Defaults {
    on: HashSet<&'static str>,
    options: HashMap<&'static str, &'static str>,
    texts: HashMap<&'static str, String>,
    sliders: Vec<f32>,
    step: f64,
}

impl Defaults {
    pub fn option(&self, name: &str) -> Option<&'static str> {
        self.options.get(name).copied()
    }
}

/// The switches a settings file changes. A file that says anything else is not obeyed.
fn kept_switches(set: &BTreeMap<String, String>) -> Vec<(&'static str, bool)> {
    switches()
        .filter(|name| is_kept(name))
        .filter_map(|name| Some((name, set.get(name)?.parse().ok()?)))
        .collect()
}

impl Station {
    pub fn defaults(&self) -> Defaults {
        Defaults {
            on: self.on.clone(),
            options: self.options.clone(),
            texts: self.texts.clone(),
            sliders: SLIDERS.iter().map(|s| self.value(s.1)).collect(),
            step: self.step,
        }
    }

    /// Sets the controls as they were when the app was closed. What the file says wrong is left out.
    pub fn restore(&mut self) {
        self.learn_satellites();
        let set = self.config.set.clone();
        for (name, on) in kept_switches(&set) {
            if on {
                self.on.insert(name);
            } else {
                self.on.remove(name);
            }
        }
        let number = |name: &str| set.get(name)?.parse::<f64>().ok();
        for (name, value) in set.iter().filter(|s| is_kept(s.0)) {
            if let Some(option) = self.options.keys().copied().find(|o| o == name) {
                // The design can be on another device only. Its name stays until there is another choice.
                if option == cards::DESIGN {
                    self.options.insert(option, themes::keep(value));
                } else if let Some(value) = Self::entries(option).into_iter().find(|e| e == value) {
                    self.options.insert(option, value);
                }
            } else if let Some(text) = self.texts.keys().copied().find(|t| t == name) {
                self.texts.insert(text, value.clone());
            } else if let Some((name, labels)) = CHOICES.iter().find(|c| c.0 == name)
                && let Some(chosen) = labels.iter().position(|l| l == value)
            {
                self.choices.insert(name, chosen);
            }
        }
        for (name, slider) in SLIDERS.into_iter().filter(|s| is_kept(s.0)) {
            if let Some(value) = number(name).filter(|v| (0.0..=100.0).contains(v)) {
                self.set_value(slider, value as f32);
            }
        }
        if let Some(step) = number(STEP).filter(|s| (0.01..=1000.0).contains(s)) {
            self.step = step * 1e3;
        }
        if let Some(layout) = LAYOUTS
            .iter()
            .find(|l| set.get(LAYOUT).is_some_and(|k| k == l.0))
        {
            self.layout = layout.1;
        }
        let followed = |name: &String| SATELLITES.iter().position(|s| s.name == name);
        if let Some(satellite) = set.get(FOLLOWED).and_then(followed) {
            self.tracked = satellite;
        }
        self.learn_callsigns();
    }

    /// Sets one of them while the app runs, because it was changed on another device; `None` is the first state.
    pub fn set_control(&mut self, name: &str, value: Option<&str>) {
        if Self::is_satellite_line(name) {
            match value {
                Some(value) => _ = self.config.set.insert(name.into(), value.into()),
                None => _ = self.config.set.remove(name),
            }
            self.learn_satellites();
            return;
        }
        // They are taken over together, once all news are there.
        if own::is_line(name) {
            match value {
                Some(value) => _ = self.config.set.insert(name.into(), value.into()),
                None => _ = self.config.set.remove(name),
            }
            return;
        }
        if !is_kept(name) {
            return;
        }
        if let Some(switch) = switches().find(|s| *s == name) {
            let usual = self.defaults.on.contains(switch);
            if value.and_then(|v| v.parse().ok()).unwrap_or(usual) {
                self.on.insert(switch);
            } else {
                self.on.remove(switch);
            }
        } else if let Some(usual) = self.defaults.option(name) {
            let option = self.options.keys().copied().find(|o| *o == name);
            let entry = match name {
                cards::DESIGN => value.map(themes::keep),
                _ => Self::entries(name).into_iter().find(|e| Some(*e) == value),
            };
            if let Some(option) = option {
                self.options.insert(option, entry.unwrap_or(usual));
            }
        } else if let Some((&text, first)) = self.defaults.texts.get_key_value(name) {
            let value = value.unwrap_or(first).to_string();
            self.texts.insert(text, value);
        } else if let Some((name, labels)) = CHOICES.iter().find(|c| c.0 == name) {
            let chosen = labels.iter().position(|l| Some(*l) == value);
            self.choices.insert(name, chosen.unwrap_or(0));
        }
    }

    /// Notes the controls in the settings.
    pub fn note_controls(&mut self) {
        self.note_callsigns();
        let start = &self.defaults;
        let mut now: Vec<(&'static str, Option<String>)> = Vec::new();
        for name in switches() {
            let on = self.on.contains(name);
            now.push((
                name,
                (on != start.on.contains(name)).then(|| on.to_string()),
            ));
        }
        for (&name, value) in &self.options {
            let changed = start.options.get(name) != Some(value);
            now.push((name, changed.then(|| value.to_string())));
        }
        for (&name, first) in &start.texts {
            let text = self.text(name).trim();
            now.push((name, (text != first).then(|| text.to_string())));
        }
        for ((name, slider), first) in SLIDERS.into_iter().zip(&start.sliders) {
            let value = self.value(slider);
            now.push((name, (value != *first).then(|| value.to_string())));
        }
        for (name, labels) in CHOICES {
            let chosen = labels.get(self.choice(name)).filter(|l| **l != labels[0]);
            now.push((name, chosen.map(|l| l.to_string())));
        }
        let step = (self.step != start.step).then(|| (self.step / 1e3).to_string());
        now.push((STEP, step));
        let layout = LAYOUTS.iter().find(|l| l.1 == self.lasting_layout());
        let layout = layout.filter(|l| l.1 != Layout::Stacked);
        now.push((LAYOUT, layout.map(|l| l.0.to_string())));
        let followed = (self.tracked != 0).then(|| SATELLITES[self.tracked].name.to_string());
        now.push((FOLLOWED, followed));
        // Names this version does not know, perhaps from a later one, stay as they are.
        for (name, value) in now.into_iter().filter(|n| is_kept(n.0)) {
            match value {
                Some(value) => _ = self.config.set.insert(name.into(), value),
                None => _ = self.config.set.remove(name),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_cannot_start_a_recording() {
        let set = switches()
            .map(|name| (name.to_string(), "true".to_string()))
            .collect();
        let kept = kept_switches(&set);
        assert!(kept.contains(&("Blanker", true)));
        for never in NEVER {
            assert!(
                switches().any(|s| s == never),
                "{never} has another name now"
            );
            assert!(kept.iter().all(|k| k.0 != never), "{never}");
        }
    }

    #[test]
    fn nothing_has_two_meanings() {
        let mut names: Vec<&str> = switches().chain(SLIDERS.map(|s| s.0)).collect();
        names.extend(CHOICES.iter().map(|c| c.0));
        names.extend([STEP, LAYOUT, FOLLOWED]);
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }
}
