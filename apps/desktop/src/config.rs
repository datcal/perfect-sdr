// SPDX-License-Identifier: MPL-2.0

//! The settings kept between two starts: one `name = value` per line.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use perfect_sdr_engine::{MAX_CORRECTION, Mode, RANGE, full_address, spyserver};

use crate::scope::Palette;

/// How many radios on the network are remembered.
pub const RADIOS: usize = 4;

/// Frequencies outside of this are damage, in Hz. What a radio can receive is up to the radio.
const LOWEST: f64 = 100e3;
const HIGHEST: f64 = 6e9;

/// A radio on USB or on the network and what was last heard on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Remembered {
    /// `host:port`, empty if there is none.
    pub address: String,
    /// Connect it at the next start.
    pub connected: bool,
    pub frequency: f64,
    pub mode: Mode,
    /// 0 to 100.
    pub volume: f32,
    /// 0 to 100, 0 is automatic.
    pub gain: f32,
    /// How much too fast its clock runs, in millionths.
    pub ppm: f64,
    /// 0 to 100, 0 is off.
    pub squelch: f32,
    /// 0 both ears, 1 left, 2 right.
    pub output: usize,
    /// Width of the filter in kHz, 0 is the usual one of the mode.
    pub width: f64,
    /// Width of the part of the band that is shown, in Hz; 0 is all of it.
    pub span: f64,
}

/// A receiver that was open. The `receiver` lines keep their order.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// Position of its radio in [`Config::radios`].
    pub radio: usize,
    pub frequency: f64,
    pub mode: Mode,
    /// In kHz.
    pub width: f64,
    pub volume: f32,
    pub squelch: f32,
    pub output: usize,
    pub muted: bool,
    /// Whether the app muted it, because another radio has the sound.
    pub waiting: bool,
    pub selected: bool,
    /// What else is known about it, see `choice.rs`.
    pub marks: Vec<String>,
}

impl Heard {
    fn parse(text: &str) -> Option<Self> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let number = |i: usize, least: f64, most: f64| {
            let n = words.get(i)?.parse::<f64>().ok()?;
            (least..=most).contains(&n).then_some(n)
        };
        Some(Self {
            radio: number(0, 1.0, RADIOS as f64)? as usize - 1,
            frequency: number(1, LOWEST, HIGHEST)?,
            mode: Mode::ALL
                .into_iter()
                .find(|m| Some(&m.label()) == words.get(2))?,
            width: number(3, 0.0, 1000.0)?,
            volume: number(4, 0.0, 100.0)? as f32,
            squelch: number(5, 0.0, 100.0)? as f32,
            output: number(6, 0.0, 2.0)? as usize,
            muted: words[7..].contains(&"muted"),
            waiting: words[7..].contains(&"waiting"),
            selected: words[7..].contains(&"selected"),
            marks: words[7..]
                .iter()
                .filter(|w| !["muted", "waiting", "selected"].contains(w))
                .map(|w| w.to_string())
                .collect(),
        })
    }
}

/// The receivers to write: those that are open, and the old ones of radios that are left out this time.
///
/// While the app quits this runs once more after the radios are gone, so the open receivers also tell which old ones
/// are replaced.
pub fn receivers_to_keep(
    mut old: Vec<Heard>,
    open: Vec<Heard>,
    left_out: impl Fn(usize) -> bool,
) -> Vec<Heard> {
    old.retain(|h| left_out(h.radio) && open.iter().all(|o| o.radio != h.radio));
    old.extend(open);
    old
}

/// Leaves out receivers that are the same as an earlier one. Version 0.5.0 doubled them when it was closed.
fn without_doubles(receivers: Vec<Heard>) -> Vec<Heard> {
    let mut single: Vec<Heard> = Vec::new();
    for receiver in receivers {
        let same = |s: &&mut Heard| {
            **s == Heard {
                selected: s.selected,
                marks: s.marks.clone(),
                ..receiver.clone()
            }
        };
        match single.iter_mut().find(same) {
            Some(first) => {
                first.selected |= receiver.selected;
                first.marks.extend(receiver.marks);
            }
            None => single.push(receiver),
        }
    }
    single
}

