// SPDX-License-Identifier: MPL-2.0

//! Own card designs on all devices of a person.
//!
//! The files in the folder of the designs are what the app and the person work with. For the other devices each design
//! is also a record beside the settings, with its pictures as records of their own, so that moving a word does not send
//! a photo again. `cards-shared.json` keeps how each design was when this device and the records last agreed. With it
//! one can tell which side has changed. If both have, both are kept.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ring::digest;
use toml::{Table, Value};

use super::*;
use crate::config;

/// Stands before the name of a picture among the records.
const PICTURE: &str = "picture ";
/// The other side was looked at so many seconds ago at most, or its news may be missing here.
const FRESH: f64 = 150.0;

/// Two names with the same file are the same design.
pub(super) fn key(name: &str) -> String {
    format!("design {}", crate::files::clean(name).to_lowercase())
}

/// The text of a design in which the pictures are only named, and the pictures by these names.
fn pack(design: &Design) -> (String, BTreeMap<String, String>) {
    let mut table: Table = design.write().parse().unwrap_or_default();
    let mut pictures = BTreeMap::new();
    let parts = table.get_mut("part").and_then(Value::as_array_mut);
    for part in parts.into_iter().flatten() {
        if let Some(data) = part.get_mut("data")
            && let Some(text) = data.as_str().map(String::from)
        {
            let sum = digest::digest(&digest::SHA256, text.as_bytes());
            let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
            let name = format!("{PICTURE}{sum}");
            *data = Value::from(name.as_str());
            pictures.insert(name, text);
        }
    }
    (table.to_string().trim().to_string(), pictures)
}

/// The design of such a text. It fails while one of its pictures has not arrived.
fn unpack(text: &str, picture: impl Fn(&str) -> Option<String>) -> Result<Design, String> {
    let mut table: Table = text
        .parse()
        .map_err(|e: toml::de::Error| e.message().to_string())?;
    let parts = table.get_mut("part").and_then(Value::as_array_mut);
    for part in parts.into_iter().flatten() {
        if let Some(data) = part.get_mut("data")
            && let Some(name) = data.as_str().filter(|d| d.starts_with(PICTURE))
        {
            *data = picture(name).ok_or("a picture is missing")?.into();
        }
    }
    Design::read(&table.to_string())
}

/// What has to happen with one design.
#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    /// The own version is for all.
    Give,
    /// The version of the others is used here.
    Take,
    /// It was deleted on another device.
    Remove,
    /// Both have changed: the own version gets another name.
    KeepBoth,
}

/// `here` is the own version, `agreed` how it was when both sides were last the same, and `there` that of the records,
/// where `Some(None)` is one that was deleted.
fn step(here: Option<&str>, agreed: Option<&str>, there: Option<Option<&str>>) -> Step {
    match (here, there) {
        (None, Some(Some(_))) => Step::Take,
        (None, _) => Step::Nothing,
        (Some(_), None) => Step::Give,
        (Some(_), Some(None)) if here == agreed => Step::Remove,
        (Some(_), Some(None)) => Step::Give,
        (Some(_), Some(there)) if here == there => Step::Nothing,
        (Some(_), Some(there)) if there == agreed => Step::Give,
        (Some(_), Some(_)) if here == agreed => Step::Take,
        (Some(_), Some(_)) => Step::KeepBoth,
    }
}

fn agreed_path() -> Option<PathBuf> {
    Some(config::folder()?.join("cards-shared.json"))
}

fn own_designs() -> Vec<Arc<Design>> {
    let designs = card::designs().into_iter();
    designs.filter(|d| !d.is_built_in()).collect()
}

impl Station {
    /// Brings the own designs and those of the other devices together, when something may have changed.
    pub fn share_designs(&mut self) {
        // While somebody works on a design it stays as it is, and not every step is sent.
        if !self.cards.changed || self.cards.open || self.cards.grab.is_some() {
            return;
        }
        if !self.designs_can_be_shared(FRESH) {
            return;
        }
        self.cards.changed = false;
        if let Err(e) = self.exchange_designs() {
            self.complain("files", e);
        }
    }

