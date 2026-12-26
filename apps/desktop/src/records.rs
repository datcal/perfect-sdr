// SPDX-License-Identifier: MPL-2.0

//! The contacts and memories of the person: reading them from the disk, changing them, and files for other programs.
//!
//! What is on the screen is a copy that is made again after every change. A change counts only once it is on the
//! disk; if that fails the person is told, and what they typed stays in the fields.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::Context;
#[cfg(not(target_os = "ios"))]
use gpui::PathPromptOptions;
use std::collections::BTreeMap;

use perfect_sdr_logbook::{Card, Contact as Entry, Fields, Store, adif, new_id};

use crate::card::{Design, Facts};
use crate::files::{self, Folder};
use crate::own::{OF_CONTACT, made_as};
use crate::panels::GROUPS;
use crate::station::*;
use crate::{config, print};

/// A contact as the screens show it.
#[derive(Clone, Default)]
pub struct Contact {
    pub id: String,
    /// Year, month and day.
    pub date: String,
    pub time: String,
    pub call: String,
    pub name: String,
    pub band: String,
    pub mhz: String,
    pub mode: String,
    pub sent: String,
    pub received: String,
    pub grid: String,
    pub satellite: String,
    /// The own callsign and place at that time, in capital letters.
    pub own: String,
    pub own_grid: String,
    pub comment: String,
    /// State of the card: "Make card", "Sent", "Received" or "No card".
    pub card: &'static str,
    pub card_sent: bool,
    pub shortwave: bool,
    pub ssb: bool,
    /// With seconds, so that two contacts in one minute stand in the right order.
    pub moment: String,
    /// What the search looks through, in capital letters.
    pub words: String,
}

impl Contact {
    fn new(id: &str, fields: &Fields) -> Self {
        let entry = Entry {
            fields: fields.clone(),
        };
        let text = |name: &str| entry.get(name).to_string();
        let mut contact = Self {
            id: id.into(),
            date: entry.date(),
            time: entry.time(),
            call: text("CALL"),
            name: text("NAME"),
            band: entry.band(),
            mhz: entry.mhz(),
            mode: entry.mode().into(),
            sent: text("RST_SENT"),
            received: text("RST_RCVD"),
            grid: text("GRIDSQUARE").to_uppercase(),
            satellite: text("SAT_NAME"),
            own: text("STATION_CALLSIGN").to_uppercase(),
            own_grid: text("MY_GRIDSQUARE").to_uppercase(),
            comment: text("COMMENT"),
            card: entry.card().label(),
            card_sent: entry.card_sent(),
            shortwave: entry.is_shortwave(),
            ssb: entry.is_ssb(),
            moment: format!("{} {}", entry.date(), entry.get("TIME_ON")),
            words: String::new(),
        };
        let c = &contact;
        contact.words = [&c.call, &c.name, &c.grid, &c.satellite, &c.comment]
            .map(|t| t.to_uppercase())
            .join(" ");
        contact
    }
}

/// A saved frequency.
#[derive(Clone)]
pub struct Memory {
    pub id: String,
    pub name: String,
    pub frequency: f64,
    pub mode: Mode,
    pub group: String,
}

impl Memory {
    /// With its place in the list.
    fn read(id: &str, fields: &Fields) -> Option<(u64, Self)> {
        let text = |name: &str| fields.get(name).map_or("", String::as_str);
        let frequency = text("FREQUENCY_HZ").parse::<f64>().ok();
        let memory = Self {
            id: id.into(),
            name: text("NAME").into(),
            frequency: frequency.filter(|hz| hz.is_finite() && *hz > 0.0)?,
            mode: Mode::ALL.into_iter().find(|m| m.label() == text("MODE"))?,
            group: text("GROUP").into(),
        };
        Some((text("ORDER").parse().unwrap_or(u64::MAX), memory))
    }

    fn fields(&self, order: u64) -> Fields {
        [
            ("NAME", self.name.clone()),
            ("FREQUENCY_HZ", self.frequency.to_string()),
            ("MODE", self.mode.label().into()),
            ("GROUP", self.group.clone()),
            ("ORDER", order.to_string()),
        ]
        .map(|(name, text)| (name.to_string(), text))
        .into()
    }
}

/// Useful frequencies for the first start. They have fixed ids, so that they are not there twice when two devices
/// share their memories one day.
fn first_memories() -> Vec<(String, Fields)> {
    [
        ("iss-voice", "ISS voice", 145.8e6, Mode::Nfm, "Satellites"),
        (
            "iss-repeater",
            "ISS repeater",
            437.8e6,
            Mode::Nfm,
            "Satellites",
        ),
        ("so-50", "SO-50", 436.795e6, Mode::Nfm, "Satellites"),
        (
            "2-m-calling",
            "2 m calling",
            145.5e6,
            Mode::Nfm,
            "Repeaters",
        ),
        (
            "70-cm-calling",
            "70 cm calling",
            433.5e6,
            Mode::Nfm,
            "Repeaters",
        ),
        ("iss-aprs", "ISS APRS", 145.825e6, Mode::Nfm, "Satellites"),
        (
            "meteor-m2-4",
            "Meteor-M2 4",
            137.9e6,
            Mode::Nfm,
            "Satellites",
        ),
        ("air-emergency", "Air emergency", 121.5e6, Mode::Am, "Other"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (id, name, frequency, mode, group))| {
        let memory = Memory {
            id: format!("start-{id}"),
            name: name.into(),
            frequency,
            mode,
            group: group.into(),
        };
        (memory.id.clone(), memory.fields(i as u64))
    })
    .collect()
}