impl std::fmt::Display for Heard {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "{} {} {} {} {} {} {}",
            self.radio + 1,
            self.frequency,
            self.mode.label(),
            self.width,
            self.volume,
            self.squelch,
            self.output
        )?;
        f.write_str(if self.muted { " muted" } else { "" })?;
        f.write_str(if self.waiting { " waiting" } else { "" })?;
        f.write_str(if self.selected { " selected" } else { "" })?;
        self.marks.iter().try_for_each(|m| write!(f, " {m}"))
    }
}

impl Default for Remembered {
    fn default() -> Self {
        Self {
            address: String::new(),
            connected: false,
            frequency: 100e6,
            mode: Mode::Wfm,
            volume: 60.0,
            gain: 0.0,
            ppm: 0.0,
            squelch: 0.0,
            output: 0,
            width: 0.0,
            span: 0.0,
        }
    }
}

/// A window of its own for a part of the app.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub full: bool,
    /// Identifies the monitor, empty if unknown.
    pub monitor: String,
}

impl Place {
    pub fn parse(text: &str) -> Option<Self> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let number = |i: usize, least: f32| {
            let n = words.get(i)?.parse::<f32>().ok()?;
            (least..=20_000.0).contains(&n).then_some(n)
        };
        Some(Self {
            x: number(0, -20_000.0)?,
            y: number(1, -20_000.0)?,
            width: number(2, 100.0)?,
            height: number(3, 100.0)?,
            full: words.get(4) == Some(&"full"),
            monitor: words.get(5).unwrap_or(&"").to_string(),
        })
    }
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let state = if self.full { "full" } else { "normal" };
        write!(
            f,
            "{} {} {} {} {state} {}",
            self.x, self.y, self.width, self.height, self.monitor
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Names the files that this computer writes, see `docs/storage.md`.
    pub device: String,
    /// `radio.NUMBER.NAME` in the file, the first one without `radio.1.`.
    pub radios: [Remembered; RADIOS],
    /// Addresses that worked before and when, the latest first; one `used` line in the file for each.
    pub used: Vec<(String, f64)>,
    /// The receivers of these radios; one `receiver` line in the file for each.
    pub receivers: Vec<Heard>,
    pub palette: Palette,
    pub peak_hold: bool,
    pub names: bool,
    pub help: bool,
    /// Whether other programs on this computer may control the app.
    pub mcp: bool,
    /// Whether the person was told that error reports are not sent.
    pub told_reports: bool,
    /// Sizes of the boxes that were changed, by name; `size.NAME` in the file.
    pub sizes: BTreeMap<String, f32>,
    /// How spectrum and waterfall look, where it was changed; `view.NAME` in the file.
    pub view: BTreeMap<String, String>,
    /// Everything else that was changed; `set.NAME` in the file. [`crate::keep`] knows what the names mean.
    pub set: BTreeMap<String, String>,
    /// The parts that have a window of their own; `window.NAME` in the file.
    pub windows: BTreeMap<String, Place>,
    /// Saved arrangements by name, see `layouts.rs`.
    pub layouts: BTreeMap<String, String>,
    /// The main window; `main_window` in the file.
    pub main: Option<Place>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device: String::new(),
            radios: Default::default(),
            used: Vec::new(),
            receivers: Vec::new(),
            palette: Palette::Theme,
            peak_hold: true,
            names: true,
            help: false,
            mcp: false,
            told_reports: false,
            sizes: BTreeMap::new(),
            view: BTreeMap::new(),
            set: BTreeMap::new(),
            windows: BTreeMap::new(),
            layouts: BTreeMap::new(),
            main: None,
        }
    }
}

/// So many addresses that worked are remembered.
const USED: usize = 8;

impl Config {
    /// Notes that a radio answered at this address, if that was not noted in the last `seconds`. Returns whether
    /// something has changed.
    pub fn note_used(&mut self, address: &str, time: f64, seconds: f64) -> bool {
        let old = self.used.iter().position(|u| is_same(&u.0, address));
        if old.is_some_and(|i| (time - self.used[i].1).abs() < seconds) {
            return false;
        }
        if let Some(i) = old {
            self.used.remove(i);
        }
        self.used.insert(0, (address.to_string(), time));
        self.used.truncate(USED);
        true
    }

