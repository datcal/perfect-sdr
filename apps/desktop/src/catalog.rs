// SPDX-License-Identifier: MPL-2.0

//! Satellites that a person adds to the list or takes out of it.
//!
//! The names and the frequencies come from the database of SatNOGS (https://db.satnogs.org, CC BY-SA 4.0). The names are
//! loaded when somebody looks for a satellite, and kept for a week. Only the catalog number of an added one is sent.
//!
//! Each change is one line of the settings, `set.Satellite NUMBER`, so that it also reaches the other devices: what the
//! satellite is called and sends on, or [`OUT`].

use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use serde_json::{Value, json};

use crate::orbit::{self, Channel, SATELLITES, Satellite};
use crate::orbit_data::{agent, folder, keep};
use crate::station::Station;

/// The field with the name to look for.
pub const FIND: &str = "Find a satellite";
const KEY: &str = "Satellite ";
/// Says that a satellite is not in the list, although its group is.
const OUT: &str = "out";
const SOURCE: &str = "https://db.satnogs.org/api";
const FILE: &str = "names.json";
const WEEK: Duration = Duration::from_secs(7 * 86_400);
/// More frequencies than this are not of use to anybody.
const CHANNELS: usize = 12;

/// A satellite of the database.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub number: u64,
    pub name: String,
    /// Other names it has.
    pub others: String,
}

/// Something that another thread brings, once.
type Awaited<T> = Receiver<Result<T, String>>;

#[derive(Default)]
pub struct Catalog {
    all: Vec<Entry>,
    names: Option<Awaited<Vec<Entry>>>,
    /// The satellites whose frequencies are being loaded.
    adding: Vec<(Entry, Awaited<Value>)>,
    pub problem: Option<String>,
}

impl Catalog {
    pub fn is_loading(&self) -> bool {
        self.names.is_some()
    }

    pub fn is_adding(&self, number: u64) -> bool {
        self.adding.iter().any(|a| a.0.number == number)
    }

    /// The satellites whose name, other name or number has this text; those that begin with it first.
    pub fn find(&self, text: &str) -> Vec<&Entry> {
        let text = plain(text);
        let mut found: Vec<(u8, &Entry)> = Vec::new();
        for entry in &self.all {
            let (name, others) = (plain(&entry.name), plain(&entry.others));
            let number = entry.number.to_string();
            let rank = match () {
                _ if name == text || number == text => 0,
                _ if name.starts_with(&text) => 1,
                _ if others.starts_with(&text) => 2,
                _ if name.contains(&text) || others.contains(&text) => 3,
                _ => continue,
            };
            found.push((rank, entry));
        }
        found.sort_by(|a, b| (a.0, &a.1.name).cmp(&(b.0, &b.1.name)));
        found.into_iter().map(|f| f.1).collect()
    }
}

/// Letters and digits only: "AO 91", "ao-91" and "AO91" are the same.
fn plain(text: &str) -> String {
    let all = text.chars().filter(|c| c.is_alphanumeric());
    all.flat_map(char::to_uppercase).collect()
}

fn start<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Awaited<T> {
    let (sender, result) = channel();
    std::thread::spawn(move || {
        // Nobody waits for it any more if the app was closed.
        let _ = sender.send(job());
    });
    result
}

/// What has arrived, or nothing yet.
fn arrived<T>(awaited: &Awaited<T>) -> Option<Result<T, String>> {
    match awaited.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err("the download broke off".into())),
    }
}

fn load(url: &str) -> Result<String, String> {
    let answer = agent().get(url).call();
    let mut answer = answer.map_err(|e| format!("SatNOGS: {e}"))?;
    let text = answer.body_mut().read_to_string();
    text.map_err(|e| format!("SatNOGS: {e}"))
}

