// SPDX-License-Identifier: MPL-2.0

//! Radios that people everywhere share through SpyServer, and the public list of them.
//!
//! The list is loaded from airspy.com when somebody opens it, not before. Nothing is sent to the radios until one is
//! chosen: their owners do not want programs that try them all.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use perfect_sdr_engine::spyserver;
use perfect_sdr_orbit::Location;
use serde_json::{Value, json};

use crate::logbook::distance;
use crate::orbit_data::agent;
use crate::station::*;
use crate::tablet::Sheet;

/// The field for what is looked for.
pub const FIND: &str = "Find a public radio";
const SOURCE: &str = "https://airspy.com/directory/status.json";
/// The places change all the time, but nobody needs them by the second.
const FRESH: Duration = Duration::from_secs(120);
pub const ABOUT: &str = "People everywhere share these radios with SpyServer. Some do not answer. The list comes from \
    airspy.com, and the owner of a radio sees your internet address when you connect.";
/// As many are shown; who wants others can look for them.
pub const MOST: usize = 60;
/// What owners leave in the form when they fill in nothing.
const NOTHING: [&str; 3] = ["no description", "anonymous", "none"];

/// A radio in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub address: String,
    /// What the owner wrote about it, or what it is.
    pub name: String,
    pub antenna: String,
    pub kind: String,
    /// In Hz.
    pub range: (f64, f64),
    /// Where it is tuned to at the moment, in Hz.
    pub center: f64,
    /// Whether whoever is connected may tune it.
    pub can_tune: bool,
    pub place: Option<Location>,
    pub taken: u64,
    pub places: u64,
    /// How long one may listen; 0 is without a limit.
    pub minutes: u64,
}

impl Shared {
    fn read(server: &Value) -> Option<Self> {
        let text = |key: &str| {
            // Whoever wrote it may have written anything.
            let text = server[key].as_str().unwrap_or_default();
            let plain: String = text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
            match NOTHING.contains(&plain.to_lowercase().as_str()) {
                true => String::new(),
                false => plain.chars().take(160).collect(),
            }
        };
        let hz = |key: &str| server[key].as_f64().filter(|n| *n >= 0.0);
        let host = text("streamingHost");
        let port = server["streamingPort"]
            .as_u64()
            .filter(|p| (1..65_536).contains(p))?;
        let allowed = |c: char| c.is_ascii_alphanumeric() || ".-:".contains(c);
        if host.is_empty() || !host.chars().all(allowed) || server["online"] == false {
            return None;
        }
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host
        };
        let kind = match server["deviceType"].as_str() {
            Some("AirspyHF+") => "Airspy HF+".to_string(),
            Some("AirspyOne") => "Airspy".to_string(),
            _ => text("deviceType"),
        };
        let part = |key: &str| server["antennaLocation"][key].as_f64();
        let place = match (part("lat"), part("long")) {
            (Some(latitude), Some(longitude))
                if latitude.abs() <= 90.0
                    && longitude.abs() <= 180.0
                    && (latitude, longitude) != (0.0, 0.0) =>
            {
                Some(Location {
                    latitude,
                    longitude,
                    height: 0.0,
                })
            }
            _ => None,
        };
        let name = [text("generalDescription"), text("ownerName"), kind.clone()];
        Some(Self {
            address: format!("{}{host}:{port}", spyserver::SCHEME),
            name: name.into_iter().find(|n| !n.is_empty())?,
            antenna: text("antennaType"),
            kind,
            range: (hz("minimumFrequency")?, hz("maximumFrequency")?),
            center: hz("currentCenterFrequency")?,
            can_tune: server["fullControlAllowed"] == true,
            place,
            taken: server["currentClientCount"].as_u64().unwrap_or(0),
            places: server["maxClients"].as_u64().unwrap_or(0),
            minutes: server["maxSessionDuration"].as_u64().unwrap_or(0),
        })
    }

    pub fn free(&self) -> u64 {
        self.places.saturating_sub(self.taken)
    }

    /// In km from the station.
    fn distance(&self, home: Option<Location>) -> Option<f64> {
        distance(&self.place?.grid(), home?)
    }

    /// Everything that helps to choose, in one line.
    pub fn about(&self, home: Option<Location>) -> String {
        let mhz = |hz: f64| (hz / 1e4).round() / 100.0;
        let mut parts = Vec::new();
        if self.kind != self.name {
            parts.push(self.kind.clone());
        }
        parts.push(format!(
            "{} to {} MHz",
            mhz(self.range.0),
            mhz(self.range.1)
        ));
        match (self.distance(home), self.place) {
            (Some(km), _) => parts.push(format!("{km:.0} km away")),
            (None, Some(place)) => parts.push(place.grid()[..4].to_string()),
            _ => {}
        }
        parts.push(match self.free() {
            0 => "all places taken".into(),
            free => format!("{free} of {} free", self.places),
        });
        if self.minutes > 0 {
            parts.push(format!("up to {} min", self.minutes));
        }
        if !self.antenna.is_empty() {
            parts.push(self.antenna.clone());
        }
        parts.join(", ")
    }

    /// Whether it fits all words. A number is a frequency in MHz.
    fn fits(&self, wanted: &str) -> bool {
        let grid = self.place.map(|p| p.grid()).unwrap_or_default();
        let all = format!(
            "{} {} {} {grid} {}",
            self.name, self.antenna, self.kind, self.address
        );
        let all = all.to_lowercase();
        wanted.to_lowercase().split_whitespace().all(|word| {
            let number = word.replace(',', ".").parse::<f64>().ok();
            number.is_some_and(|n| (self.range.0..=self.range.1).contains(&(n * 1e6)))
                || word == "mhz"
                || (number.is_none() && all.contains(word))
        })
    }
}