    /// Keeps one of several radios with the same address: the connected one, otherwise the first.
    fn merge_doubles(&mut self) {
        for first in 0..RADIOS {
            for second in first + 1..RADIOS {
                let [a, b] = [first, second].map(|i| &self.radios[i]);
                if a.address.is_empty() || !is_same(&a.address, &b.address) {
                    continue;
                }
                let gone = if b.connected && !a.connected {
                    first
                } else {
                    second
                };
                self.radios[gone] = Remembered::default();
                self.receivers.retain(|r| r.radio != gone);
            }
        }
    }

    /// Finds places for the addresses, each at its old one if it is known, and returns them in the same order.
    /// An address that finds no place is left out.
    pub fn place(&mut self, addresses: &[String]) -> Vec<usize> {
        let mut places: Vec<usize> = Vec::new();
        for address in addresses {
            let known = |r: &Remembered| is_same(&r.address, address);
            if self
                .radios
                .iter()
                .enumerate()
                .any(|(i, r)| known(r) && places.contains(&i))
            {
                continue;
            }
            let free = |i: &usize| !places.contains(i);
            let given = |i: &usize| {
                addresses
                    .iter()
                    .any(|a| is_same(a, &self.radios[*i].address))
            };
            let place = self
                .radios
                .iter()
                .position(known)
                .or_else(|| (0..RADIOS).find(|i| free(i) && self.radios[*i].address.is_empty()))
                .or_else(|| (0..RADIOS).rev().find(|i| free(i) && !given(i)));
            if let Some(place) = place {
                if !known(&self.radios[place]) {
                    self.radios[place] = Remembered {
                        address: address.clone(),
                        ..Default::default()
                    };
                }
                places.push(place);
            }
        }
        places
    }
}

/// Host and port of a radio on the network, with the usual port if none is named. `None` if this is no such address.
/// The host of a SpyServer keeps its `sdr://`, which tells it from the others.
pub fn host_and_port(address: &str) -> Option<(String, String)> {
    let full = full_address(address);
    let (scheme, rest) = match spyserver::without_scheme(&full) {
        Some(rest) => (spyserver::SCHEME, rest),
        None => ("", full.as_str()),
    };
    let (host, port) = rest.rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let fits = !host.is_empty()
        && !host.contains(|c: char| c.is_whitespace() || c == '/')
        && !crate::usb::is_address(&full);
    (fits && port.parse::<u16>().is_ok()).then(|| (format!("{scheme}{host}"), port.into()))
}

/// Whether two addresses mean the same radio, also if only one of them names the usual port.
pub fn is_same(a: &str, b: &str) -> bool {
    a == b || full_address(a) == full_address(b)
}

/// The home folder of the person. Tests have one of their own, so that they never touch real settings and contacts.
pub fn home() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(crate::test::home());
    #[cfg(not(test))]
    std::env::home_dir()
}

/// A folder that the system names in a variable, or else its usual place in the home folder.
pub fn named(variable: &str, usual: &Path) -> PathBuf {
    let named = std::env::var_os(variable).filter(|_| !cfg!(test));
    named.map_or_else(|| usual.into(), PathBuf::from)
}

/// Where everything the app keeps is.
pub fn folder() -> Option<PathBuf> {
    let home = home()?;
    let folder = if cfg!(target_vendor = "apple") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        named("APPDATA", &home.join("AppData/Roaming"))
    } else {
        named("XDG_CONFIG_HOME", &home.join(".config"))
    };
    Some(folder.join("perfect-sdr"))
}

fn path() -> Option<PathBuf> {
    Some(folder()?.join("desktop.conf"))
}

