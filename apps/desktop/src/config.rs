// SPDX-License-Identifier: MPL-2.0

//! The settings kept between two starts: one `name = value` per line.

use std::collections::BTreeMap;
use std::path::PathBuf;

use perfect_sdr_engine::Mode;

use crate::scope::Palette;

/// How many radios on the network are remembered.
pub const RADIOS: usize = 4;

/// A radio on the network and what was last heard on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Remembered {
    /// `host:port`, empty if there is none.
    pub address: String,
    pub frequency: f64,
    pub mode: Mode,
    /// 0 to 100.
    pub volume: f32,
}

impl Default for Remembered {
    fn default() -> Self {
        Self {
            address: String::new(),
            frequency: 100e6,
            mode: Mode::Wfm,
            volume: 60.0,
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
    fn parse(text: &str) -> Option<Self> {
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

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// `radio.NUMBER.NAME` in the file, the first one without `radio.1.`.
    pub radios: [Remembered; RADIOS],
    pub palette: Palette,
    pub peak_hold: bool,
    pub names: bool,
    pub help: bool,
    /// Whether other programs on this computer may control the app.
    pub mcp: bool,
    /// Sizes of the boxes that were changed, by name; `size.NAME` in the file.
    pub sizes: BTreeMap<String, f32>,
    /// How spectrum and waterfall look, where it was changed; `view.NAME` in the file.
    pub view: BTreeMap<String, String>,
    /// The parts that have a window of their own; `window.NAME` in the file.
    pub windows: BTreeMap<String, Place>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            radios: Default::default(),
            palette: Palette::Theme,
            peak_hold: true,
            names: true,
            help: false,
            mcp: false,
            sizes: BTreeMap::new(),
            view: BTreeMap::new(),
            windows: BTreeMap::new(),
        }
    }
}

impl Config {
    /// Finds places for the addresses, each at its old one if it is known, and returns them in the same order.
    /// An address that finds no place is left out.
    pub fn place(&mut self, addresses: &[String]) -> Vec<usize> {
        let mut places: Vec<usize> = Vec::new();
        for address in addresses {
            let known = |r: &Remembered| r.address == *address;
            if self
                .radios
                .iter()
                .enumerate()
                .any(|(i, r)| known(r) && places.contains(&i))
            {
                continue;
            }
            let free = |i: &usize| !places.contains(i);
            let given = |i: &usize| addresses.contains(&self.radios[*i].address);
            let place = self
                .radios
                .iter()
                .position(known)
                .or_else(|| (0..RADIOS).find(|i| free(i) && self.radios[*i].address.is_empty()))
                .or_else(|| (0..RADIOS).rev().find(|i| free(i) && !given(i)));
            if let Some(place) = place {
                if self.radios[place].address != *address {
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

/// Where everything the app keeps is.
pub fn folder() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let folder = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map_or_else(|| home.join("AppData/Roaming"), PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from)
    };
    Some(folder.join("perfect-sdr"))
}

/// The folder of the desktop for music.
pub fn music_folder() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    let named = std::fs::read_to_string(home.join(".config/user-dirs.dirs"))
        .ok()
        .and_then(|text| {
            let line = text
                .lines()
                .find_map(|l| l.strip_prefix("XDG_MUSIC_DIR="))?;
            Some(PathBuf::from(
                line.trim_matches('"')
                    .replace("$HOME", &home.to_string_lossy()),
            ))
        });
    named.unwrap_or_else(|| home.join("Music"))
}

fn path() -> Option<PathBuf> {
    Some(folder()?.join("desktop.conf"))
}

pub fn load() -> Config {
    parse(
        &path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default(),
    )
}

pub fn save(config: &Config) {
    let Some(path) = path() else { return };
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, format(config)));
    if let Err(e) = result {
        eprintln!("cannot save the settings in {}: {e}", path.display());
    }
}

fn format(c: &Config) -> String {
    let mut text = String::new();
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
            "{start}address = {}\n{start}frequency = {}\n{start}mode = {}\n{start}volume = {}\n",
            r.address,
            r.frequency,
            r.mode.label(),
            r.volume
        );
    }
    text += &format!(
        "colors = {}\npeak_hold = {}\nnames = {}\nhelp = {}\nmcp = {}\n",
        c.palette.label(),
        c.peak_hold,
        c.names,
        c.help,
        c.mcp
    );
    for (name, size) in &c.sizes {
        text += &format!("size.{name} = {size}\n");
    }
    for (name, value) in &c.view {
        text += &format!("view.{name} = {value}\n");
    }
    for (name, p) in &c.windows {
        let state = if p.full { "full" } else { "normal" };
        text += &format!(
            "window.{name} = {} {} {} {} {state} {}\n",
            p.x, p.y, p.width, p.height, p.monitor
        );
    }
    text
}

/// Ignores what it does not understand, so a damaged file never stops the app.
fn parse(text: &str) -> Config {
    let mut c = Config::default();
    let number = |v: &str| v.parse::<f64>().ok().filter(|n| n.is_finite());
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
        match name {
            "address" => r.address = value.to_string(),
            "frequency" => {
                r.frequency = number(value)
                    .filter(|hz| (24e6..=1766e6).contains(hz))
                    .unwrap_or(r.frequency)
            }
            "mode" => {
                r.mode = Mode::ALL
                    .into_iter()
                    .find(|m| m.label() == value)
                    .unwrap_or(r.mode)
            }
            "volume" => r.volume = number(value).map_or(r.volume, |v| v.clamp(0.0, 100.0) as f32),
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
            _ => {
                if let Some(name) = name.strip_prefix("size.") {
                    let size = number(value).filter(|s| (0.0..=10_000.0).contains(s));
                    c.sizes.extend(size.map(|s| (name.to_string(), s as f32)));
                } else if let Some(name) = name.strip_prefix("view.") {
                    c.view.insert(name.to_string(), value.to_string());
                } else if let Some(name) = name.strip_prefix("window.") {
                    let place = Place::parse(value);
                    c.windows.extend(place.map(|p| (name.to_string(), p)));
                }
            }
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip_and_damage() {
        let config = Config {
            radios: [
                Remembered::default(),
                Remembered {
                    address: "radio.local:1234".into(),
                    frequency: 145.65e6,
                    mode: Mode::Nfm,
                    volume: 33.0,
                },
                Remembered::default(),
                Remembered::default(),
            ],
            palette: Palette::Green,
            peak_hold: false,
            names: false,
            help: true,
            mcp: true,
            sizes: BTreeMap::from([("pass map".into(), 301.5)]),
            view: BTreeMap::from([("Style".into(), "Filled".into())]),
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
}