/// A store, or why it cannot be used.
type Kept = Result<Store, String>;

fn open(name: &str, device: &str) -> Kept {
    let folder = config::folder()
        .ok_or("There is no home folder")?
        .join(name);
    Store::open(folder.clone(), device)
        .map_err(|e| format!("Cannot read {}: {e}", folder.display()))
}

fn change(
    kept: &mut Kept,
    run: impl FnOnce(&mut Store) -> std::io::Result<()>,
) -> Result<(), String> {
    let store = kept.as_mut().map_err(|e| e.clone())?;
    run(store).map_err(|e| format!("Not saved: {e}"))
}

pub struct Records {
    device: String,
    contacts: Kept,
    memories: Kept,
    /// Settings that are the same on all devices, each with its name as id.
    settings: Kept,
    /// Own designs of QSL cards for the other devices, and their pictures.
    designs: Kept,
    /// Another device has changed them.
    new_designs: bool,
}

impl Records {
    pub fn open(device: &str) -> Self {
        let mut memories = open("memories", device);
        if let Ok(store) = &mut memories
            && store.is_new()
            && let Err(e) = store.put_first(first_memories())
        {
            log::error!(target: "files", "Cannot save the first memories: {e}");
        }
        Self {
            device: device.into(),
            contacts: open("logbook", device),
            settings: open("settings", device),
            designs: open("designs", device),
            new_designs: false,
            memories,
        }
    }

    /// What is wrong with the logbook, if anything.
    pub fn problem(&self) -> Option<String> {
        match &self.contacts {
            Err(e) => Some(e.clone()),
            Ok(store) if store.damaged > 0 => Some(format!(
                "{} left out",
                plural(store.damaged, "damaged line")
            )),
            Ok(_) => None,
        }
    }

    /// Whether any device has ever shared settings.
    pub fn knows_settings(&self) -> bool {
        self.settings.as_ref().is_ok_and(|s| !s.is_new())
    }

    /// Whether this setting was ever shared, also if it is back in its first state now.
    pub fn knows_setting(&self, name: &str) -> bool {
        self.settings.as_ref().is_ok_and(|s| s.knows(name))
    }

    pub fn settings(&self) -> BTreeMap<String, String> {
        let value = |(id, fields): (&str, &Fields)| {
            // Without a value the text was cleared.
            let value = fields.get("VALUE").cloned().unwrap_or_default();
            (id.to_string(), value)
        };
        self.settings
            .iter()
            .flat_map(|s| s.all().map(value))
            .collect()
    }

    /// Shares these settings; those without a value are back in their first state.
    pub fn save_settings(&mut self, changes: &[(String, Option<String>)]) -> Result<(), String> {
        let mut new = Vec::new();
        let mut gone = Vec::new();
        for (name, value) in changes {
            match value {
                Some(value) => new.push((
                    name.clone(),
                    Fields::from([("VALUE".into(), value.clone())]),
                )),
                None => gone.push(name.clone()),
            }
        }
        change(&mut self.settings, |s| {
            s.put(new)?;
            s.delete(&gone)
        })
    }

    /// Reads what came from other devices.
    pub fn look_at_designs(&mut self) {
        match &mut self.designs {
            Ok(store) => match store.refresh() {
                Ok(new) => self.new_designs |= new,
                Err(e) => log::error!(target: "files", "Cannot read the designs again: {e}"),
            },
            Err(_) => {
                self.designs = open("designs", &self.device);
                self.new_designs |= self.designs.is_ok();
            }
        }
    }

    /// The shared designs with their texts; `None` is one that was deleted.
    pub fn designs(&self) -> BTreeMap<String, Option<String>> {
        let store = self.designs.iter();
        let every = store.flat_map(Store::every);
        every
            .filter(|(id, _)| id.starts_with("design "))
            .map(|(id, fields)| (id.into(), fields.and_then(|f| f.get("DESIGN").cloned())))
            .collect()
    }

    pub fn design_picture(&self, name: &str) -> Option<String> {
        self.designs.as_ref().ok()?.get(name)?.get("DATA").cloned()
    }

    /// Shares a design. A picture that is already there is not written again.
    pub fn save_design(
        &mut self,
        id: &str,
        text: &str,
        pictures: BTreeMap<String, String>,
    ) -> Result<(), String> {
        change(&mut self.designs, |s| {
            let mut new: Vec<_> = pictures
                .into_iter()
                .filter(|(name, _)| s.get(name).is_none())
                .map(|(name, data)| (name, Fields::from([("DATA".into(), data)])))
                .collect();
            new.push((id.into(), Fields::from([("DESIGN".into(), text.into())])));
            s.put(new)
        })
    }

    pub fn delete_design(&mut self, id: &str) -> Result<(), String> {
        change(&mut self.designs, |s| s.delete(&[id.to_string()]))
    }