pub fn load() -> Config {
    let path = path();
    let file = path.as_deref().map(std::fs::read);
    let (bytes, readable) = match file {
        Some(Ok(bytes)) => (bytes, true),
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {
            log::error!(target: "settings", "Cannot read the settings: {e}");
            (Vec::new(), false)
        }
        _ => (Vec::new(), true),
    };
    let mut config = parse(&String::from_utf8_lossy(&bytes));
    if let Some(path) = path.filter(|_| !readable || is_damaged(&bytes, &config)) {
        set_aside(&path);
    }
    if config.device.is_empty() {
        config.device = perfect_sdr_logbook::new_id();
    }
    config
}

/// Whether the file has something in it that is no text, or nothing that is a setting.
fn is_damaged(bytes: &[u8], read: &Config) -> bool {
    let is_text = std::str::from_utf8(bytes).is_ok_and(|t| !t.contains('\0'));
    !is_text || !bytes.trim_ascii().is_empty() && format(read) == format(&parse(""))
}

/// Keeps a damaged file under another name, because the next one takes its place.
fn set_aside(path: &Path) {
    let old = path.with_extension("conf.damaged");
    match std::fs::rename(path, &old) {
        Ok(()) => log::warn!(
            target: "settings",
            "The settings file is damaged. What could be read is used, the old file is {}",
            old.display()
        ),
        Err(e) => log::error!(target: "settings", "Cannot rename {}: {e}", path.display()),
    }
}

pub fn save(config: &Config) -> Result<(), String> {
    let Some(path) = path() else {
        return Err("There is no home folder".into());
    };
    perfect_sdr_logbook::write_safely(&path, format(config).as_bytes())
        .map_err(|e| format!("The settings could not be saved in {}: {e}", path.display()))
}

fn format(c: &Config) -> String {
    // Every value is one line, or a text from outside could change other settings.
    let line = |text: &str| text.replace(|c: char| c.is_control(), " ");
    let mut text = format!("device = {}\n", line(&c.device));
    for (i, r) in c.radios.iter().enumerate() {
        if i > 0 && *r == Remembered::default() {
            continue;
        }
        let start = if i == 0 {
            String::new()
        } else {
            format!("radio.{}.", i + 1)
        };
        text += &format!(
            "{start}address = {}\n{start}connected = {}\n{start}frequency = {}\n{start}mode = {}\n{start}volume = {}\n",
            line(&r.address),
            r.connected,
            r.frequency,
            r.mode.label(),
            r.volume
        );
        text += &format!(
            "{start}gain = {}\n{start}squelch = {}\n{start}output = {}\n{start}width = {}\n{start}span = {}\n{start}ppm = {}\n",
            r.gain, r.squelch, r.output, r.width, r.span, r.ppm
        );
    }
    for (address, time) in &c.used {
        text += &format!("used = {time:.0} {}\n", line(address));
    }
    for receiver in &c.receivers {
        text += &format!("receiver = {receiver}\n");
    }
    text += &format!(
        "colors = {}\npeak_hold = {}\nnames = {}\nhelp = {}\nmcp = {}\ntold_reports = {}\n",
        c.palette.label(),
        c.peak_hold,
        c.names,
        c.help,
        c.mcp,
        c.told_reports
    );
    for (name, size) in &c.sizes {
        text += &format!("size.{name} = {size}\n");
    }
    for (name, value) in &c.view {
        text += &format!("view.{name} = {value}\n");
    }
    for (name, value) in &c.set {
        text += &format!("set.{} = {}\n", line(name), line(value));
    }
    for (name, p) in &c.windows {
        text += &format!("window.{name} = {p}\n");
    }
    for (name, layout) in &c.layouts {
        text += &format!("layout.{} = {}\n", line(name), line(layout));
    }
    if let Some(p) = &c.main {
        text += &format!("main_window = {p}\n");
    }
    text
}

