// SPDX-License-Identifier: MPL-2.0

//! Every satellite that sends something, and the favorites among them.
//!
//! Names, frequencies and first orbits come from the database of SatNOGS (https://db.satnogs.org, CC BY-SA 4.0). They are
//! loaded all at once when the Satellites screen of a computer is used, and kept for a week. Nothing about the user is sent.
//!
//! Each favorite is one line of the settings, `set.Satellite NUMBER`, so that it also reaches the other devices: what the
//! satellite is called and sends on, or [`OUT`].

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, UNIX_EPOCH};

use perfect_sdr_orbit::Orbit;
use serde_json::{Value, json};

use crate::orbit::{self, BUILT_IN, Channel, SATELLITES, Satellite};
use crate::orbit_data::{agent, folder, keep};
use crate::station::Station;

/// The field with the name to look for.
pub const FIND: &str = "Find a satellite";
const KEY: &str = "Satellite ";
/// Says that a satellite is not in the list, although its group is.
const OUT: &str = "out";
const SOURCE: &str = "https://db.satnogs.org/api";
const FILE: &str = "satellites.json";
const WEEK: Duration = Duration::from_secs(7 * 86_400);
/// Seconds until it is tried again.
const PAUSE: f64 = 600.0;
/// More frequencies than this are not of use to anybody.
const CHANNELS: usize = 12;

/// A satellite of the database.
#[derive(Clone, Debug)]
pub struct Entry {
    pub number: u64,
    pub name: String,
    /// Other names it has.
    pub others: String,
    /// What it sends on, as it is kept in the settings.
    line: Value,
    /// Name and lines of its orbit.
    tle: Option<[String; 3]>,
    /// It stands still over the equator.
    pub fixed: bool,
    pub sends: bool,
    pub pictures: bool,
    pub weather: bool,
    /// What it is found by.
    words: [String; 3],
}

/// Something that another thread brings, once.
type Awaited<T> = Receiver<Result<T, String>>;

#[derive(Default)]
pub struct Catalog {
    all: Vec<Arc<Entry>>,
    /// When it was loaded, in seconds since 1970.
    time: f64,
    /// When that was last tried.
    tried: f64,
    coming: Option<Awaited<(Vec<Entry>, f64)>>,
    pub problem: Option<String>,
}

/// Which satellites of the whole list are shown.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Only {
    #[default]
    All,
    /// One can send to it.
    Talk,
    Pictures,
    Weather,
    Fixed,
}

impl Entry {
    fn new(
        number: u64,
        name: String,
        others: String,
        line: Value,
        tle: Option<[String; 3]>,
    ) -> Self {
        let channels = line["channels"].as_array().map_or(&[][..], Vec::as_slice);
        let sends = channels.iter().any(|c| c["up"].is_string());
        let pictures = channels.iter().any(|c| {
            let named = c["name"].as_str().is_some_and(|n| n.contains("SSTV"));
            c["mode"] == "SSTV" || named
        });
        let weather = line["weather"] == true;
        let orbit = tle.as_ref().and_then(|[n, a, b]| Orbit::from_tle(n, a, b));
        let words = [plain(&name), plain(&others), number.to_string()];
        Self {
            number,
            name,
            others,
            line,
            tle,
            fixed: orbit.is_some_and(|o| o.stationary),
            sends,
            pictures,
            weather,
            words,
        }
    }

    /// Its bands in MHz, for the list.
    pub fn bands(&self) -> String {
        let mut all: Vec<u64> = Vec::new();
        for channel in self.line["channels"].as_array().into_iter().flatten() {
            let mhz = channel["down"].as_f64().unwrap_or_default() as u64;
            if !all.contains(&mhz) {
                all.push(mhz);
            }
        }
        all.truncate(3);
        let all: Vec<String> = all.iter().map(u64::to_string).collect();
        format!("{} MHz", all.join(", "))
    }

    fn is_one_of(&self, only: Only) -> bool {
        match only {
            Only::All => true,
            Only::Talk => self.sends,
            Only::Pictures => self.pictures,
            Only::Weather => self.weather,
            Only::Fixed => self.fixed,
        }
    }

    fn rank(&self, text: &str) -> Option<u8> {
        let [name, others, number] = &self.words;
        Some(match () {
            _ if name == text || number == text => 0,
            _ if name.starts_with(text) => 1,
            _ if others.starts_with(text) => 2,
            _ if name.contains(text) || others.contains(text) => 3,
            _ => return None,
        })
    }