/// The satellites that are up there, out of an answer of the database.
fn entries(answer: &str) -> Option<Vec<Entry>> {
    let all: Vec<Value> = serde_json::from_str(answer).ok()?;
    let gone = |s: &&Value| s["status"] == "re-entered" || s["status"] == "launch failed";
    let up = all.iter().filter(|s| !gone(s));
    let entries = up.filter_map(|s| {
        let number = s["norad_cat_id"].as_u64()?;
        // Numbers that the database made up have no orbit.
        if (90_000..100_000).contains(&number) {
            return None;
        }
        let text = |key: &str| s[key].as_str().unwrap_or_default().trim().to_string();
        Some(Entry {
            number,
            name: text("name"),
            others: text("names").replace(['\r', '\n'], ", "),
        })
    });
    Some(entries.filter(|e| !e.name.is_empty()).collect())
}

/// The names that were kept if they are not old, otherwise those of the database.
fn names(source: &str, folder: &Path) -> Result<Vec<Entry>, String> {
    let path = folder.join(FILE);
    let kept = || entries(&std::fs::read_to_string(&path).ok()?);
    let age = path.metadata().and_then(|m| m.modified()).ok();
    let age = age.and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a < WEEK)
        && let Some(kept) = kept()
    {
        return Ok(kept);
    }
    let loaded = load(&format!("{source}/satellites/?format=json")).and_then(|text| {
        let all = entries(&text).ok_or("SatNOGS sent something else than satellites")?;
        // Only what is used of them.
        let short: Vec<Value> = all
            .iter()
            .map(|e| json!({"norad_cat_id": e.number, "name": e.name, "names": e.others}))
            .collect();
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        keep(folder, FILE, &Value::from(short).to_string())?;
        Ok(all)
    });
    // Old names are better than none.
    loaded.or_else(|e| kept().ok_or(e))
}

/// What a satellite sends on, from the transmitters of the database, as it is kept in the settings.
fn described(entry: &Entry, answer: &str) -> Option<Value> {
    let all: Vec<Value> = serde_json::from_str(answer).ok()?;
    let mut channels: Vec<(bool, Value)> = Vec::new();
    let mut weather = false;
    let works = |t: &&Value| t["alive"] == true && t["status"] == "active";
    for t in all.iter().filter(works) {
        let mhz = |key: &str| t[key].as_f64().map(|hz| hz / 1e6);
        let Some(low) = mhz("downlink_low") else {
            continue;
        };
        let high = mhz("downlink_high").unwrap_or(low).max(low);
        let up = mhz("uplink_low").map(|u| (u + mhz("uplink_high").unwrap_or(u).max(u)) / 2.0);
        let wide = high > low && up.is_some();
        let mode = match t["mode"].as_str().unwrap_or_default() {
            _ if wide => "USB",
            "FM" | "FMN" => "NFM",
            "SSB" | "LSB" | "USB" => "USB",
            "" => "NFM",
            other => other,
        };
        weather |= t["service"] == "Meteorological";
        let name = t["description"].as_str().unwrap_or_default().trim();
        let channel = json!({
            "name": if name.is_empty() { mode } else { name },
            "down": (low + high) / 2.0,
            "width": if wide { (high - low) * 1e3 } else { 0.0 },
            "up": up.map(|u| format!("{u:.4}")),
            "mode": mode,
            "straight": wide && t["invert"] != true,
        });
        let same = |c: &(bool, Value)| {
            ["down", "up", "mode"]
                .iter()
                .all(|k| c.1[*k] == channel[*k])
        };
        if !channels.iter().any(same) {
            channels.push((up.is_none(), channel));
        }
    }
    // What one can talk through goes first.
    channels.sort_by_key(|c| c.0);
    channels.truncate(CHANNELS);
    let channels: Vec<Value> = channels.into_iter().map(|c| c.1).collect();
    Some(json!({"name": entry.name, "weather": weather, "channels": channels}))
}

fn forever(text: &str) -> &'static str {
    Box::leak(text.to_string().into_boxed_str())
}