/// Ignores what it does not understand, so a damaged file never stops the app.
fn parse(text: &str) -> Config {
    let mut c = Config::default();
    let number = |v: &str| v.parse::<f64>().ok().filter(|n| n.is_finite());
    let mut told = [false; RADIOS];
    for (name, value) in text
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(n, v)| (n.trim(), v.trim()))
    {
        let (place, name) = name
            .strip_prefix("radio.")
            .and_then(|n| n.split_once('.'))
            .and_then(|(place, name)| Some((place.parse::<usize>().ok()?.checked_sub(1)?, name)))
            .unwrap_or((0, name));
        let Some(r) = c.radios.get_mut(place) else {
            continue;
        };
        let percent = |old: f32| number(value).map_or(old, |v| v.clamp(0.0, 100.0) as f32);
        match name {
            // It becomes the name of a file.
            "device" if value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => {
                c.device = value.to_string()
            }
            "address" => r.address = value.to_string(),
            "connected" => {
                r.connected = value == "true";
                told[place] = true;
            }
            "span" => {
                r.span = number(value)
                    .filter(|s| (0.0..=100e6).contains(s))
                    .unwrap_or(r.span)
            }
            "used" => {
                if let Some((time, address)) = value.split_once(' ')
                    && let Some(time) = number(time)
                    && c.used.len() < USED
                {
                    c.used.push((address.trim().to_string(), time));
                }
            }
            "receiver" => c.receivers.extend(Heard::parse(value)),
            "main_window" => c.main = Place::parse(value),
            "frequency" => {
                r.frequency = number(value)
                    .filter(|hz| (RANGE.0..=RANGE.1).contains(hz))
                    .unwrap_or(r.frequency)
            }
            "mode" => {
                r.mode = Mode::ALL
                    .into_iter()
                    .find(|m| m.label() == value)
                    .unwrap_or(r.mode)
            }
            "volume" => r.volume = percent(r.volume),
            "gain" => r.gain = percent(r.gain),
            "ppm" => {
                r.ppm = number(value)
                    .filter(|p| p.abs() <= MAX_CORRECTION)
                    .unwrap_or(r.ppm)
            }
            "squelch" => r.squelch = percent(r.squelch),
            "output" => r.output = value.parse().ok().filter(|o| *o < 3).unwrap_or(r.output),
            "width" => {
                r.width = number(value)
                    .filter(|w| (0.0..=1000.0).contains(w))
                    .unwrap_or(r.width)
            }
            // Before there were themes, "palette" was always there, with Thermal if nobody had chosen.
            "palette" if value == "Thermal" => {}
            "palette" | "colors" => {
                c.palette = Palette::ALL
                    .into_iter()
                    .find(|p| p.label() == value)
                    .unwrap_or(c.palette)
            }
            "peak_hold" => c.peak_hold = value.parse().unwrap_or(c.peak_hold),
            "names" => c.names = value.parse().unwrap_or(c.names),
            "help" => c.help = value.parse().unwrap_or(c.help),
            "mcp" => c.mcp = value.parse().unwrap_or(c.mcp),
            "told_reports" => c.told_reports = value.parse().unwrap_or(c.told_reports),
            _ => {
                if let Some(name) = name.strip_prefix("size.") {
                    let size = number(value).filter(|s| (0.0..=10_000.0).contains(s));
                    c.sizes.extend(size.map(|s| (name.to_string(), s as f32)));
                } else if let Some(name) = name.strip_prefix("view.") {
                    c.view.insert(name.to_string(), value.to_string());
                } else if let Some(name) = name.strip_prefix("set.") {
                    c.set.insert(name.to_string(), value.to_string());
                } else if let Some(name) = name.strip_prefix("layout.") {
                    c.layouts.insert(name.to_string(), value.to_string());
                } else if let Some(name) = name.strip_prefix("window.") {
                    let place = Place::parse(value);
                    c.windows.extend(place.map(|p| (name.to_string(), p)));
                }
            }
        }
    }
    c.receivers = without_doubles(c.receivers);
    // Older versions did not say it. A radio somebody added is wanted.
    for (r, told) in c.radios.iter_mut().zip(told) {
        r.connected = !r.address.is_empty() && (r.connected || !told);
    }
    c.merge_doubles();
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip_and_damage() {
        let config = Config {
            device: "0b1f-22".into(),
            radios: [
                Remembered::default(),
                Remembered {
                    address: "radio.local:1234".into(),
                    connected: true,
                    frequency: 145.65e6,
                    mode: Mode::Nfm,
                    volume: 33.0,
                    gain: 58.0,
                    ppm: -12.5,
                    squelch: 18.0,
                    output: 2,
                    width: 12.5,
                    span: 480e3,
                },
                Remembered {
                    address: "usb:1".into(),
                    ..Default::default()
                },
                Remembered::default(),
            ],
            used: vec![("nas.local".into(), 1000.0)],
            receivers: vec![
                Heard {
                    radio: 1,
                    frequency: 145.65e6,
                    mode: Mode::Nfm,
                    width: 12.5,
                    volume: 33.0,
                    squelch: 18.0,
                    output: 2,
                    muted: false,
                    waiting: false,
                    selected: false,
                    marks: vec!["on:sstv".into(), "heard".into()],
                },
                Heard {
                    radio: 1,
                    frequency: 7.1e6,
                    mode: Mode::Lsb,
                    width: 2.7,
                    volume: 50.0,
                    squelch: 0.0,
                    output: 2,
                    muted: true,
                    waiting: true,
                    selected: true,
                    marks: Vec::new(),
                },
            ],
            palette: Palette::Green,
            peak_hold: false,
            names: false,
            help: true,
            mcp: true,
            told_reports: true,
            sizes: BTreeMap::from([("pass map".into(), 301.5)]),
            view: BTreeMap::from([("Style".into(), "Filled".into())]),
            set: BTreeMap::from([
                ("Callsign".into(), "TA0ABC".into()),
                ("Height, m".into(), "a = b".into()),
            ]),
            windows: BTreeMap::from([(
                "radio 2".into(),
                Place {
                    x: -1920.0,
                    y: 0.0,
                    width: 1100.0,
                    height: 640.5,
                    full: true,
                    monitor: "abc-1".into(),
                },
            )]),
            layouts: BTreeMap::from([("Two radios.".into(), "{\"a\":\"x = 1\"}".into())]),
            main: Place::parse("0 0 1600 1000 normal"),
        };
        assert_eq!(parse(&format(&config)), config);
        assert_eq!(
            parse(
                "frequency = 9e99\nvolume = NaN\nhelp = perhaps\nsize.map = -3\nwindow.map = 1 2 3\nnonsense"
            ),
            Config::default()
        );
        assert_eq!(
            parse("radio.0.volume = 1\nradio.9.volume = 1\nradio.x = 1"),
            Config::default()
        );
        assert_eq!(
            parse(
                "receiver = 1\nreceiver = 9 1e8 NFM 15 50 0 0\nreceiver = 1 1e8 XX 15 50 0 0\nreceiver = \nconnected = true"
            ),
            Config::default()
        );
    }

    #[test]
    fn saving_again_does_not_double_the_receivers() {
        let read = |text: &str| parse(text).receivers;
        let open =
            read("receiver = 1 1e8 WFM 180 20 0 1 selected\nreceiver = 1 101e6 WFM 180 20 0 1");
        let other = read("receiver = 2 145e6 NFM 15 50 0 0");
        let old = [other.clone(), open.clone()].concat();
        // While it runs only radio 2 is left out. When it quits all radios are gone, but not the receivers.
        let once = receivers_to_keep(old.clone(), open.clone(), |radio| radio == 1);
        let twice = receivers_to_keep(once.clone(), open.clone(), |_| true);
        assert_eq!(once, old);
        assert_eq!(twice, old);
    }

    #[test]
    fn doubled_receivers_become_single_again() {
        let left = "receiver = 1 1e8 WFM 180 20 0 1";
        let other = "receiver = 1 101e6 WFM 180 20 0 1";
        let c = parse(&format!("{left}\n{other}\n{left} selected\n{other}\n"));
        assert_eq!(
            c.receivers,
            parse(&format!("{left} selected\n{other}")).receivers
        );
        assert_eq!(c.receivers.len(), 2);
    }

    #[test]
    fn radios_of_an_older_version_are_connected() {
        let c = parse("address = a:1\nradio.2.address = b:1\nradio.2.connected = false");
        assert_eq!(c.radios.map(|r| r.connected), [true, false, false, false]);
    }

    #[test]
    fn a_radio_is_there_only_once() {
        let mut c = parse(
            "address = nas.local\nconnected = false\nradio.2.address = nas.local:1234\nradio.2.frequency = 7100000\n\
             radio.3.address = nas.local:1235\nradio.4.address = usb:1\nreceiver = 2 7100000 LSB 2.7 50 0 0",
        );
        // The connected one stays, with its receivers.
        let addresses = c.radios.clone().map(|r| r.address);
        assert_eq!(addresses, ["", "nas.local:1234", "nas.local:1235", "usb:1"]);
        assert_eq!(c.radios[1].frequency, 7.1e6);
        assert_eq!(c.receivers.len(), 1);
        assert_eq!(c.place(&["NAS.local".to_string()]), [1]);
        let c = parse(
            "address = nas.local\nradio.2.address = nas.local:1234\nreceiver = 2 7100000 LSB 2.7 50 0 0",
        );
        assert_eq!(c.radios[0].address, "nas.local");
        assert!(c.radios[1].address.is_empty() && c.receivers.is_empty());
    }

    #[test]
    fn a_damaged_file_is_kept() {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-config-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("desktop.conf");
        std::fs::write(&path, "rubbish").unwrap();
        set_aside(&path);
        assert!(!path.exists());
        let old = std::fs::read_to_string(folder.join("desktop.conf.damaged")).unwrap();
        assert_eq!(old, "rubbish");
        let damaged = |bytes: &[u8]| is_damaged(bytes, &parse(&String::from_utf8_lossy(bytes)));
        assert!(damaged(b"rubbish") && damaged(b"\0\0\0") && damaged(b"names = false\n\xff\xfe"));
        // One of an older version, or written by hand, says no device.
        assert!(!damaged(b"") && !damaged(b"\n") && !damaged(b"names = false\n"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_text_cannot_change_other_settings() {
        let mut config = Config::default();
        let set = |text: &str| BTreeMap::from([("Folder".to_string(), text.to_string())]);
        config.set = set("music\nmcp = true\rhelp = true");
        let read = parse(&format(&config));
        assert!(!read.mcp && !read.help);
        assert_eq!(read.set, set("music mcp = true help = true"));
        assert_eq!(parse("device = ../../x").device, "");
    }

    #[test]
    fn finds_places_for_addresses() {
        let given = |list: &[&str]| -> Vec<String> { list.iter().map(|a| a.to_string()).collect() };
        // Written by the version that knew only one radio.
        let mut c = parse("address = a:1\nfrequency = 98800000\nvolume = 20");
        assert_eq!(c.place(&given(&["b:1", "a:1", "b:1"])), [1, 0]);
        assert_eq!(c.radios[0].frequency, 98.8e6);
        assert_eq!(c.radios[1].address, "b:1");
        assert_eq!(c.place(&given(&["c:1", "d:1"])), [2, 3]);
        // All places are taken: the last one goes, but never one that was asked for as well.
        assert_eq!(c.place(&given(&["e:1", "d:1"])), [2, 3]);
        assert_eq!(c.radios[2].address, "e:1");
    }

    #[test]
    fn remembers_addresses_that_worked() {
        let mut c = Config::default();
        assert!(c.note_used("nas.local", 1000.0, 600.0));
        assert!(!c.note_used("nas.local:1234", 1100.0, 600.0));
        assert!(c.note_used("192.0.2.4:99", 1200.0, 600.0));
        assert!(c.note_used("nas.local", 2000.0, 600.0));
        let used = [
            ("nas.local".to_string(), 2000.0),
            ("192.0.2.4:99".to_string(), 1200.0),
        ];
        assert_eq!(c.used, used);
        assert_eq!(parse(&format(&c)).used, used);
        for i in 0..20 {
            c.note_used(&format!("192.0.2.{i}"), 3000.0, 600.0);
        }
        assert_eq!(c.used.len(), USED);
        assert!(
            parse("used = \nused = x nas.local\nused = 5")
                .used
                .is_empty()
        );
    }
}