    fn exchange_designs(&mut self) -> Result<(), String> {
        // What came until now, also in the last moment, and files that were changed by hand.
        self.records.look_at_designs();
        self.reload_cards();
        let path = agreed_path().ok_or("There is no home folder")?;
        let file = std::fs::read(&path).unwrap_or_default();
        let old: BTreeMap<String, String> = serde_json::from_slice::<serde_json::Value>(&file)
            .ok()
            .and_then(|v| {
                let text = |(k, v): (&String, &serde_json::Value)| {
                    Some((k.clone(), v.as_str()?.to_string()))
                };
                Some(v.as_object()?.iter().filter_map(text).collect())
            })
            .unwrap_or_default();
        let mut agreed = old.clone();
        let result = self.exchange_with(&mut agreed);
        if agreed != old {
            let text = serde_json::json!(agreed).to_string();
            perfect_sdr_logbook::write_safely(&path, text.as_bytes())
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        result
    }

    fn exchange_with(&mut self, agreed: &mut BTreeMap<String, String>) -> Result<(), String> {
        let mut here = BTreeMap::new();
        for design in own_designs() {
            here.entry(key(&design.name)).or_insert(design);
        }
        let there = self.records.designs();
        let names: BTreeSet<String> = here.keys().chain(there.keys()).cloned().collect();
        for name in names {
            let own = here.get(&name);
            let packed = own.map(|d| pack(d));
            let text = packed.as_ref().map(|p| p.0.as_str());
            let theirs = there.get(&name).map(Option::as_deref);
            match step(text, agreed.get(&name).map(String::as_str), theirs) {
                Step::Nothing => match text {
                    Some(text) => _ = agreed.insert(name, text.into()),
                    None => _ = agreed.remove(&name),
                },
                Step::Give => {
                    if let Some((text, pictures)) = packed {
                        self.records.save_design(&name, &text, pictures)?;
                        agreed.insert(name, text);
                    }
                }
                Step::Remove => {
                    if let Some(own) = own {
                        if let Some(path) = &own.path {
                            std::fs::remove_file(path)
                                .map_err(|e| format!("Cannot delete {}: {e}", own.name))?;
                        }
                        card::remove(&own.name);
                    }
                    agreed.remove(&name);
                }
                what @ (Step::Take | Step::KeepBoth) => {
                    let Some(text) = theirs.flatten() else {
                        continue;
                    };
                    let new = unpack(text, |p| self.records.design_picture(p));
                    let new = new.and_then(|d| match key(&d.name) == name && !d.is_built_in() {
                        true => Ok(d),
                        false => Err("it has the wrong name".into()),
                    });
                    let mut new = match new {
                        Ok(new) => new,
                        Err(e) => {
                            // A picture may still come, or a newer version of the app that can read it.
                            log::warn!(target: "card", "{name} from another device: {e}");
                            continue;
                        }
                    };
                    let folder = card::folder().ok_or("There is no home folder")?;
                    if let Some(own) = own.filter(|_| what == Step::KeepBoth) {
                        let mut kept = Design::clone(own);
                        kept.name = Self::free_name(&own.name);
                        kept.path = None;
                        kept.save(&folder)?;
                        let (text, pictures) = pack(&kept);
                        self.records
                            .save_design(&key(&kept.name), &text, pictures)?;
                        agreed.insert(key(&kept.name), text);
                        self.say(format!(
                            "{} was also changed on another device. Yours is now {}",
                            own.name, kept.name
                        ));
                        card::put(&kept.name.clone(), Arc::new(kept));
                    }
                    new.path = own.and_then(|d| d.path.clone());
                    let file = folder.join(format!("{}.toml", crate::files::clean(&new.name)));
                    if new.path.is_none() && file.exists() {
                        // Somebody is working on it by hand and it cannot be read at the moment.
                        log::warn!(target: "card", "{} is in the way of a design", file.display());
                        continue;
                    }
                    new.save(&folder)?;
                    let before = own.map_or(new.name.clone(), |d| d.name.clone());
                    agreed.insert(name, pack(&new).0);
                    self.cards.undo.clear();
                    self.cards.redo.clear();
                    card::put(&before, Arc::new(new));
                }
            }
        }
        Ok(())
    }

    /// Tells the other devices that a design is gone, once they can be reached.
    pub(super) fn forget_design(&mut self, name: &str) {
        self.cards.changed = true;
        if let Err(e) = self.records.delete_design(&key(name)) {
            self.complain("files", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_lost_when_both_change() {
        for (here, agreed, there, wanted) in [
            (None, None, Some(Some("a")), Step::Take),
            // A file that is gone without the app comes back; deleting is done in the app.
            (None, Some("a"), Some(Some("a")), Step::Take),
            (None, Some("a"), Some(None), Step::Nothing),
            (Some("a"), None, None, Step::Give),
            (Some("a"), None, Some(Some("a")), Step::Nothing),
            (Some("a"), None, Some(Some("b")), Step::KeepBoth),
            (Some("a"), Some("a"), Some(Some("b")), Step::Take),
            (Some("b"), Some("a"), Some(Some("a")), Step::Give),
            (Some("b"), Some("a"), Some(Some("c")), Step::KeepBoth),
            (Some("a"), Some("a"), Some(None), Step::Remove),
            (Some("b"), Some("a"), Some(None), Step::Give),
        ] {
            let found = step(here, agreed, there);
            assert_eq!(found, wanted, "{here:?} {agreed:?} {there:?}");
        }
    }

    #[test]
    fn pictures_travel_on_their_own() {
        let mut design = Design::clone(&card::built_in()[0]);
        design.name = "Mine".into();
        let photo = image::DynamicImage::new_rgb8(300, 200);
        let mut file = std::io::Cursor::new(Vec::new());
        photo.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
        design.parts.push(Part {
            kind: Kind::Picture(Some(Arc::new(file.into_inner()))),
            ..design.parts[0].clone()
        });
        let (text, pictures) = pack(&design);
        assert_eq!(pictures.len(), 1);
        assert!(pictures.values().all(|data| !text.contains(data)));
        let back = unpack(&text, |name| pictures.get(name).cloned()).unwrap();
        assert_eq!(back, design);
        assert_eq!(pack(&back).0, text);
        assert!(unpack(&text, |_| None).is_err());
    }
}