/// The satellite that a line of the settings describes. There are few, and they stay until the app ends.
fn satellite(number: u64, line: &str) -> Option<Satellite> {
    let line: Value = serde_json::from_str(line).ok()?;
    let name = line["name"].as_str().filter(|n| !n.trim().is_empty())?;
    // Two of the same name could not be told apart.
    let name = match SATELLITES.iter().any(|s| s.name == name) {
        true => format!("{name} ({number})"),
        false => name.to_string(),
    };
    let channels: Vec<Channel> = line["channels"]
        .as_array()?
        .iter()
        .filter_map(|c| {
            let down = c["down"].as_f64().filter(|d| (0.01..1e6).contains(d))?;
            Some(Channel {
                name: forever(c["name"].as_str()?),
                down,
                width: c["width"].as_f64().unwrap_or(0.0).max(0.0),
                up: forever(c["up"].as_str().unwrap_or("None")),
                mode: forever(c["mode"].as_str()?),
                straight: c["straight"] == true,
            })
        })
        .collect();
    Some(Satellite {
        name: forever(&name),
        number,
        list: orbit::group(line["weather"] == true),
        channels: Box::leak(channels.into_boxed_slice()),
        added: true,
    })
}

impl Station {
    /// Whether a line of the settings is about a satellite.
    pub fn is_satellite_line(name: &str) -> bool {
        name.strip_prefix(KEY)
            .is_some_and(|n| n.parse::<u64>().is_ok())
    }

    /// Makes the satellites known that the settings name.
    pub fn learn_satellites(&mut self) {
        for (name, line) in &self.config.set {
            let Some(Ok(number)) = name.strip_prefix(KEY).map(str::parse) else {
                continue;
            };
            if !SATELLITES.iter().any(|s| s.number == number)
                && let Some(satellite) = satellite(number, line)
            {
                SATELLITES.learn(satellite);
            }
        }
        self.sky.grow();
    }

    /// Whether a satellite is in the list: it was added, or its group is switched on and it was not taken out.
    pub fn has_satellite(&self, index: usize) -> bool {
        let satellite = &SATELLITES[index];
        match self.config.set.get(&format!("{KEY}{}", satellite.number)) {
            Some(line) => line != OUT,
            None => !satellite.added && self.is_on(satellite.list),
        }
    }

    /// Loads the names of all satellites, if they are not there.
    pub fn load_names(&mut self) {
        if !self.catalog.all.is_empty() || self.catalog.is_loading() {
            return;
        }
        self.catalog.problem = None;
        self.catalog.names = Some(start(|| {
            names(SOURCE, &folder().ok_or("there is no home folder")?)
        }));
    }

    /// Adds a satellite by its catalog number. One that is not known yet is there once its frequencies are loaded.
    pub fn add_satellite(&mut self, entry: &Entry) {
        self.catalog.problem = None;
        if let Some(index) = SATELLITES.iter().position(|s| s.number == entry.number) {
            let key = format!("{KEY}{}", entry.number);
            // A group that is on needs no line of its own.
            let known = &SATELLITES[index];
            if !known.added && self.is_on(known.list) {
                self.config.set.remove(&key);
            } else {
                let line = self.line_of(known);
                self.config.set.insert(key, line);
            }
            self.added_satellite(index);
        } else if !self.catalog.is_adding(entry.number) {
            let (wanted, number) = (entry.clone(), entry.number);
            let url =
                format!("{SOURCE}/transmitters/?format=json&satellite__norad_cat_id={number}");
            let lines = start(move || {
                described(&wanted, &load(&url)?)
                    .ok_or_else(|| "SatNOGS sent something else than frequencies".to_string())
            });
            self.catalog.adding.push((entry.clone(), lines));
        }
    }

    /// Notes a new satellite and what it sends on.
    pub fn note_satellite(&mut self, number: u64, line: &Value) {
        self.config
            .set
            .insert(format!("{KEY}{number}"), line.to_string());
        self.learn_satellites();
        if let Some(index) = SATELLITES.iter().position(|s| s.number == number) {
            self.added_satellite(index);
        }
    }

    fn line_of(&self, satellite: &Satellite) -> String {
        let channels: Vec<Value> = satellite
            .channels
            .iter()
            .map(|c| {
                json!({
                    "name": c.name, "down": c.down, "width": c.width, "up": c.up, "mode": c.mode,
                    "straight": c.straight,
                })
            })
            .collect();
        json!({"name": satellite.name, "weather": satellite.weather(), "channels": channels})
            .to_string()
    }

