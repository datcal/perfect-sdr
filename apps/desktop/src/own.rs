// SPDX-License-Identifier: MPL-2.0

//! The own callsigns: many people have one for each country, or one more for a club. Each has its own place, and one
//! of them is in use.
//!
//! What belongs to the one in use is in the usual texts, such as "Callsign" and "Grid locator", so nothing else in the
//! app has to know that there are several. The settings have a line for each of them, but only if there is a second one.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use gpui::{Context, Div, div, prelude::*, px, rgb};
use perfect_sdr_logbook::{capitals, is_call};
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::cards::OWN;
use crate::logbook::distance;
use crate::records::{Ask, Contact};
use crate::station::*;
use crate::theme::*;
use crate::themes;

/// The list of them in the settings, and the one that opens to change to another.
pub const LIST: &str = "My callsigns";
/// Where another one is typed.
pub const NEW: &str = "New callsign";
/// The filter of the logbook.
pub const LOGGED_AS: &str = "Logged as";
/// The one of the contact that is being changed.
pub const OF_CONTACT: &str = "Callsign of the contact";
/// What the settings page is told if there are several.
pub const SEVERAL: &str = "several";

/// Begins the names of their lines in the settings. The rest is the id.
const LINE: &str = "Own callsign ";
/// The line with the id of the one in use.
const USED: &str = "Callsign in use";
/// The id of the one that was there before there were several. It is the same on all devices, so that two of them that
/// add another one at the same time do not have the first one twice.
const FIRST: &str = "0";

/// What each of them has for itself. The name of the person is the same for all.
const TEXTS: [&str; 6] = [
    "Callsign",
    "Grid locator",
    "Height, m",
    OWN[1].0,
    OWN[2].0,
    OWN[3].0,
];

/// An own callsign and what belongs to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    pub id: String,
    texts: BTreeMap<&'static str, String>,
}

impl Own {
    pub fn get(&self, name: &str) -> &str {
        self.texts.get(name).map_or("", String::as_str)
    }

    pub fn call(&self) -> &str {
        self.get("Callsign")
    }

    pub fn grid(&self) -> &str {
        self.get("Grid locator")
    }

    fn set(&mut self, name: &'static str, text: &str) {
        self.texts.insert(name, text.into());
    }

    /// The town and the locator, as far as they are known.
    pub fn place(&self) -> String {
        let parts = [self.get(OWN[1].0), self.grid()];
        let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        match parts.is_empty() {
            true => "No place yet".into(),
            false => parts.join(", "),
        }
    }

    fn read(id: &str, line: &str) -> Option<Self> {
        let line: Value = serde_json::from_str(line).ok()?;
        let line = line.as_object()?;
        let text = |name: &'static str| Some((name, line.get(name)?.as_str()?.to_string()));
        Some(Self {
            id: id.into(),
            texts: TEXTS.into_iter().filter_map(text).collect(),
        })
    }

    fn write(&self) -> String {
        let texts = self.texts.iter().filter(|t| !t.1.is_empty());
        json!(texts.collect::<BTreeMap<_, _>>()).to_string()
    }
}

/// Those that are kept beside the texts, only if there were ever several.
#[derive(Default)]
pub struct Owns {
    /// The oldest first. The one in use can be out of date here.
    list: Vec<Own>,
    used: String,
    /// What the logbook was filtered by without being asked. As long as nobody chooses something else, the filter
    /// follows the callsign in use.
    follows: &'static str,
}

/// No contact is selected, because there is none that fits.
const NONE: usize = usize::MAX;

thread_local! {
    /// The callsigns that the logbook can be filtered by.
    static LOGGED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// What can be chosen for [`LOGGED_AS`].
pub fn logged() -> Vec<&'static str> {
    let calls = LOGGED.with_borrow(Clone::clone);
    std::iter::once("All").chain(calls).collect()
}