    /// Reads what other programs changed, and tries again what could not be read.
    fn refresh(&mut self) -> bool {
        let mut changed = false;
        for (name, kept) in [
            ("logbook", &mut self.contacts),
            ("memories", &mut self.memories),
            ("settings", &mut self.settings),
        ] {
            match kept {
                Ok(store) => match store.refresh() {
                    Ok(new) => changed |= new,
                    // What was read before is still right; the next try may work.
                    Err(e) => log::error!(target: "files", "Cannot read the {name} again: {e}"),
                },
                Err(_) => {
                    *kept = open(name, &self.device);
                    changed |= kept.is_ok();
                }
            }
        }
        changed
    }
}

/// Something that needs a window of the desktop to choose a file.
#[derive(Clone, Copy, PartialEq)]
pub enum FileWish {
    Import,
    Export,
    /// To play it.
    Recording,
    /// The folder that all devices share.
    SyncFolder,
    /// For the card editor.
    CardPicture,
}

/// What a question in the middle of the window is about.
#[derive(Clone, PartialEq)]
pub enum Ask {
    DeleteContact(String),
    DeleteMemory(String),
    DeleteRecording(PathBuf),
    DeleteCardDesign(String),
    RemoveCallsign(String),
    SaveCards,
    PrintCards,
    MarkCards,
}

/// Largest ADIF file that is read; a million contacts are less.
const LARGEST: u64 = 500 << 20;

/// Which contacts the screen for cards shows.
pub const PILE: &str = "Cards shown";

/// So many cards are drawn at once. More are hardly meant, for example after an import.
const MOST_CARDS: usize = 500;

/// Today as ADIF writes it.
fn today() -> String {
    date().replace('-', "")
}