    fn added_satellite(&mut self, index: usize) {
        self.unsaved = true;
        self.track(index);
        // Without its orbit it is only a name, so this does not wait for the next look for new ones.
        self.sky.load(crate::station::now(), &[index]);
        self.say(format!("{} is in the list", SATELLITES[index].name));
    }

    /// Takes a satellite out of the list. It can be added again.
    pub fn remove_satellite(&mut self, index: usize) {
        let satellite = &SATELLITES[index];
        let key = format!("{KEY}{}", satellite.number);
        if self.is_on(satellite.list) && !satellite.added {
            self.config.set.insert(key, OUT.into());
        } else {
            self.config.set.remove(&key);
        }
        self.unsaved = true;
        if self.tracked == index
            && let Some(first) = self.satellites_wanted().first()
        {
            self.track(*first);
        }
        self.say(format!(
            "{} is out of the list. Add satellite brings it back",
            satellite.name
        ));
    }

    /// Takes over what the other threads have loaded.
    pub fn follow_catalog(&mut self) {
        if let Some(result) = self.catalog.names.as_ref().and_then(arrived) {
            self.catalog.names = None;
            match result {
                Ok(all) => self.catalog.all = all,
                Err(e) => self.catalog.problem = Some(e),
            }
        }
        let mut done = Vec::new();
        self.catalog.adding.retain(|(entry, awaited)| {
            let result = arrived(awaited);
            let waits = result.is_none();
            done.extend(result.map(|r| (entry.clone(), r)));
            waits
        });
        for (entry, result) in done {
            match result {
                Ok(line) => self.note_satellite(entry.number, &line),
                Err(e) => {
                    log::warn!(target: "satellites", "{e}");
                    self.say(format!("{} was not added: {e}", entry.name));
                    self.catalog.problem = Some(e);
                }
            }
        }
    }

    /// Adds what was typed, if only one satellite is meant.
    pub fn add_found(&mut self) {
        let text = self.text(FIND).to_string();
        let found = self.satellites_to_add(&text);
        let exact =
            |e: &&Entry| plain(&e.name) == plain(&text) || e.number.to_string() == text.trim();
        let one = found.iter().find(exact).or(match &found[..] {
            [one] => Some(one),
            _ => None,
        });
        if let Some(one) = one.filter(|_| !text.trim().is_empty()) {
            self.add_satellite(&one.clone());
        }
    }