fn read(text: &str) -> Option<Vec<Shared>> {
    let list: Value = serde_json::from_str(text).ok()?;
    let mut all: Vec<Shared> = Vec::new();
    for radio in list["servers"].as_array()?.iter().filter_map(Shared::read) {
        if all.iter().all(|r| r.address != radio.address) {
            all.push(radio);
        }
    }
    Some(all)
}

fn ask(source: &str) -> Result<Vec<Shared>, String> {
    let problem = |e: ureq::Error| match e {
        ureq::Error::StatusCode(code) => format!("The list of radios answers with error {code}"),
        _ => "The list of radios does not answer. It needs the internet".to_string(),
    };
    let mut answer = agent().get(source).call().map_err(problem)?;
    let text = answer.body_mut().read_to_string().map_err(problem)?;
    read(&text).ok_or("The list of radios has changed and cannot be read".into())
}

/// How most stations on this frequency are heard.
fn usual_mode(hz: f64) -> Mode {
    match hz / 1e6 {
        mhz if mhz < 1.8 => Mode::Am,
        mhz if (87.5..108.0).contains(&mhz) => Mode::Wfm,
        mhz if (108.0..137.0).contains(&mhz) => Mode::Am,
        mhz if mhz >= 26.9 => Mode::Nfm,
        mhz if mhz >= 10.0 => Mode::Usb,
        _ => Mode::Lsb,
    }
}

#[derive(Default)]
pub struct Directory {
    /// Whether the list is open on a phone, which has no sheets.
    pub open: bool,
    coming: Option<Receiver<Result<Vec<Shared>, String>>>,
    loaded: Option<Instant>,
    pub all: Vec<Shared>,
    pub problem: Option<String>,
}

impl Directory {
    pub fn is_loading(&self) -> bool {
        self.coming.is_some()
    }

    #[cfg(test)]
    pub fn fill(&mut self, text: &str) {
        (self.all, self.loaded) = (read(text).unwrap(), Some(Instant::now()));
    }
}