fn plural(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

impl Station {
    pub fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), self.ticks));
    }

    /// Says how something went, and whether it did.
    pub fn tell(&mut self, result: Result<String, String>) -> bool {
        let fine = result.is_ok();
        if let Err(e) = &result {
            log::warn!(target: "app", "{e}");
        }
        // Long enough to read a path or a reason.
        self.notice = Some((result.unwrap_or_else(|e| e), self.ticks + 240));
        fine
    }

    /// Makes the lists for the screen again. The selected contact stays selected.
    pub fn list_records(&mut self) {
        let selected = self.contacts.get(self.contact).map(|c| c.id.clone());
        let mut contacts: Vec<Contact> = match &self.records.contacts {
            Ok(store) => store.all().map(|(id, f)| Contact::new(id, f)).collect(),
            Err(_) => Vec::new(),
        };
        contacts
            .sort_unstable_by(|a, b| (&b.moment, &b.call, &b.id).cmp(&(&a.moment, &a.call, &a.id)));
        self.contacts = contacts;
        self.contact = selected
            .and_then(|id| self.contacts.iter().position(|c| c.id == id))
            .unwrap_or(0);
        self.list_logged();
        let mut memories: Vec<(u64, Memory)> = match &self.records.memories {
            Ok(store) => store
                .all()
                .filter_map(|(id, f)| Memory::read(id, f))
                .collect(),
            Err(_) => Vec::new(),
        };
        memories.sort_by(|a, b| (a.0, &a.1.id).cmp(&(b.0, &b.1.id)));
        self.memories = memories.into_iter().map(|m| m.1).collect();
    }

    /// Another window of the app, or a service that copies files, may have changed something.
    pub fn follow_records(&mut self) {
        if self.records.refresh() {
            self.list_records();
        }
        self.records.look_at_designs();
        self.cards.changed |= std::mem::take(&mut self.records.new_designs);
    }

    // Contacts

    pub fn contact_by_id(&self, id: &str) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == id)
    }

    /// All fields of a contact, also those that no screen shows.
    pub fn entry(&self, id: &str) -> Option<Entry> {
        let fields = self.records.contacts.as_ref().ok()?.get(id)?.clone();
        Some(Entry { fields })
    }

    pub fn save_entry(&mut self, id: &str, entry: Entry) -> Result<(), String> {
        entry.check()?;
        change(&mut self.records.contacts, |s| {
            s.put(vec![(id.to_string(), entry.fields)])
        })?;
        self.list_records();
        self.contact = self
            .contacts
            .iter()
            .position(|c| c.id == id)
            .unwrap_or(self.contact);
        Ok(())
    }

    /// A contact that happens now, on the frequency of the selected receiver if there is one.
    pub fn new_entry(&self, call: &str) -> Entry {
        let mut entry = Entry::default();
        entry.set("CALL", &call.to_uppercase());
        entry.set("QSO_DATE", &today());
        entry.set("TIME_ON", &clock().replace(':', ""));
        if let Some(rx) = self.receiver() {
            entry.set_mode(rx.mode.label());
            entry.set_frequency(self.on_air(rx));
        }
        entry.set("STATION_CALLSIGN", &self.text("Callsign").to_uppercase());
        entry.set("MY_GRIDSQUARE", self.text("Grid locator"));
        entry
    }

    /// Adds the contact in the fields, or saves the one that is being changed.
    pub fn log_contact(&mut self) {
        let call = self.text("Call").trim().to_uppercase();
        if call.is_empty() {
            self.say("Type a callsign first");
            return;
        }
        let changed = self.changing.clone();
        let by_hand = self.types_frequency();
        let through = self.heard_through();
        if changed.is_none()
            && let Some(through) = through
            && self.text("Satellite").is_empty()
        {
            self.texts.insert("Satellite", through.into());
        }
        let entry = match &changed {
            Some(id) => self.entry(id).ok_or("This contact was deleted".to_string()),
            None => Ok(self.new_entry(&call)),
        };
        let result = entry.and_then(|mut entry| {
            entry.set("CALL", &call);
            for (field, name) in [
                ("Name", "NAME"),
                ("Grid", "GRIDSQUARE"),
                ("Comment", "COMMENT"),
                ("Sent", "RST_SENT"),
                ("Received", "RST_RCVD"),
            ] {
                entry.set(name, self.text(field));
            }
            entry.set_satellite(self.text("Satellite"));
            if changed.is_some() {
                // The fields show no seconds and fewer digits, so only what is different counts.
                if self.text("Date").trim() != entry.date() {
                    entry.set_date(self.text("Date"))?;
                }
                if self.text("UTC").trim() != entry.time() {
                    entry.set_time(self.text("UTC"))?;
                }
            }
            let own = self.text(OF_CONTACT);
            if changed.is_some() && own != entry.get("STATION_CALLSIGN").to_uppercase() {
                entry.set("STATION_CALLSIGN", own);
                if let Some(grid) = self.grid_of_own(own) {
                    entry.set("MY_GRIDSQUARE", &grid);
                }
            }
            if changed.is_some() || by_hand {
                let mhz = self.text("MHz").trim().replace(',', ".");
                if mhz != entry.mhz() {
                    let number = mhz.parse::<f64>().ok();
                    let number = number.filter(|n| n.is_finite() && *n > 0.0);
                    entry.set_frequency(number.ok_or("The frequency is no number in MHz")? * 1e6);
                }
                if self.text("Mode").trim().to_uppercase() != entry.mode() {
                    entry.set_mode(self.text("Mode"));
                }
            }
            let id = changed.clone().unwrap_or_else(new_id);
            self.save_entry(&id, entry)?;
            Ok(format!("{call} is saved in the logbook"))
        });
        if self.tell(result) {
            self.clear_form();
        }
    }

    pub fn has_receiver_here(&self) -> bool {
        self.receiver().is_some()
    }

    /// The satellite whose signal is on the screen, if one talks through it.
    pub fn heard_through(&self) -> Option<&'static str> {
        match self.shows_qo100() {
            true => self.qo100_downlink().map(|_| "QO-100"),
            false => self.talks_through(),
        }
    }

    /// Whether the frequency of a new contact is typed, because the radio is not connected to the app.
    pub fn types_frequency(&self) -> bool {
        !self.has_receiver_here() || self.tablet.on && self.quick_by_hand()
    }

    /// The fields that are there now. Frequency and mode are typed if no radio knows them.
    pub fn form_fields(&self) -> Vec<&'static str> {
        let by_hand = self.changing.is_some() || self.types_frequency();
        let there = |field: &&str| match *field {
            "Date" | "UTC" => self.changing.is_some(),
            "MHz" | "Mode" => by_hand,
            _ => true,
        };
        FORM.into_iter().filter(there).collect()
    }

    /// Empties the fields for the next contact.
    pub fn clear_form(&mut self) {
        // Without a radio the next contact is mostly on the same band.
        let stays = self.changing.take().is_none() && self.types_frequency();
        for field in FORM {
            if stays && matches!(field, "MHz" | "Mode") {
                continue;
            }
            let text = match field {
                "Sent" | "Received" => "59",
                _ => "",
            };
            self.texts.insert(field, text.into());
        }
    }

    /// Puts the selected contact into the fields.
    pub fn change_contact(&mut self) {
        let Some(c) = self.contacts.get(self.contact).cloned() else {
            return self.say("There is no contact yet");
        };
        for (field, text) in [
            ("Call", c.call),
            ("Sent", c.sent),
            ("Received", c.received),
            ("Name", c.name),
            ("Grid", c.grid),
            ("Satellite", c.satellite),
            ("Comment", c.comment),
            ("Date", c.date),
            ("UTC", c.time),
            ("MHz", c.mhz),
            ("Mode", c.mode),
            (OF_CONTACT, c.own),
        ] {
            self.texts.insert(field, text);
        }
        self.changing = Some(c.id);
        self.edit("Call");
    }

    pub fn ask(&mut self, ask: Ask) {
        self.question = Some(ask);
        self.dialog = Some(Dialog::Question);
    }

    pub fn ask_delete_contact(&mut self) {
        match self.contacts.get(self.contact).map(|c| c.id.clone()) {
            Some(id) => self.ask(Ask::DeleteContact(id)),
            None => self.say("There is no contact yet"),
        }
    }

    /// The question in words, and what the button for yes says.
    pub fn question_text(&self) -> (String, &'static str) {
        match &self.question {
            Some(Ask::DeleteContact(id)) => {
                let what = self.contact_by_id(id).map_or("this contact".into(), |c| {
                    format!("the contact with {} on {}", c.call, c.date)
                });
                (format!("Delete {what}?"), "Delete")
            }
            Some(Ask::DeleteMemory(id)) => {
                let name = self.memories.iter().find(|m| m.id == *id);
                let name = name.map_or("this memory", |m| m.name.as_str());
                (format!("Delete {name} from the memories?"), "Delete")
            }
            Some(Ask::DeleteRecording(path)) => {
                let what = crate::playback::title(&crate::playback::stem(path));
                (
                    format!("Delete the recording {what}? It cannot be brought back."),
                    "Delete",
                )
            }
            Some(Ask::DeleteCardDesign(name)) => (
                format!("Delete the card design {name}? It cannot be brought back."),
                "Delete",
            ),
            Some(Ask::RemoveCallsign(id)) => {
                let own = self.own_callsigns().into_iter().find(|o| o.id == *id);
                let call = own.map_or("this callsign".into(), |o| o.call().to_string());
                (
                    format!(
                        "Remove {call} from your callsigns? Contacts made with it stay in the logbook."
                    ),
                    "Remove",
                )
            }
            Some(Ask::SaveCards) => {
                let count = plural(self.waiting_cards().map_or(0, |w| w.len()), "card");
                (
                    format!("Save {count} as pictures?{}", self.which_cards()),
                    "Save",
                )
            }
            Some(Ask::PrintCards) => {
                let count = plural(self.waiting_cards().map_or(0, |w| w.len()), "card");
                (
                    format!(
                        "Make a PDF of {count} to print? Four fit on an A4 page.{}",
                        self.which_cards()
                    ),
                    "Make PDF",
                )
            }
            Some(Ask::MarkCards) => {
                let count = plural(self.waiting_cards().map_or(0, |w| w.len()), "card");
                (
                    format!("Note that {count} went out today?{}", self.which_cards()),
                    "Mark as sent",
                )
            }
            None => (String::new(), "Close"),
        }
    }

    pub fn answer_yes(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        let result = match self.question.take() {
            Some(Ask::DeleteContact(id)) => self.delete_contact(&id),
            Some(Ask::DeleteMemory(id)) => self.delete_memory(&id),
            Some(Ask::DeleteRecording(path)) => self.delete_recording(&path),
            Some(Ask::DeleteCardDesign(name)) => self.delete_design(&name),
            Some(Ask::RemoveCallsign(id)) => self.remove_callsign(&id),
            Some(Ask::SaveCards) => self.save_cards(cx),
            Some(Ask::PrintCards) => self.print_cards(cx),
            Some(Ask::MarkCards) => self.mark_cards(),
            None => return,
        };
        self.tell(result);
    }

    pub fn delete_contact(&mut self, id: &str) -> Result<String, String> {
        let call = self
            .contact_by_id(id)
            .map(|c| c.call.clone())
            .ok_or(format!("There is no contact with the id \"{id}\""))?;
        change(&mut self.records.contacts, |s| s.delete(&[id.to_string()]))?;
        if self.changing.as_deref() == Some(id) {
            self.clear_form();
        }
        let place = self.contact;
        self.list_records();
        // The next one, not the newest.
        self.contact = place.min(self.contacts.len().saturating_sub(1));
        self.choose_shown();
        Ok(format!("The contact with {call} is deleted"))
    }

    /// Changes a contact in one step.
    pub fn alter(&mut self, id: &str, run: impl FnOnce(&mut Entry, &str)) {
        let Some(mut entry) = self.entry(id) else {
            return;
        };
        run(&mut entry, &today());
        if let Err(e) = self.save_entry(id, entry) {
            self.tell(Err(e));
        }
    }

    // Files

    pub fn import(&mut self, file: &[u8]) -> Result<String, String> {
        let store = self.records.contacts.as_ref().map_err(|e| e.clone())?;
        let found = adif::import(file, store.all().map(|(_, f)| f))?;
        let count = found.contacts.len();
        let new = found.contacts.into_iter().map(|c| (new_id(), c.fields));
        let new = new.collect();
        change(&mut self.records.contacts, |s| s.put(new))?;
        self.list_records();
        let mut text = format!("{} imported", plural(count, "contact"));
        if found.known > 0 {
            text += &format!(", {} already there", found.known);
        }
        if found.incomplete > 0 {
            text += &format!(", {} without callsign or date left out", found.incomplete);
        }
        Ok(text)
    }

    pub fn import_file(&mut self, path: &Path) -> Result<String, String> {
        let wrong = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
        let data = std::fs::metadata(path).map_err(wrong)?;
        if !data.is_file() || data.len() > LARGEST {
            return Err(format!("{} is not an ADIF file", path.display()));
        }
        let file = std::fs::read(path).map_err(wrong)?;
        self.import(&file)
    }

    /// All contacts, or only those with this own callsign.
    fn adif(&self, own: Option<&str>) -> Result<(String, usize), String> {
        let store = self.records.contacts.as_ref().map_err(|e| e.clone())?;
        let first = self.first_callsign();
        // Oldest first, as other programs write them.
        let entries: Vec<Entry> = self
            .contacts
            .iter()
            .rev()
            .filter(|c| own.is_none_or(|own| made_as(c, &first) == own))
            .filter_map(|c| {
                Some(Entry {
                    fields: store.get(&c.id)?.clone(),
                })
            })
            .collect();
        let created = format!("{} {}", today(), clock().replace(':', ""));
        let text = adif::export(&entries, env!("CARGO_PKG_VERSION"), &created);
        Ok((text, entries.len()))
    }

    pub fn export_file(&mut self, path: &Path, own: Option<&str>) -> Result<String, String> {
        let (text, count) = self.adif(own)?;
        perfect_sdr_logbook::write_safely(path, text.as_bytes())
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(format!(
            "{} saved in {}",
            plural(count, "contact"),
            path.display()
        ))
    }

    /// The name of an ADIF file.
    fn export_name(&self) -> String {
        let own = self.only_logged_as().map(|c| format!("{c} "));
        files::clean(&format!("Logbook {}{}", own.unwrap_or_default(), date())) + ".adi"
    }

    /// Writes all contacts, or those with this own callsign, into a new file in the documents folder.
    pub fn backup(&mut self, name: &str, own: Option<&str>) -> Result<(String, PathBuf), String> {
        let folder = files::folder(Folder::Documents)?;
        let time = clock()[..5].replace(':', "");
        let name = match own {
            Some(own) => files::clean(&format!("{name} {own}")),
            None => name.into(),
        };
        let path = files::free(&folder, &format!("{name} {} {time}", date()), "adi");
        Ok((self.export_file(&path, own)?, path))
    }

    pub fn save_backup(&mut self) {
        let result = self.backup("Logbook backup", None).map(|done| done.0);
        self.tell(result);
    }

    /// Lets the person choose a file, which can take as long as they like.
    pub fn choose_file(&mut self, wish: FileWish, cx: &mut Context<Self>) {
        #[cfg(target_os = "ios")]
        if let Err(e) = self.choose_on_ipad(wish) {
            self.say(e);
            cx.notify();
        }
        #[cfg(not(target_os = "ios"))]
        self.choose_on_desktop(wish, cx);
    }

    #[cfg(target_os = "ios")]
    fn choose_on_ipad(&mut self, wish: FileWish) -> Result<(), String> {
        use crate::ios::{Choice, choose};
        self.choosing = Some((wish, String::new()));
        match wish {
            FileWish::Import | FileWish::Recording | FileWish::CardPicture => choose(Choice::Open),
            FileWish::SyncFolder => choose(Choice::Folder),
            FileWish::Export => {
                let path = std::env::temp_dir().join(self.export_name());
                self.export_file(&path, self.only_logged_as())?;
                self.choosing = Some((wish, "The logbook is saved".into()));
                choose(Choice::Save(&path))
            }
        }
    }

    /// The person has chosen a file on an iPad, or closed that window.
    #[cfg(target_os = "ios")]
    pub fn chosen(&mut self, path: Option<PathBuf>) {
        let (Some((wish, done)), Some(path)) = (self.choosing.take(), path) else {
            return;
        };
        match wish {
            FileWish::Import => {
                let result = self.import_file(&path);
                self.tell(result);
            }
            FileWish::Export => {
                self.tell(Ok(done));
            }
            FileWish::Recording => self.play_chosen(&path),
            FileWish::CardPicture => self.use_picture(&path),
            FileWish::SyncFolder => self.use_sync_folder(&path),
        }
    }

    pub fn use_sync_folder(&mut self, path: &Path) {
        self.texts
            .insert("Sync folder", path.to_string_lossy().into_owned());
        self.unsaved = true;
    }

    #[cfg(not(target_os = "ios"))]
    fn choose_on_desktop(&mut self, wish: FileWish, cx: &mut Context<Self>) {
        let folder = files::folder(Folder::Documents).unwrap_or_default();
        match wish {
            FileWish::Import => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Import".into()),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = paths.await;
                    let _ = this.update(cx, |this, cx| {
                        let result = match chosen {
                            Ok(Ok(Some(paths))) => match paths.first() {
                                Some(path) => this.import_file(path),
                                None => return,
                            },
                            Ok(Err(e)) => Err(format!("No window to choose a file: {e}")),
                            _ => return,
                        };
                        this.tell(result);
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::Recording | FileWish::CardPicture => {
                let plays = matches!(wish, FileWish::Recording);
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(if plays { "Play" } else { "Use this picture" }.into()),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = paths.await;
                    let _ = this.update(cx, |this, cx| {
                        match chosen {
                            Ok(Ok(Some(paths))) => match paths.first() {
                                Some(path) if plays => this.play_chosen(path),
                                Some(path) => this.use_picture(path),
                                None => {}
                            },
                            Ok(Err(e)) => this.say(format!("No window to choose a file: {e}")),
                            _ => return,
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::SyncFolder => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Use this folder".into()),
                });
                cx.spawn(async move |this, cx| {
                    let chosen = paths.await;
                    let _ = this.update(cx, |this, cx| {
                        match chosen {
                            Ok(Ok(Some(paths))) => {
                                if let Some(path) = paths.first() {
                                    this.use_sync_folder(path);
                                }
                            }
                            Ok(Err(e)) => this.say(format!(
                                "No window to choose a folder: {e}. Type its path instead"
                            )),
                            _ => return,
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            FileWish::Export => {
                // The window of the desktop starts in a folder that exists.
                let _ = std::fs::create_dir_all(&folder);
                let name = self.export_name();
                let own = self.only_logged_as();
                let path = cx.prompt_for_new_path(&folder, Some(&name));
                cx.spawn(async move |this, cx| {
                    let chosen = path.await;
                    let _ = this.update(cx, |this, cx| {
                        let result = match chosen {
                            Ok(Ok(Some(path))) => this.export_file(&path, own),
                            // Without such a window the file goes where the backups are.
                            Ok(Err(_)) => this.backup("Logbook", own).map(|done| done.0),
                            _ => return,
                        };
                        this.tell(result);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    // Cards

    /// Folder and name for the picture of a card, and what is needed to draw it.
    fn card_job(&self) -> Result<(PathBuf, Arc<Design>), String> {
        if self.text("Callsign").trim().is_empty() {
            return Err("Enter your callsign first".into());
        }
        Ok((files::folder(Folder::Pictures)?, self.card_design()))
    }

    fn with_facts(&self, contacts: Vec<Contact>) -> Vec<(Contact, Facts)> {
        let facts = |c: Contact| {
            let facts = self.card_facts(&c);
            (c, facts)
        };
        contacts.into_iter().map(facts).collect()
    }

    pub fn save_card(&mut self, id: &str) -> Result<PathBuf, String> {
        let (folder, design) = self.card_job()?;
        let contact = self.contact_by_id(id).ok_or("There is no such contact")?;
        write_card(&folder, &design, &self.card_facts(contact), contact)
    }

    pub fn save_selected_card(&mut self) {
        if self.text("Callsign").trim().is_empty() {
            self.open_settings("Station");
            self.edit("Callsign");
        }
        let Some(id) = self.contacts.get(self.contact).map(|c| c.id.clone()) else {
            return self.say("There is no contact yet");
        };
        let result = self.save_card(&id);
        self.tell(result.map(|path| format!("Saved: {}", path.display())));
    }

    pub fn tick_card(&mut self, id: &str) {
        if !self.cards.ticked.remove(id) {
            self.cards.ticked.insert(id.into());
        }
    }

    /// The contacts that are ticked on the screen for cards, or else those in the list whose card is still to be made.
    fn chosen_cards(&self) -> (Vec<&Contact>, bool) {
        let shown = self.contacts_shown().into_iter().map(|i| &self.contacts[i]);
        let mut shown: Vec<&Contact> = shown.collect();
        let is_ticked = |c: &&Contact| self.cards.ticked.contains(&c.id);
        if self.screen == Screen::Cards && shown.iter().any(is_ticked) {
            shown.retain(is_ticked);
            return (shown, true);
        }
        shown.retain(|c| c.card == Card::Make.label());
        (shown, false)
    }

    /// How many cards the buttons for several are about, and whether these are ticked.
    pub fn cards_at_once(&self) -> (usize, bool) {
        let (cards, ticked) = self.chosen_cards();
        (cards.len(), ticked)
    }

    fn which_cards(&self) -> &'static str {
        match self.chosen_cards().1 {
            true => "",
            false => " Only contacts in the list that need one.",
        }
    }

    fn waiting_cards(&self) -> Result<Vec<Contact>, String> {
        let waiting: Vec<Contact> = self.chosen_cards().0.into_iter().cloned().collect();
        match waiting.len() {
            0 => Err("No contact in the list needs a card".into()),
            n if n > MOST_CARDS => Err(format!(
                "{n} cards are too many at once. Search for fewer contacts first, at most {MOST_CARDS}"
            )),
            _ => Ok(waiting),
        }
    }

    pub fn ask_save_cards(&mut self) {
        self.ask_cards(Ask::SaveCards);
    }

    pub fn ask_print_cards(&mut self) {
        self.ask_cards(Ask::PrintCards);
    }

    pub fn ask_mark_cards(&mut self) {
        match self.waiting_cards() {
            Ok(_) => self.ask(Ask::MarkCards),
            Err(e) => _ = self.tell(Err(e)),
        }
    }

    /// Notes that the cards are sent.
    pub fn mark_cards(&mut self) -> Result<String, String> {
        let today = today();
        let mut changed = Vec::new();
        for contact in self.waiting_cards()? {
            if let Some(mut entry) = self.entry(&contact.id) {
                entry.set_card_sent(true, &today);
                changed.push((contact.id, entry.fields));
            }
        }
        let count = plural(changed.len(), "card");
        change(&mut self.records.contacts, |s| s.put(changed))?;
        self.cards.ticked.clear();
        self.list_records();
        Ok(format!("{count} marked as sent"))
    }

    fn ask_cards(&mut self, ask: Ask) {
        if let Err(e) = self.card_job() {
            self.open_settings("Station");
            self.edit("Callsign");
            self.tell(Err(e));
        } else if let Err(e) = self.waiting_cards() {
            self.tell(Err(e));
        } else {
            self.ask(ask);
        }
    }

    /// Draws all waiting cards beside the window, which goes on.
    pub fn save_cards(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        let (folder, design) = self.card_job()?;
        let contacts = self.with_facts(self.waiting_cards()?);
        let what = format!("{} in {}", plural(contacts.len(), "card"), folder.display());
        let done = format!("Saved {what}");
        let work = cx.background_executor().spawn(async move {
            contacts
                .iter()
                .try_for_each(|(c, facts)| write_card(&folder, &design, facts, c).map(|_| ()))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await.map(|()| done);
            let _ = this.update(cx, |this, cx| {
                this.tell(result);
                cx.notify();
            });
        })
        .detach();
        Ok(format!("Saving {what}"))
    }

    /// Draws all waiting cards into one PDF file and opens it with the program for that, which can print.
    pub fn print_cards(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        let contacts = self.waiting_cards()?;
        self.print_these(contacts, cx)
    }

    /// The same with the card of the chosen contact.
    pub fn print_selected_card(&mut self, cx: &mut Context<Self>) {
        let contact = self.contacts.get(self.contact).cloned();
        let result = match contact {
            Some(contact) => self.print_these(vec![contact], cx),
            None => Err("There is no contact yet".into()),
        };
        self.tell(result);
    }

    fn print_these(
        &mut self,
        contacts: Vec<Contact>,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let (_, design) = self.card_job()?;
        let contacts = self.with_facts(contacts);
        let name = format!("QSL cards {} {}", date(), clock_at(now()).replace(':', ""));
        let path = files::folder(Folder::Documents)?.join(format!("{name}.pdf"));
        let what = format!("{} in {}", plural(contacts.len(), "card"), path.display());
        let file = path.clone();
        let work = cx.background_executor().spawn(async move {
            let cards = contacts
                .iter()
                .map(|(_, facts)| design.png(facts))
                .collect::<Result<Vec<_>, _>>()?;
            perfect_sdr_logbook::write_safely(&file, &print::pdf(&cards)?)
                .map_err(|e| format!("Cannot write {}: {e}", file.display()))
        });
        let done = format!("Saved {what}");
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if result.is_ok() {
                    files::show(&path, cx);
                }
                this.tell(result.map(|()| done));
                cx.notify();
            });
        })
        .detach();
        Ok(format!("Drawing {what}"))
    }

    // Memories

    /// Saves the frequency of the selected receiver in the group that is shown.
    pub fn save_memory(&mut self) {
        let Some((frequency, mode)) = self.receiver().map(|r| (r.frequency, r.mode)) else {
            return self.say("There is no receiver");
        };
        let group = match GROUPS[self.choice("Group")] {
            "All" => "Other",
            group => group,
        };
        let result = self.add_memory(None, frequency, mode, group);
        self.tell(result.map(|m| format!("Saved as {}", m.name)));
    }

    pub fn add_memory(
        &mut self,
        name: Option<&str>,
        frequency: f64,
        mode: Mode,
        group: &str,
    ) -> Result<Memory, String> {
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        let name = name.map_or_else(
            || {
                let taken = |n: &String| self.memories.iter().any(|m| m.name == *n);
                let mut names = (1..).map(|i| format!("Saved {i}"));
                names.find(|n| !taken(n)).unwrap_or_default()
            },
            String::from,
        );
        let memory = Memory {
            id: new_id(),
            name,
            frequency,
            mode,
            group: group.into(),
        };
        // Behind all others, whatever device they were saved on.
        self.keep_memory(&memory, (now() * 1000.0) as u64)?;
        self.memory = Some(memory.id.clone());
        self.texts.insert("Memory name", memory.name.clone());
        Ok(memory)
    }

    /// Saves changes to a memory that is there already.
    pub fn change_memory(&mut self, memory: &Memory) -> Result<(), String> {
        let store = self.records.memories.as_ref().map_err(|e| e.clone())?;
        let old = store.get(&memory.id).ok_or("There is no such memory")?;
        let order = old.get("ORDER").and_then(|o| o.parse().ok());
        self.keep_memory(memory, order.unwrap_or(u64::MAX))
    }

    fn keep_memory(&mut self, memory: &Memory, order: u64) -> Result<(), String> {
        if memory.name.trim().is_empty() {
            return Err("The memory needs a name".into());
        }
        // It stands on one line in the list and on the buttons.
        let mut fields = memory.fields(order);
        for text in fields.values_mut() {
            *text = text.replace(|c: char| c.is_control(), " ");
        }
        let new = vec![(memory.id.clone(), fields)];
        change(&mut self.records.memories, |s| s.put(new))?;
        self.list_records();
        Ok(())
    }

    pub fn select_memory(&mut self, index: usize) {
        if let Some(m) = self.memories.get(index).cloned() {
            self.texts.insert("Memory name", m.name);
            self.memory = Some(m.id);
            self.jump_with(m.frequency, m.mode);
        }
    }

    /// The memory that was selected last, if it is still there.
    pub fn selected_memory(&self) -> Option<&Memory> {
        let id = self.memory.as_ref()?;
        self.memories.iter().find(|m| m.id == *id)
    }

    pub fn rename_memory(&mut self) {
        if let Some(mut memory) = self.selected_memory().cloned() {
            memory.name = self.text("Memory name").trim().to_string();
            let result = self.change_memory(&memory);
            self.tell(result.map(|()| format!("Renamed to {}", memory.name)));
        }
    }

    pub fn delete_memory(&mut self, id: &str) -> Result<String, String> {
        let name = self
            .memories
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .ok_or(format!("There is no memory with the id \"{id}\""))?;
        change(&mut self.records.memories, |s| s.delete(&[id.to_string()]))?;
        self.list_records();
        Ok(format!("{name} is deleted"))
    }
}

fn write_card(
    folder: &Path,
    design: &Design,
    facts: &Facts,
    c: &Contact,
) -> Result<PathBuf, String> {
    let file = design.png(facts)?;
    // A card that is made again replaces the older picture of the same contact.
    let name = format!("QSL {} {} {}", c.call, c.date, c.time.replace(':', ""));
    let path = folder.join(format!("{}.png", files::clean(name.trim())));
    perfect_sdr_logbook::write_safely(&path, &file)
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memories_come_back_as_they_were() {
        for (id, fields) in first_memories() {
            let (order, memory) = Memory::read(&id, &fields).unwrap();
            assert_eq!(memory.fields(order), fields);
            assert!(GROUPS.contains(&memory.group.as_str()));
        }
        let broken = Fields::from([("FREQUENCY_HZ".into(), "NaN".into())]);
        assert!(Memory::read("x", &broken).is_none());
    }
}