    /// The satellites to choose from: those that fit what was typed, or those that the app knows and that are not in the
    /// list.
    pub fn satellites_to_add(&self, text: &str) -> Vec<Entry> {
        let known = (0..SATELLITES.len()).map(|i| {
            let s = &SATELLITES[i];
            let entry = Entry {
                number: s.number,
                name: s.name.into(),
                others: String::new(),
            };
            (i, entry)
        });
        if plain(text).is_empty() {
            return known
                .filter(|k| !self.has_satellite(k.0))
                .map(|k| k.1)
                .collect();
        }
        let mut found: Vec<Entry> = self.catalog.find(text).into_iter().cloned().collect();
        // The list has some under a name that hams use rather.
        for entry in &mut found {
            if let Some(known) = SATELLITES.iter().find(|s| s.number == entry.number)
                && known.name != entry.name
            {
                let other = std::mem::replace(&mut entry.name, known.name.into());
                entry.others = match entry.others.is_empty() {
                    true => other,
                    false => format!("{other}, {}", entry.others),
                };
            }
        }
        // Those that the app knows work without internet too.
        let wanted = plain(text);
        let missing: Vec<Entry> = known
            .map(|k| k.1)
            .filter(|e| plain(&e.name).contains(&wanted) || e.number.to_string() == wanted)
            .filter(|e| !found.iter().any(|f| f.number == e.number))
            .collect();
        found.extend(missing);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::{Device, Running};

    const NAMES: &str = r#"[
        {"norad_cat_id": 7530, "name": "AO-7", "names": "AMSAT-OSCAR 7", "status": "in orbit"},
        {"norad_cat_id": 24278, "name": "FO-29", "names": "JAS-2\r\nFUJI 3", "status": "in orbit"},
        {"norad_cat_id": 1, "name": "AO-0", "names": "", "status": "re-entered"},
        {"norad_cat_id": 99001, "name": "AO-X", "names": "", "status": "in orbit"},
        {"norad_cat_id": null, "name": "AO-Y", "names": "", "status": "in orbit"},
        {"norad_cat_id": 77, "name": "LAO-7B", "names": "", "status": "in orbit"}
    ]"#;
    const SENDS: &str = r#"[
        {"description": "Telemetry", "alive": true, "status": "active", "downlink_low": 145900000, "downlink_high": null,
         "uplink_low": null, "mode": "BPSK", "invert": false, "service": "Amateur"},
        {"description": "Off", "alive": false, "status": "inactive", "downlink_low": 1, "mode": "FM"},
        {"description": "Transponder", "alive": true, "status": "active", "downlink_low": 145950000,
         "downlink_high": 145970000, "uplink_low": 435130000, "uplink_high": 435150000, "mode": null, "invert": true}
    ]"#;

    #[test]
    fn finds_a_satellite_however_it_is_typed() {
        let catalog = Catalog {
            all: entries(NAMES).unwrap(),
            ..Default::default()
        };
        assert_eq!(catalog.all.len(), 3);
        let names = |text: &str| -> Vec<String> {
            let found = catalog.find(text).into_iter();
            found.map(|e| e.name.clone()).collect()
        };
        assert_eq!(names("ao 7"), ["AO-7", "LAO-7B"]);
        assert_eq!(names("fuji"), ["FO-29"]);
        assert_eq!(names("24278"), ["FO-29"]);
        assert!(names("nothing").is_empty());
    }

    #[test]
    fn reads_what_a_satellite_sends_on() {
        let entry = entries(NAMES).unwrap().remove(0);
        let line = described(&entry, SENDS).unwrap();
        let made = satellite(424_242, &line.to_string()).unwrap();
        // The app knows an AO-7 already.
        assert_eq!(made.name, "AO-7 (424242)");
        let names: Vec<_> = made.channels.iter().map(|c| c.name).collect();
        assert_eq!(names, ["Transponder", "Telemetry"]);
        let send = made.send_for(145.965).unwrap();
        assert!((send - 435.135).abs() < 1e-6, "{send}");
        assert!(satellite(1, "{}").is_none() && satellite(1, "out").is_none());
    }

    #[gpui::test]
    fn a_satellite_is_added_and_taken_out(cx: &mut gpui::TestAppContext) {
        let mut app = Running::start(cx, Device::Computer);
        app.fill();
        let entry = Entry {
            number: 424_242,
            name: "Test-1".into(),
            others: String::new(),
        };
        app.look(|s| {
            let before = s.satellites_wanted().len();
            s.note_satellite(entry.number, &described(&entry, SENDS).unwrap());
            assert_eq!(s.satellites_wanted().len(), before + 1);
            assert_eq!(SATELLITES[s.tracked].name, "Test-1");
            let index = s.tracked;
            s.remove_satellite(index);
            assert_eq!(s.satellites_wanted().len(), before);
            assert!(s.tracked != index);

            // One that came with the app.
            let iss = SATELLITES.iter().position(|s| s.name == "ISS").unwrap();
            s.remove_satellite(iss);
            assert!(!s.has_satellite(iss));
            let offered = s.satellites_to_add("");
            let again = offered.iter().find(|e| e.name == "ISS").unwrap().clone();
            s.add_satellite(&again);
            assert!(s.has_satellite(iss));

            // One that sends on nothing that is known.
            let line = json!({"name": "Test-2", "weather": false, "channels": []});
            s.note_satellite(424_243, &line);
            s.tune_to_satellite();
        });
        app.wait(0.2);
    }
}