impl Station {
    /// Loads the list if there is none or an old one.
    pub fn load_shared(&mut self) {
        let is_fresh = self.directory.loaded.is_some_and(|t| t.elapsed() < FRESH);
        if self.directory.is_loading() || is_fresh {
            return;
        }
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(ask(SOURCE));
        });
        self.directory.coming = Some(result);
        self.directory.problem = None;
    }

    /// Opens the list, wherever the app is.
    pub fn show_shared(&mut self) {
        self.dialog = Some(Dialog::Radios);
        self.tablet.wanted = Some(Sheet::SharedRadios);
        self.directory.open = !self.tablet.on;
        self.load_shared();
    }

    /// Takes the list when it is there.
    pub fn follow_directory(&mut self) {
        let Some(coming) = &self.directory.coming else {
            return;
        };
        let result = match coming.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The list of radios broke off".into()),
        };
        self.directory.coming = None;
        match result {
            Ok(all) => (self.directory.all, self.directory.loaded) = (all, Some(Instant::now())),
            Err(problem) => self.directory.problem = Some(problem),
        }
    }

    /// The radios that fit, those with a free place first, then the near ones.
    pub fn shared_radios(&self, wanted: &str) -> Vec<&Shared> {
        let home = self.location();
        let mut all: Vec<_> = self
            .directory
            .all
            .iter()
            .filter(|r| r.fits(wanted))
            .collect();
        all.sort_by_cached_key(|r| {
            let far = r.distance(home).map_or(u64::MAX, |km| km as u64);
            (r.free() == 0, far, r.name.to_lowercase())
        });
        all
    }

    /// What is said above the list.
    pub fn directory_words(&self) -> String {
        let all = self.directory.all.len();
        let found = self.shared_radios(self.text(FIND)).len();
        match &self.directory.problem {
            _ if self.directory.is_loading() && all == 0 => "Loading the list".into(),
            Some(problem) => problem.clone(),
            None if found > MOST => format!("{found} radios, the first {MOST} are shown"),
            None if found == 1 => "1 radio".into(),
            None => format!("{found} radios"),
        }
    }

    /// Connects a radio of the list. One that was never used begins where it is tuned to, because there is something to
    /// hear with its antenna.
    pub fn connect_shared(&mut self, address: &str) {
        let is_known = (0..ADDRESSES.len())
            .any(|d| crate::config::is_same(self.address(d), address))
            || self
                .config
                .used
                .iter()
                .any(|u| crate::config::is_same(&u.0, address));
        let radio = self.directory.all.iter().find(|r| r.address == address);
        let center = radio.map(|r| r.center).filter(|_| !is_known);
        self.connect_again(address);
        let device =
            (0..ADDRESSES.len()).find(|d| crate::config::is_same(self.address(*d), address));
        if let (Some(center), Some(device)) = (center, device)
            && self.radio(device).is_some()
        {
            self.tune_radio(device, center);
            self.set_mode(usual_mode(center));
        }
    }

    /// The owner of a radio may let it receive only a part of what it could, which is known once it is connected.
    /// Receivers outside of it go into its middle.
    pub fn stay_with_owner(&mut self, device: usize) {
        let Some(radio) = self.radio(device).filter(|r| r.is_shared()) else {
            return;
        };
        let Some((low, high)) = radio.range() else {
            return;
        };
        let mut moved = false;
        for rx in &mut self.receivers {
            if rx.device == device && !(low..=high).contains(&rx.received()) {
                rx.frequency = ((low + high) / 2e3).round() * 1e3;
                rx.mode = usual_mode(rx.frequency);
                rx.width = rx.mode.width();
                moved = true;
            }
        }
        if moved {
            self.say(format!(
                "The owner of this radio lets it receive {:.3} to {:.3} MHz",
                low / 1e6,
                high / 1e6
            ));
            self.sync();
        }
    }

    pub fn shared_json(&self, wanted: &str, most: usize) -> Value {
        let home = self.location();
        let found = self.shared_radios(wanted);
        let radios: Vec<Value> = found
            .iter()
            .take(most)
            .map(|r| {
                json!({
                    "address": r.address,
                    "name": r.name,
                    "receiver": r.kind,
                    "antenna": r.antenna,
                    "range_hz": [r.range.0, r.range.1],
                    "tuned_to_hz": r.center,
                    "can_be_tuned": r.can_tune,
                    "grid": r.place.map(|p| p.grid()),
                    "distance_km": r.distance(home).map(f64::round),
                    "free_places": r.free(),
                    "places": r.places,
                    "minutes_allowed": (r.minutes > 0).then_some(r.minutes),
                })
            })
            .collect();
        json!({
            "loading": self.directory.is_loading(),
            "problem": self.directory.problem,
            "found": found.len(),
            "radios": radios,
        })
    }
}