/// The own callsign of a contact, if `first` is the one for contacts that do not say it.
pub fn made_as<'a>(c: &'a Contact, first: &'a str) -> &'a str {
    match c.own.as_str() {
        "" => first,
        own => own,
    }
}

/// Whether this line of the settings is about own callsigns.
pub fn is_line(name: &str) -> bool {
    name == USED || name.starts_with(LINE)
}

impl Station {
    /// The one in use, with what the settings say now.
    fn own_in_use(&self) -> Own {
        let id = match self.own.list.is_empty() {
            true => FIRST,
            false => &self.own.used,
        };
        Own {
            id: id.into(),
            texts: TEXTS
                .map(|name| (name, self.text(name).trim().into()))
                .into(),
        }
    }

    pub fn own_callsigns(&self) -> Vec<Own> {
        let used = self.own_in_use();
        if self.own.list.is_empty() {
            return Some(used)
                .filter(|o| !o.call().is_empty())
                .into_iter()
                .collect();
        }
        let mut all = self.own.list.clone();
        for own in &mut all {
            if own.id == used.id {
                *own = used.clone();
            }
        }
        all
    }

    pub fn has_several_callsigns(&self) -> bool {
        self.own.list.len() > 1
    }

    pub fn is_in_use(&self, own: &Own) -> bool {
        own.id == self.own_in_use().id
    }

    /// Takes over what the settings say, at the start and after another device has changed something.
    pub fn learn_callsigns(&mut self) {
        let set = &self.config.set;
        let line = |(name, line): (&String, &String)| Own::read(name.strip_prefix(LINE)?, line);
        let mut list: Vec<Own> = set.iter().filter_map(line).collect();
        list.sort_by_key(|o| (o.id.parse::<u64>().unwrap_or(u64::MAX), o.id.clone()));
        let used = set.get(USED);
        // It can have been deleted on another device at the same time.
        let used = list.iter().find(|o| Some(&o.id) == used).or(list.first());
        let used = used.cloned();
        let another = used.as_ref().map_or("", |o| &o.id) != self.own.used;
        self.own.list = list;
        if let Some(used) = used {
            self.take_callsign(&used);
        }
        self.list_logged();
        if another {
            self.follow_callsign();
        }
    }

    /// Writes them into the settings.
    pub fn note_callsigns(&mut self) {
        self.own.list = match self.own.list.is_empty() {
            true => return,
            false => self.own_callsigns(),
        };
        let set = &mut self.config.set;
        set.retain(|name, _| !is_line(name));
        set.insert(USED.into(), self.own.used.clone());
        for own in &self.own.list {
            set.insert(format!("{LINE}{}", own.id), own.write());
        }
    }

    fn take_callsign(&mut self, own: &Own) {
        self.own.used = own.id.clone();
        for name in TEXTS {
            self.texts.insert(name, own.get(name).into());
        }
        self.unsaved = true;
    }

    /// From now on new contacts, satellites and distances are for this one.
    pub fn use_callsign(&mut self, id: &str) {
        // What was typed for the one before belongs to that one.
        let all = self.own_callsigns();
        let Some(own) = all.iter().find(|o| o.id == id).cloned() else {
            return;
        };
        if self.is_in_use(&own) {
            return;
        }
        self.own.list = all;
        self.take_callsign(&own);
        self.list_logged();
        self.follow_callsign();
        self.say(format!("{} is in use now, {}", own.call(), own.place()));
    }

    /// Adds one and uses it. It begins with the place of the one before.
    pub fn add_callsign(&mut self, typed: &str) -> Result<String, String> {
        let call = capitals(typed.trim());
        if !is_call(&call) {
            return Err(match call.is_empty() {
                true => "Type a callsign first".into(),
                false => format!("{call} is no callsign"),
            });
        }
        let mut all = self.own_callsigns();
        if all.iter().any(|o| o.call() == call) {
            return Err(format!("{call} is one of your callsigns already"));
        }
        let mut new = self.own_in_use();
        new.set("Callsign", &call);
        if !all.is_empty() {
            let last = all.iter().filter_map(|o| o.id.parse::<u64>().ok()).max();
            // Also right if two are added in the same moment.
            let id = ((now() * 1e3) as u64).max(last.unwrap_or(0) + 1);
            new.id = id.to_string();
            all.push(new.clone());
            self.own.list = all;
        }
        self.take_callsign(&new);
        self.list_logged();
        self.follow_callsign();
        Ok(new.id)
    }