    fn to_json(&self) -> Value {
        json!({
            "number": self.number, "name": self.name, "others": self.others, "line": self.line, "tle": self.tle,
        })
    }

    fn from_json(it: &Value) -> Option<Self> {
        let text = |v: &Value| Some(v.as_str()?.to_string());
        let tle = |v: &Value| Some([text(&v[0])?, text(&v[1])?, text(&v[2])?]);
        Some(Self::new(
            it["number"].as_u64()?,
            text(&it["name"])?,
            text(&it["others"])?,
            it["line"].clone(),
            tle(&it["tle"]),
        ))
    }
}

impl Catalog {
    pub fn is_loading(&self) -> bool {
        self.coming.is_some()
    }

    /// Those that fit what was typed; the ones that begin with it first.
    pub fn find(&self, text: &str, only: Only) -> Vec<Arc<Entry>> {
        let text = plain(text);
        let fits = self.all.iter().filter(|e| e.is_one_of(only));
        let mut found: Vec<(u8, &Arc<Entry>)> =
            fits.filter_map(|e| Some((e.rank(&text)?, e))).collect();
        found.sort_by_key(|f| f.0);
        found.into_iter().map(|f| f.1.clone()).collect()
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

/// The satellites that are up there and send, out of the answers of the database: satellites, transmitters and orbits.
fn entries([satellites, transmitters, orbits]: &[String; 3]) -> Option<Vec<Entry>> {
    let read = |text: &str| serde_json::from_str::<Vec<Value>>(text).ok();
    let mut sends: HashMap<u64, Vec<Value>> = HashMap::new();
    for t in read(transmitters)? {
        if let Some(number) = t["norad_cat_id"].as_u64() {
            sends.entry(number).or_default().push(t);
        }
    }
    let mut tles: HashMap<u64, [String; 3]> = HashMap::new();
    for t in read(orbits)? {
        let line = |key: &str| t[key].as_str().unwrap_or_default().to_string();
        if let Some(number) = t["norad_cat_id"].as_u64() {
            let name = line("tle0").trim_start_matches("0 ").to_string();
            tles.insert(number, [name, line("tle1"), line("tle2")]);
        }
    }
    let mut all: Vec<Entry> = Vec::new();
    for s in read(satellites)? {
        let Some(number) = s["norad_cat_id"].as_u64() else {
            continue;
        };
        let text = |key: &str| s[key].as_str().unwrap_or_default().trim().to_string();
        let gone = s["status"] == "re-entered" || s["status"] == "launch failed";
        // Numbers that the database made up have no orbit.
        if gone || (90_000..100_000).contains(&number) || text("name").is_empty() {
            continue;
        }
        let (mut name, mut others) = (text("name"), text("names").replace(['\r', '\n'], ", "));
        // The database has some under a name that hams use rather.
        let known = BUILT_IN.iter().find(|s| s.number == number);
        if let Some(known) = known.filter(|k| k.name != name) {
            let other = std::mem::replace(&mut name, known.name.into());
            others = match others.is_empty() {
                true => other,
                false => format!("{other}, {others}"),
            };
        }
        // What the app knows by itself was looked through by a person.
        let line = match known {
            Some(known) => line_of(known),
            None => described(&name, sends.get(&number).map_or(&[][..], Vec::as_slice)),
        };
        if line["channels"].as_array().is_some_and(|c| !c.is_empty()) {
            all.push(Entry::new(number, name, others, line, tles.remove(&number)));
        }
    }
    // Those that only have a number for a name go last.
    let place = |e: &Entry| {
        (
            e.name.starts_with(|c: char| c.is_ascii_digit()),
            e.words[0].clone(),
        )
    };
    all.sort_by_cached_key(place);
    Some(all)
}

/// What was kept if it is not old, otherwise that of the database, and when it was loaded.
fn load_all(source: &str, folder: &Path) -> Result<(Vec<Entry>, f64), String> {
    let path = folder.join(FILE);
    let kept = || {
        let all: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
        let time = path.metadata().ok()?.modified().ok()?;
        let age = time.elapsed().unwrap_or_default();
        let time = time.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
        let all: Vec<Entry> = all.iter().filter_map(Entry::from_json).collect();
        (!all.is_empty()).then_some((all, time, age))
    };
    let old = match kept() {
        Some((all, time, age)) if age < WEEK => return Ok((all, time)),
        old => old,
    };
    let fresh = || {
        let ask = |what: &str| load(&format!("{source}/{what}/?format=json"));
        let answers = [ask("satellites")?, ask("transmitters")?, ask("tle")?];
        let all = entries(&answers).ok_or("SatNOGS sent something else than satellites")?;
        let lines: Vec<Value> = all.iter().map(Entry::to_json).collect();
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        keep(folder, FILE, &Value::from(lines).to_string())?;
        Ok((all, crate::station::now()))
    };
    // An old list is better than none.
    fresh().or_else(|e: String| old.map(|o| (o.0, o.1)).ok_or(e))
}

/// What a satellite sends on, from its transmitters in the database, as it is kept in the settings.
fn described(name: &str, transmitters: &[Value]) -> Value {
    let mut channels: Vec<(u8, Value)> = Vec::new();
    let mut weather = false;
    let works = |t: &&Value| t["alive"] == true && t["status"] == "active";
    for t in transmitters.iter().filter(works) {
        let mhz = |key: &str| t[key].as_f64().map(|hz| hz / 1e6);
        let Some(low) = mhz("downlink_low") else {
            continue;
        };
        let high = mhz("downlink_high").unwrap_or(low).max(low);
        let up = mhz("uplink_low").map(|u| (u + mhz("uplink_high").unwrap_or(u).max(u)) / 2.0);
        let wide = high > low && up.is_some();
        let mode = match t["mode"].as_str().unwrap_or_default() {
            _ if wide => "USB",
            "FM" | "FMN" | "" | "UNKNOWN" => "NFM",
            "SSB" | "LSB" | "USB" => "USB",
            other => other,
        };
        weather |= t["service"] == "Meteorological";
        let called = t["description"].as_str().unwrap_or_default().trim();
        let channel = json!({
            "name": if called.is_empty() { mode } else { called },
            "down": (low + high) / 2.0,
            "width": if wide { (high - low) * 1e3 } else { 0.0 },
            "up": up.map(|u| format!("{u:.4}")),
            "mode": mode,
            "straight": wide && t["invert"] != true,
        });
        let same = |c: &(u8, Value)| {
            ["down", "up", "mode"]
                .iter()
                .all(|k| c.1[*k] == channel[*k])
        };
        if !channels.iter().any(same) {
            // What one can talk through goes first, what no radio of a ham receives last.
            let rank = match mode {
                _ if low > 3_000.0 => 4,
                _ if up.is_some() => 0,
                "SSTV" | "LRPT" | "APT" => 1,
                "CW" | "USB" => 2,
                _ => 3,
            };
            channels.push((rank, channel));
        }
    }
    channels.sort_by_key(|c| c.0);
    channels.truncate(CHANNELS);
    let channels: Vec<Value> = channels.into_iter().map(|c| c.1).collect();
    json!({"name": name, "weather": weather, "channels": channels})
}

/// The same for a satellite that is known already.
fn line_of(satellite: &Satellite) -> Value {
    let channels: Vec<Value> = satellite
        .channels
        .iter()
        .map(|c| {
            let up = c.up.parse::<f64>().is_ok().then_some(c.up);
            json!({
                "name": c.name, "down": c.down, "width": c.width, "up": up, "mode": c.mode, "straight": c.straight,
            })
        })
        .collect();
    json!({"name": satellite.name, "weather": satellite.weather(), "channels": channels})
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

    /// Loads all satellites, if they are not there.
    pub fn load_catalog(&mut self) {
        let now = crate::station::now();
        // After a failure the source is left alone for a while.
        let early = (0.0..PAUSE).contains(&(now - self.catalog.tried));
        if !self.catalog.all.is_empty() || self.catalog.is_loading() || early {
            return;
        }
        self.catalog.tried = now;
        self.catalog.problem = None;
        self.catalog.coming = Some(start(|| {
            load_all(SOURCE, &folder().ok_or("there is no home folder")?)
        }));
    }

    /// The position of a satellite of the whole list, which is known to the app from then on.
    fn known(&mut self, entry: &Entry) -> Option<usize> {
        let find = || SATELLITES.iter().position(|s| s.number == entry.number);
        if find().is_none() {
            SATELLITES.learn(satellite(entry.number, &entry.line.to_string())?);
            self.sky.grow();
        }
        let index = find()?;
        // Its orbit is there at once; a newer one is loaded behind it.
        if let Some([name, first, second]) = &entry.tle
            && let Some(orbit) = Orbit::from_tle(name, first, second)
        {
            self.sky.give(index, orbit, self.catalog.time);
        }
        Some(index)
    }

    /// Follows a satellite of the whole list, whether it is a favorite or not.
    pub fn open_entry(&mut self, entry: &Entry) {
        if let Some(index) = self.known(entry) {
            self.track(index);
            self.sky.load(crate::station::now(), &[index]);
        }
    }

    /// Makes a satellite of the whole list a favorite or takes it out.
    pub fn star_entry(&mut self, entry: &Entry) {
        if let Some(index) = self.known(entry) {
            self.star(index);
        }
    }

    pub fn is_favorite(&self, number: u64) -> bool {
        let index = SATELLITES.iter().position(|s| s.number == number);
        index.is_some_and(|i| self.has_satellite(i))
    }

    pub fn star(&mut self, index: usize) {
        let satellite = &SATELLITES[index];
        let key = format!("{KEY}{}", satellite.number);
        let by_group = !satellite.added && self.is_on(satellite.list);
        let on = !self.has_satellite(index);
        match (on, by_group) {
            // Its group says the same.
            (true, true) | (false, false) => _ = self.config.set.remove(&key),
            (true, false) => _ = self.config.set.insert(key, line_of(satellite).to_string()),
            (false, true) => _ = self.config.set.insert(key, OUT.into()),
        }
        self.unsaved = true;
        if on {
            self.sky.load(crate::station::now(), &[index]);
        }
        self.say(match on {
            true => format!("{} is a favorite", satellite.name),
            false => format!("{} is no favorite any more", satellite.name),
        });
    }

    /// Takes over what the other thread has loaded.
    pub fn follow_catalog(&mut self) {
        if let Some(result) = self.catalog.coming.as_ref().and_then(arrived) {
            self.catalog.coming = None;
            match result {
                Ok((all, time)) => {
                    self.catalog.all = all.into_iter().map(Arc::new).collect();
                    self.catalog.time = time;
                }
                Err(e) => {
                    log::warn!(target: "satellites", "The list of all satellites: {e}");
                    self.catalog.problem = Some(e);
                }
            }
        }
    }

    /// The satellites that fit; without the internet those that came with the app.
    pub fn all_satellites(&self, text: &str, only: Only) -> Vec<Arc<Entry>> {
        if !self.catalog.all.is_empty() {
            return self.catalog.find(text, only);
        }
        let known = SATELLITES.iter().map(|s| {
            let mut entry = Entry::new(s.number, s.name.into(), String::new(), line_of(s), None);
            entry.fixed = s.name == "QO-100";
            Arc::new(entry)
        });
        let own = Catalog {
            all: known.collect(),
            ..Default::default()
        };
        own.find(text, only)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::Screen;
    use crate::test::{Device, Running};

    const NAMES: &str = r#"[
        {"norad_cat_id": 7530, "name": "OSCAR 7", "names": "AMSAT-OSCAR 7", "status": "in orbit"},
        {"norad_cat_id": 424242, "name": "FO-99", "names": "NEXUS\r\nFUJI 9", "status": "in orbit"},
        {"norad_cat_id": 1, "name": "AO-0", "names": "", "status": "re-entered"},
        {"norad_cat_id": 99001, "name": "AO-X", "names": "", "status": "in orbit"},
        {"norad_cat_id": null, "name": "AO-Y", "names": "", "status": "in orbit"},
        {"norad_cat_id": 78, "name": "Silent", "names": "", "status": "in orbit"},
        {"norad_cat_id": 77, "name": "LAO-7B", "names": "", "status": "in orbit"}
    ]"#;
    const SENDS: &str = r#"[
        {"norad_cat_id": 424242, "description": "Telemetry", "alive": true, "status": "active",
         "downlink_low": 145900000, "downlink_high": null, "uplink_low": null, "mode": "BPSK", "invert": false},
        {"norad_cat_id": 424242, "description": "Off", "alive": false, "status": "inactive", "downlink_low": 1},
        {"norad_cat_id": 424242, "description": "Transponder", "alive": true, "status": "active",
         "downlink_low": 145950000, "downlink_high": 145970000, "uplink_low": 435130000, "uplink_high": 435150000,
         "mode": null, "invert": true},
        {"norad_cat_id": 77, "description": "", "alive": true, "status": "active", "downlink_low": 145800000,
         "mode": "SSTV"}
    ]"#;
    const ORBITS: &str = r#"[{"norad_cat_id": 77, "tle0": "0 LAO-7B",
        "tle1": "1 43700U 18090A   26357.28890353  .00000160  00000-0  00000+0 0  9999",
        "tle2": "2 43700   0.0156 324.9935 0002578 351.2843 265.3598  1.00270353 29573"}]"#;

    fn all() -> Vec<Entry> {
        entries(&[NAMES, SENDS, ORBITS].map(String::from)).unwrap()
    }

    #[test]
    fn finds_a_satellite_however_it_is_typed() {
        let catalog = Catalog {
            all: all().into_iter().map(Arc::new).collect(),
            ..Default::default()
        };
        let names = |text: &str, only: Only| -> Vec<String> {
            let found = catalog.find(text, only).into_iter();
            found.map(|e| e.name.clone()).collect()
        };
        assert_eq!(names("", Only::All), ["AO-7", "FO-99", "LAO-7B"]);
        assert_eq!(names("ao 7", Only::All), ["AO-7", "LAO-7B"]);
        assert_eq!(names("oscar 7", Only::All), ["AO-7"]);
        assert_eq!(names("fuji", Only::All), ["FO-99"]);
        assert_eq!(names("424242", Only::All), ["FO-99"]);
        assert_eq!(names("", Only::Talk), ["AO-7", "FO-99"]);
        assert_eq!(names("", Only::Pictures), ["LAO-7B"]);
        assert_eq!(names("", Only::Fixed), ["LAO-7B"]);
        assert!(names("", Only::Weather).is_empty());
    }

    #[test]
    fn keeps_what_it_has_read() {
        for entry in all() {
            let again = Entry::from_json(&entry.to_json()).unwrap();
            assert_eq!(again.to_json(), entry.to_json());
            assert_eq!(again.fixed, entry.fixed);
        }
        assert!(entries(&["", "", ""].map(String::from)).is_none());
    }

    #[test]
    fn reads_what_a_satellite_sends_on() {
        let entry = all().remove(1);
        let made = satellite(424_242, &entry.line.to_string()).unwrap();
        let names: Vec<_> = made.channels.iter().map(|c| c.name).collect();
        assert_eq!(names, ["Transponder", "Telemetry"]);
        let send = made.send_for(145.965).unwrap();
        assert!((send - 435.135).abs() < 1e-6, "{send}");
        assert!(satellite(1, "{}").is_none() && satellite(1, "out").is_none());
        // The app knows an AO-7 already.
        let line = json!({"name": "AO-7", "channels": []}).to_string();
        assert_eq!(satellite(5, &line).unwrap().name, "AO-7 (5)");
    }

    #[gpui::test]
    fn a_satellite_becomes_a_favorite(cx: &mut gpui::TestAppContext) {
        let mut app = Running::start(cx, Device::Computer);
        app.fill();
        app.look(|s| {
            let before = s.satellites_wanted().len();
            for entry in all() {
                s.open_entry(&entry);
                assert_eq!(SATELLITES[s.tracked].number, entry.number);
            }
            assert_eq!(s.satellites_wanted().len(), before);
            let index = s.tracked;
            s.star(index);
            assert_eq!(s.satellites_wanted().len(), before + 1);
            assert!(s.is_favorite(77));
            s.star(index);
            assert!(!s.is_favorite(77));

            // One that came with the app.
            for on in [false, true] {
                let iss = SATELLITES.iter().position(|s| s.name == "ISS").unwrap();
                s.star(iss);
                assert_eq!(s.has_satellite(iss), on);
            }
            assert_eq!(s.satellites_wanted().len(), before);
        });
        app.wait(0.2);
    }

    #[gpui::test]
    fn every_kind_of_signal_has_a_page(cx: &mut gpui::TestAppContext) {
        let mut app = Running::start(cx, Device::Computer);
        app.fill();
        let count = SATELLITES.len();
        for index in 0..count {
            for channel in 0..SATELLITES[index].channels.len() {
                app.look(|s| {
                    s.show(Screen::Satellites);
                    s.track(index);
                    s.listen_to_channel(&SATELLITES[index].channels[channel]);
                    assert!(s.signal_shown().is_some());
                });
                app.wait(0.1);
                app.look(|s| {
                    assert!(s.leave_signal());
                    assert!(s.signal_shown().is_none());
                });
            }
        }
    }
}