#[cfg(test)]
pub const LIST: &str = r#"{"servers": [
    {"streamingHost": "192.0.2.1", "streamingPort": 5555, "online": true, "ownerName": "anonymous",
     "ownerEmail": "somebody@example.com", "generalDescription": "no description", "antennaType": "",
     "deviceType": "AirspyHF+", "minimumFrequency": 500, "maximumFrequency": 260000000,
     "currentCenterFrequency": 7100000, "fullControlAllowed": true, "currentClientCount": 1, "maxClients": 1,
     "maxSessionDuration": 0, "antennaLocation": {"lat": 48.8, "long": 2.3}},
    {"streamingHost": "192.0.2.2", "streamingPort": 5556, "online": true, "ownerName": "Q1ABC",
     "generalDescription": "Discone\non the roof", "antennaType": "Discone", "deviceType": "RTL-SDR",
     "minimumFrequency": 24000000, "maximumFrequency": 1800000000, "currentCenterFrequency": 145500000,
     "fullControlAllowed": true, "currentClientCount": 0, "maxClients": 3, "maxSessionDuration": 30,
     "antennaLocation": {"lat": 41.0, "long": 29.0}},
    {"streamingHost": "192.0.2.3", "streamingPort": 5555, "online": true, "ownerName": "Q2ABC",
     "generalDescription": "", "antennaType": "", "deviceType": "AirspyOne", "minimumFrequency": 99900000,
     "maximumFrequency": 107900000, "currentCenterFrequency": 103900000, "fullControlAllowed": false,
     "currentClientCount": 0, "maxClients": 50, "maxSessionDuration": 0, "antennaLocation": {"lat": 0, "long": 0}},
    {"streamingHost": "192.0.2.4", "streamingPort": 5555, "online": false},
    {"streamingHost": "a b/../", "streamingPort": 5555, "online": true}]}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let all = read(LIST).unwrap();
        let names: Vec<&str> = all.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Airspy HF+", "Discone on the roof", "Q2ABC"]);
        assert_eq!(all[1].address, "sdr://192.0.2.2:5556");
        assert_eq!(all[0].about(None), "0 to 260 MHz, JN18, all places taken");
        let home = Location::from_grid("KN41");
        let about = all[1].about(home);
        assert!(about.starts_with("RTL-SDR, 24 to 1800 MHz, "), "{about}");
        assert!(
            about.ends_with(" km away, 3 of 3 free, up to 30 min, Discone"),
            "{about}"
        );
        assert_eq!(
            all[2].about(home),
            "Airspy, 99.9 to 107.9 MHz, 50 of 50 free"
        );
        assert!(read("<html>").is_none());
        assert_eq!(read(r#"{"servers": []}"#), Some(Vec::new()));
    }

    #[test]
    fn finds_words_and_frequencies() {
        let all = read(LIST).unwrap();
        let found = |text: &str| -> Vec<usize> { (0..3).filter(|i| all[*i].fits(text)).collect() };
        assert_eq!(found(""), [0, 1, 2]);
        assert_eq!(found("7.1"), [0]);
        assert_eq!(found("145,5 MHz"), [0, 1]);
        assert_eq!(found("hf+"), [0]);
        assert_eq!(found("ROOF 435"), [1]);
        assert_eq!(found("kn"), [1]);
        assert_eq!(found("roof 5"), [0; 0]);
    }

    #[test]
    fn chooses_the_usual_mode() {
        let modes = [0.8e6, 7.1e6, 14.2e6, 27.2e6, 100e6, 120e6, 145.5e6].map(usual_mode);
        use Mode::*;
        assert!(modes == [Am, Lsb, Usb, Nfm, Wfm, Am, Nfm]);
    }
}