    /// The same with what was typed in the settings.
    pub fn add_typed_callsign(&mut self) {
        let typed = self.text(NEW).to_string();
        let result = self.add_callsign(&typed);
        let result = result.map(|_| {
            let call = self.text("Callsign");
            format!("{call} is added and in use now. Check the place that belongs to it")
        });
        if self.tell(result) {
            self.texts.insert(NEW, String::new());
        }
    }

    /// Takes one out of the list. Its contacts stay.
    pub fn remove_callsign(&mut self, id: &str) -> Result<String, String> {
        let mut all = self.own_callsigns();
        let place = all.iter().position(|o| o.id == id);
        let place = place.ok_or("There is no such callsign")?;
        if all.len() < 2 {
            return Err("This is your only callsign. Change it instead".into());
        }
        let gone = all.remove(place);
        let used = self.is_in_use(&gone);
        let next = all[0].clone();
        self.own.list = all;
        if used {
            self.take_callsign(&next);
        }
        self.unsaved = true;
        self.list_logged();
        if used || !self.has_several_callsigns() {
            self.follow_callsign();
        }
        Ok(format!("{} is out of the list", gone.call()))
    }

    /// Finds the callsigns by which the logbook can be filtered: the own ones, and others that are in it.
    pub fn list_logged(&mut self) {
        let own = self.own_callsigns();
        let own = own.iter().map(|o| capitals(o.call()));
        let mut calls: Vec<String> = Vec::new();
        let logged: BTreeSet<&String> = self.contacts.iter().map(|c| &c.own).collect();
        for call in own.chain(logged.into_iter().cloned()) {
            if !call.is_empty() && !calls.contains(&call) {
                calls.push(call);
            }
        }
        let calls: Vec<&'static str> = calls.iter().map(|c| themes::keep(c)).collect();
        let chosen = self.option(LOGGED_AS);
        let known = chosen == "All" || calls.contains(&chosen);
        LOGGED.set(calls);
        // The callsign in use can have been corrected. And with one that is gone the list would be empty, and nobody
        // would see why.
        if !known || (chosen != "All" && chosen == self.own.follows) {
            self.follow_callsign();
        }
        self.choose_shown();
    }

    /// The logbook and the cards show the contacts of the callsign in use, until somebody chooses otherwise there.
    fn follow_callsign(&mut self) {
        let call = capitals(self.text("Callsign").trim());
        let call = match self.has_several_callsigns() && !call.is_empty() {
            true => themes::keep(&call),
            false => "All",
        };
        self.own.follows = call;
        self.options.insert(LOGGED_AS, call);
        self.choose_shown();
    }

    /// Selects another contact if the one that was selected is of a callsign that is not shown. Its card would say
    /// the wrong callsign.
    pub fn choose_shown(&mut self) {
        let Some(only) = self.only_logged_as() else {
            if self.contact >= self.contacts.len() {
                self.contact = 0;
            }
            return;
        };
        let first = self.first_callsign();
        let fits = |c: &Contact| made_as(c, &first) == only;
        if !self.contacts.get(self.contact).is_some_and(fits) {
            self.contact = self.contacts.iter().position(fits).unwrap_or(NONE);
        }
    }

    /// The switch that shows only the contacts of one callsign or all: its label, whether it is on, and what it
    /// chooses.
    pub fn own_filter(&self) -> Option<(String, bool, &'static str)> {
        if !self.logs_several() {
            return None;
        }
        match self.only_logged_as() {
            Some(call) => Some((format!("Only {call}"), true, "All")),
            None => {
                let call = capitals(self.text("Callsign").trim());
                let call = LOGGED.with_borrow(|all| all.iter().copied().find(|c| *c == call))?;
                Some((format!("Only {call}"), false, call))
            }
        }
    }

    /// What is said if there is no contact at all with the callsign that is chosen.
    pub fn none_as(&self) -> Option<String> {
        let only = self.only_logged_as()?;
        let first = self.first_callsign();
        if self.contacts.iter().any(|c| made_as(c, &first) == only) {
            return None;
        }
        Some(format!(
            "No contacts as {only} yet. Those of your other callsigns are still there."
        ))
    }

    /// Whether there is something to filter.
    pub fn logs_several(&self) -> bool {
        LOGGED.with_borrow(Vec::len) > 1
    }

    /// The callsign that is chosen in the filter.
    pub fn only_logged_as(&self) -> Option<&'static str> {
        Some(self.option(LOGGED_AS)).filter(|c| *c != "All")
    }

    // Contacts

    /// The one that was there before the others. Contacts that do not say with which callsign they were made count
    /// as its contacts.
    pub fn first_callsign(&self) -> String {
        let first = self.own_callsigns().into_iter().next();
        first.map_or(String::new(), |o| capitals(o.call()))
    }

    /// The own station as it was in this contact, for the card.
    pub fn station_of(&self, c: &Contact) -> Own {
        let used = self.own_in_use();
        // An example is not in the logbook and has no id. It shows the callsign in use.
        let first = self.first_callsign();
        let made = match c.id.is_empty() {
            true => capitals(used.call()),
            false => made_as(c, &first).to_string(),
        };
        let mut own = if made == capitals(used.call()) {
            used
        } else {
            let all = self.own_callsigns();
            let same = all.into_iter().find(|o| capitals(o.call()) == made);
            // Of another one only that is known which is in the contact.
            same.unwrap_or_default()
        };
        if !c.own.is_empty() {
            own.set("Callsign", &c.own);
        }
        if !c.own_grid.is_empty() {
            let square = |grid: &str| grid.get(..4).map(str::to_uppercase);
            // The town would be a wrong one.
            if square(&c.own_grid) != square(own.grid()) {
                own.set(OWN[1].0, "");
            }
            own.set("Grid locator", &c.own_grid);
        }
        own
    }

    /// Where the own station was in this contact.
    pub fn home_of(&self, c: &Contact) -> Option<Location> {
        Location::from_grid(&c.own_grid)
            .or_else(|| Location::from_grid(self.station_of(c).grid()))
            .or(self.sky.home())
    }

    /// Distance of a contact in km.
    pub fn km_of(&self, c: &Contact) -> Option<f64> {
        distance(&c.grid, self.home_of(c)?)
    }

    /// The callsigns that a contact in the fields can have, and which one it has. Empty if there is no choice.
    pub fn form_callsigns(&self) -> Vec<(String, bool)> {
        let chosen = match self.changing {
            Some(_) => self.text(OF_CONTACT),
            None => self.text("Callsign").trim(),
        };
        let own = self.own_callsigns();
        let mut calls: Vec<String> = own.iter().map(|o| capitals(o.call())).collect();
        if !chosen.is_empty() && !calls.iter().any(|c| c == chosen) {
            calls.push(chosen.into());
        }
        calls.retain(|c| !c.is_empty());
        if calls.len() < 2 {
            return Vec::new();
        }
        let is_chosen = |call: String| {
            let on = call == chosen;
            (call, on)
        };
        calls.into_iter().map(is_chosen).collect()
    }

    pub fn choose_form_callsign(&mut self, call: &str) {
        if self.changing.is_some() {
            self.texts.insert(OF_CONTACT, call.into());
            return;
        }
        let all = self.own_callsigns();
        if let Some(own) = all.iter().find(|o| capitals(o.call()) == call) {
            self.use_callsign(&own.id);
        }
    }

    /// The locator that belongs to an own callsign.
    pub fn grid_of_own(&self, call: &str) -> Option<String> {
        let all = self.own_callsigns();
        let own = all.iter().find(|o| capitals(o.call()) == call)?;
        Some(own.grid().into())
    }

    // On the screen

    /// All of them with a click to change, and a field for another one.
    pub fn callsign_list(&self, cx: &mut Context<Self>) -> Div {
        let several = self.has_several_callsigns();
        let all = self.own_callsigns();
        let lines = all.iter().filter(|_| several).enumerate().map(|(i, own)| {
            let on = self.is_in_use(own);
            let (id, gone) = (own.id.clone(), own.id.clone());
            let (back, strong, soft) = match on {
                true => (hue().selected, hue().selected_text, hue().selected_text),
                false => (hue().button, hue().text_strong, hue().text_soft),
            };
            let call = match own.call() {
                "" => "No callsign",
                call => call,
            };
            let trash = row()
                .id(("remove callsign", i))
                .flex_none()
                .justify_center()
                .size(px(tap(34.0)))
                .child(icon("trash", 17.0, soft))
                .on_click(Self::act(cx, move |s| {
                    s.ask(Ask::RemoveCallsign(gone.clone()))
                }));
            row()
                .id(("own callsign", i))
                .w_full()
                .min_h(px(tap(44.0)))
                .pl(px(16.0))
                .pr(px(6.0))
                .gap(px(14.0))
                .rounded(px(9.0))
                .cursor_pointer()
                .bg(rgb(back))
                .text_color(rgb(soft))
                .child(bold(call.to_string()).flex_none().text_color(rgb(strong)))
                .child(div().flex_1().min_w_0().truncate().child(own.place()))
                .children(on.then(|| div().flex_none().child("In use")))
                .child(trash)
                .on_click(Self::act(cx, move |s| s.use_callsign(&id)))
        });
        let lines: Vec<_> = lines.collect();
        let add = button("add callsign", "Add", false)
            .flex_none()
            .on_click(Self::act(cx, Self::add_typed_callsign));
        column().w_full().gap(px(8.0)).children(lines).child(
            row()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().child(self.field(
                    NEW,
                    "Another callsign, such as DL/Q1ABC",
                    cx,
                )))
                .child(add),
        )
    }

    // For other programs

    pub fn callsigns_state(&self) -> Value {
        let own = |o: Own| {
            json!({
                "id": o.id, "callsign": o.call(), "grid": o.grid(), "height_m": o.get("Height, m"),
                "city_and_country": o.get(OWN[1].0), "power": o.get(OWN[2].0), "antenna": o.get(OWN[3].0),
                "in_use": self.is_in_use(&o),
            })
        };
        self.own_callsigns().into_iter().map(own).collect()
    }

    /// The id of the one with this callsign.
    pub fn own_named(&self, call: &str) -> Result<String, String> {
        let call = capitals(call.trim());
        let all = self.own_callsigns();
        let own = all.iter().find(|o| capitals(o.call()) == call);
        own.map(|o| o.id.clone())
            .ok_or_else(|| format!("{call} is none of the own callsigns"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_settings_comes_back() {
        let mut own = Own {
            id: "7".into(),
            ..Own::default()
        };
        own.set("Callsign", "DL/Q1ABC");
        own.set("Grid locator", "JO62");
        assert_eq!(Own::read("7", &own.write()), Some(own.clone()));
        assert_eq!(own.place(), "JO62");
        assert_eq!(Own::read("7", "no line"), None);
        // One from a later version can say more.
        let more = r#"{"Callsign": "Q1ABC", "Club": true}"#;
        assert_eq!(Own::read("7", more).unwrap().call(), "Q1ABC");
    }
}
