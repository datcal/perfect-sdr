// SPDX-License-Identifier: MPL-2.0

//! Themes: how the whole app looks, read from the files described in `themes/README.md`.
//!
//! A theme only holds values and names of drawing styles, never code. A mistake in a file costs one value, not the
//! theme, and is reported in one line. Everything runs on the thread of the windows, so the theme in use is kept
//! per thread and can be asked for from any drawing code.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use toml::{Table, Value};

/// The version of the file format this app knows.
const FORMAT: i64 = 1;
pub const DEFAULT: &str = "Graphite";
pub const DEFAULT_FONT: &str = "Roboto";

const GRAPHITE: &str = include_str!("../../../themes/graphite.toml");
const BUILT_IN: [&str; 4] = [
    GRAPHITE,
    include_str!("../../../themes/night-station.toml"),
    include_str!("../../../themes/space-postcard.toml"),
    include_str!("../../../themes/amber-and-walnut.toml"),
];

macro_rules! colors {
    ($($name:ident),* $(,)?) => {
        /// The colors by what they are for, as `0xrrggbb`.
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub struct Colors { $(pub $name: u32),* }

        impl Colors {
            fn read(theme: &Table) -> Self {
                Self { $($name: color(&theme["color"][stringify!($name)])),* }
            }
        }
    };
}

colors!(
    background,
    panel,
    header,
    section,
    line,
    edge,
    text,
    text_dim,
    text_soft,
    text_faint,
    text_strong,
    button,
    button_hover,
    button_lit,
    row_selected,
    selected,
    selected_text,
    accent,
    accent_text,
    popup,
    input,
    input_line,
    mark,
    well,
    slider,
    thumb,
    transmit,
    transmit_ready,
    transmit_text,
    transmit_panel,
);

macro_rules! styles {
    ($(#[$note:meta])* $kind:ident { $($name:ident = $text:literal),* $(,)? }) => {
        $(#[$note])*
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub enum $kind { $($name),* }

        impl $kind {
            const NAMES: &[&str] = &[$($text),*];

            fn read(value: &Value) -> Self {
                match value.as_str() {
                    $(Some($text) => Self::$name,)*
                    _ => unreachable!("checked before"),
                }
            }
        }
    };
}

styles!(
    /// How the spectrum is drawn.
    Signal { Trace = "trace", Glow = "glow", Ridge = "ridge", Bars = "bars", Filled = "filled", Colored = "colored" }
);
styles!(
    /// The signal meter of the selected receiver.
    Meter { Bar = "bar", Needle = "needle", Segments = "segments", Arc = "arc" }
);
styles!(
    /// The large frequency.
    Digits { Plain = "plain", Tiles = "tiles", SevenSegment = "seven_segment" }
);
styles!(Buttons {
    Flat = "flat",
    Lamp = "lamp"
});
styles!(Frame {
    None = "none",
    Wood = "wood",
    Stripes = "stripes"
});
styles!(Texture {
    None = "none",
    Brushed = "brushed"
});

const STYLES: [(&str, &[&str]); 6] = [
    ("signal", Signal::NAMES),
    ("meter", Meter::NAMES),
    ("digits", Digits::NAMES),
    ("buttons", Buttons::NAMES),
    ("frame", Frame::NAMES),
    ("texture", Texture::NAMES),
];

const RANGES: [(&str, &str, f64, f64); 5] = [
    ("font", "size", 12.0, 16.0),
    ("font", "numbers_size", 28.0, 44.0),
    ("font", "numbers_weight", 100.0, 900.0),
    ("shape", "radius", 0.0, 12.0),
    ("shape", "button_radius", 0.0, 22.0),
];

/// Every value of a theme, ready to draw with.
#[derive(Clone, PartialEq, Debug)]
pub struct Theme {
    pub color: Colors,
    pub radios: [u32; 4],
    pub sea: u32,
    pub land: u32,
    pub font: String,
    pub size: f32,
    pub numbers: String,
    pub numbers_weight: f32,
    pub numbers_size: f32,
    pub radius: f32,
    pub button_radius: f32,
    pub signal: Signal,
    pub meter: Meter,
    pub digits: Digits,
    pub buttons: Buttons,
    pub frame: Frame,
    pub texture: Texture,
    /// Weak, medium and strong.
    pub levels: [u32; 3],
    /// Dial of the needle meter: ground, numbers, numbers above S9.
    pub face: [u32; 3],
    pub frame_colors: [u32; 3],
    pub plot: u32,
    pub grid: u32,
    pub glow: u32,
    pub hold: u32,
    /// From weak to strong; empty for the color of the radio.
    pub gradient: Vec<u32>,
    pub palette: Vec<(f32, u32)>,
}

impl Theme {
    /// Reads a table in which every value is there and was checked.
    fn read(t: &Table) -> Self {
        let number = |section: &str, key: &str| amount(&t[section][key]).unwrap_or_default() as f32;
        let text = |key: &str| t["font"][key].as_str().unwrap_or(DEFAULT_FONT).to_string();
        let list = |section: &str, key: &str| -> Vec<u32> {
            let values = t[section][key].as_array();
            values.into_iter().flatten().map(color).collect()
        };
        let three = |section: &str, keys: [&str; 3]| keys.map(|k| color(&t[section][k]));
        let (radios, frame) = (list("radio", "colors"), list("frame", "colors"));
        let steps = t["waterfall"]["palette"].as_array();
        let step = |s: &Value| (amount(&s[0]).unwrap_or_default() as f32, color(&s[1]));
        let style = &t["style"];
        Self {
            color: Colors::read(t),
            radios: std::array::from_fn(|i| radios[i]),
            sea: color(&t["map"]["sea"]),
            land: color(&t["map"]["land"]),
            font: text("ui"),
            size: number("font", "size"),
            numbers: text("numbers"),
            numbers_weight: number("font", "numbers_weight"),
            numbers_size: number("font", "numbers_size"),
            radius: number("shape", "radius"),
            button_radius: number("shape", "button_radius"),
            signal: Signal::read(&style["signal"]),
            meter: Meter::read(&style["meter"]),
            digits: Digits::read(&style["digits"]),
            buttons: Buttons::read(&style["buttons"]),
            frame: Frame::read(&style["frame"]),
            texture: Texture::read(&style["texture"]),
            levels: three("meter", ["weak", "medium", "strong"]),
            face: three("meter", ["face", "face_text", "face_strong"]),
            frame_colors: std::array::from_fn(|i| frame[i]),
            plot: color(&t["signal"]["background"]),
            grid: color(&t["signal"]["grid"]),
            glow: color(&t["signal"]["glow"]),
            hold: color(&t["signal"]["hold"]),
            gradient: list("signal", "gradient"),
            palette: steps.into_iter().flatten().map(step).collect(),
        }
    }
}

fn amount(value: &Value) -> Option<f64> {
    value
        .as_float()
        .or(value.as_integer().map(|n| n as f64))
        .filter(|n| n.is_finite())
}

fn color(value: &Value) -> u32 {
    hex(value).expect("checked before")
}

fn hex(value: &Value) -> Option<u32> {
    let digits = value.as_str()?.strip_prefix('#')?;
    let right = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
    right.then(|| u32::from_str_radix(digits, 16).ok())?
}

/// `t` = 0 is `a`, 1 is `b`.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let part = |shift: u32| {
        let [a, b] = [a, b].map(|c| (c >> shift & 0xff) as f32);
        ((a + (b - a) * t.clamp(0.0, 1.0)).round() as u32) << shift
    };
    part(16) | part(8) | part(0)
}

/// Color between evenly spaced ones.
pub fn blend(colors: &[u32], t: f32) -> u32 {
    let at = t.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let i = (at as usize).min(colors.len().saturating_sub(2));
    mix(
        colors[i],
        *colors.get(i + 1).unwrap_or(&colors[i]),
        at - i as f32,
    )
}

/// Says what is wrong with a value, in the words of someone who writes a theme.
fn check(section: &str, key: &str, value: &Value) -> Result<(), String> {
    let colors = |least: usize, most: usize| match value.as_array() {
        Some(list)
            if (least..=most).contains(&list.len()) && list.iter().all(|c| hex(c).is_some()) =>
        {
            Ok(())
        }
        _ if least == most => Err(format!("{least} colors like \"#1e90ff\" are needed")),
        _ => Err("must be a list of colors like \"#1e90ff\"".into()),
    };
    match (section, key) {
        ("radio", "colors") => colors(4, 4),
        ("frame", "colors") => colors(3, 3),
        ("signal", "gradient") => match value.as_array().map(Vec::len) {
            Some(1) => Err("one color is not a gradient, use none or at least two".into()),
            _ => colors(0, 32),
        },
        ("waterfall", "palette") => {
            let step = |s: &Value| {
                let step = s.as_array().filter(|s| s.len() == 2)?;
                hex(&step[1])?;
                amount(&step[0])
            };
            let places: Option<Vec<f64>> = value
                .as_array()
                .and_then(|steps| steps.iter().map(step).collect());
            let places = places.ok_or("each step must look like [0.5, \"#1e90ff\"]")?;
            let rising = places.windows(2).all(|p| p[0] < p[1]);
            if places.len() < 2 || places[0] != 0.0 || places.last() != Some(&1.0) || !rising {
                return Err("must start at 0.0, end at 1.0 and rise in between".into());
            }
            Ok(())
        }
        ("style", _) => {
            let names = STYLES.iter().find(|s| s.0 == key).map_or(&[][..], |s| s.1);
            match value.as_str() {
                Some(name) if names.contains(&name) => Ok(()),
                _ => Err(format!("use one of {}", names.join(", "))),
            }
        }
        ("font", "ui" | "numbers") => match value.as_str() {
            Some(name) if !name.trim().is_empty() => Ok(()),
            _ => Err("must be the name of a font".into()),
        },
        ("font" | "shape", _) => {
            let (.., low, high) = RANGES
                .into_iter()
                .find(|r| r.0 == section && r.1 == key)
                .ok_or("unknown")?;
            match amount(value) {
                Some(n) if (low..=high).contains(&n) => Ok(()),
                _ => Err(format!("must be a number from {low} to {high}")),
            }
        }
        _ => hex(value)
            .map(|_| ())
            .ok_or("must be a color like \"#1e90ff\"".into()),
    }
}

/// Removes what cannot be used and says why.
fn clean(mut theme: Table) -> (Table, Vec<String>) {
    let known: Table = graphite();
    let mut problems = Vec::new();
    theme.retain(|key, value| {
        let problem = match (key, known.get(key)) {
            ("format", _) => match value.as_integer() {
                Some(1..=FORMAT) => None,
                Some(newer) if newer > FORMAT => Some(format!(
                    "format: {newer} is newer than this app, unknown parts are left out"
                )),
                _ => Some(format!("format: must be {FORMAT}")),
            },
            ("name" | "extends" | "author" | "license", _) => match value.as_str() {
                Some(text) if !text.trim().is_empty() => None,
                _ => Some(format!("{key}: must be text")),
            },
            (section, Some(Value::Table(known))) => match value.as_table_mut() {
                Some(values) => {
                    values.retain(|name, value| {
                        let result = if known.contains_key(name) {
                            check(section, name, value)
                        } else {
                            Err("unknown".into())
                        };
                        if let Err(e) = &result {
                            problems.push(format!("{section}.{name}: {e}"));
                        }
                        result.is_ok()
                    });
                    None
                }
                None => Some(format!("{section}: must be a section, written [{section}]")),
            },
            _ => Some(format!("{key}: unknown")),
        };
        let fine = problem.is_none();
        problems.extend(problem);
        fine
    });
    (theme, problems)
}

fn graphite() -> Table {
    GRAPHITE.parse().expect("the built-in theme")
}

fn merge(base: &mut Table, top: &Table) {
    for (key, value) in top {
        match (base.get_mut(key), value) {
            (Some(Value::Table(base)), Value::Table(top)) => merge(base, top),
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

/// A theme file of the user, as it was when it could last be read.
struct File {
    stamp: Option<(SystemTime, u64)>,
    name: String,
    values: Table,
    problems: Vec<String>,
}

#[derive(Default)]
struct Themes {
    files: BTreeMap<PathBuf, File>,
    /// The theme that is wished for, even if its file is away right now.
    wish: String,
    /// Fonts that can be used; empty before they are known.
    fonts: BTreeSet<String>,
    /// What is wrong with the theme in use beyond its own file.
    problems: Vec<String>,
}

/// A theme as it is offered.
#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub name: String,
    pub author: String,
    /// The file of the user it comes from, `None` for the built-in ones.
    pub file: Option<PathBuf>,
}

impl Themes {
    fn all(&self) -> Vec<(Offer, Table)> {
        let offer = |values: &Table, name: &str, file: Option<&PathBuf>| Offer {
            name: name.to_string(),
            author: match values.get("author").and_then(Value::as_str) {
                Some(author) => author.to_string(),
                None => String::new(),
            },
            file: file.cloned(),
        };
        let mut all: Vec<(Offer, Table)> = BUILT_IN
            .iter()
            .map(|text| {
                let values: Table = text.parse().expect("a built-in theme");
                let name = values["name"].as_str().unwrap_or_default().to_string();
                (offer(&values, &name, None), values)
            })
            .collect();
        for (path, file) in &self.files {
            let new = (
                offer(&file.values, &file.name, Some(path)),
                file.values.clone(),
            );
            match all.iter_mut().find(|t| t.0.name == file.name) {
                Some(old) => *old = new,
                None => all.push(new),
            }
        }
        all
    }

    /// Puts the theme in use together from its parents. Sets what is wrong with it.
    fn build(&mut self) -> Theme {
        self.problems.clear();
        let all = self.all();
        let find = |name: &str| all.iter().find(|t| t.0.name == name).map(|t| &t.1);
        let mut chain: Vec<(String, Table)> = Vec::new();
        let mut next = Some(self.wish.clone());
        while let Some(name) = next {
            let known = chain.iter().any(|c| c.0 == name);
            // A changed copy of a built-in theme can build on the original.
            let original = chain.last().filter(|c| c.0 == name && chain.len() == 1);
            let values = match original {
                Some(_) => BUILT_IN
                    .iter()
                    .filter_map(|t| t.parse::<Table>().ok())
                    .find(|t| t["name"].as_str() == Some(&name)),
                None if known => None,
                None => find(&name).cloned(),
            };
            let Some(values) = values else {
                self.problems.push(match chain.last() {
                    None => format!("There is no theme named \"{name}\", {DEFAULT} is used"),
                    Some((from, _)) if known => {
                        format!("{from}: extends: \"{name}\" leads back to itself")
                    }
                    Some((from, _)) => format!("{from}: extends: no theme named \"{name}\""),
                });
                break;
            };
            next = values
                .get("extends")
                .and_then(Value::as_str)
                .map(str::to_string);
            chain.push((name, values));
        }
        let mut whole = graphite();
        for (_, values) in chain.iter().rev() {
            merge(&mut whole, values);
        }
        let mut theme = Theme::read(&whole);
        let Theme { font, numbers, .. } = &mut theme;
        for font in [font, numbers] {
            if !self.fonts.is_empty() && !self.fonts.contains(font) {
                let line = format!("{}: the font {font} is not installed", self.wish);
                if !self.problems.contains(&line) {
                    self.problems.push(line);
                }
                *font = DEFAULT_FONT.into();
            }
        }
        theme
    }

    /// Reads files that are new or changed. Returns what is wrong with them, or `None` if nothing changed.
    fn scan(&mut self, folder: &Path) -> Option<Vec<String>> {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        paths.sort();
        let before = self.files.len();
        self.files.retain(|path, _| paths.contains(path));
        let mut changed = self.files.len() != before;
        let mut problems = Vec::new();
        for path in paths {
            let stamp = std::fs::metadata(&path)
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len())));
            if self.files.get(&path).is_some_and(|f| f.stamp == stamp) {
                continue;
            }
            changed = true;
            let short = path.file_name().unwrap_or_default().to_string_lossy();
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let read = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| {
                    text.parse::<Table>().map_err(|e| {
                        let start = e.span().map_or(0, |s| s.start.min(text.len()));
                        let line = text.as_bytes()[..start].iter().filter(|b| **b == b'\n');
                        format!("line {}: {}", line.count() + 1, e.message())
                    })
                });
            let old = self.files.remove(&path);
            let file = match read {
                Ok(values) => {
                    let (values, found) = clean(values);
                    let name = values.get("name").and_then(Value::as_str);
                    File {
                        stamp,
                        name: name.unwrap_or(&stem).trim().to_string(),
                        problems: found.iter().map(|p| format!("{short}: {p}")).collect(),
                        values,
                    }
                }
                Err(e) => {
                    // Often half saved or in the middle of a change: go on with what it was.
                    let (name, values) = old
                        .map_or_else(|| (stem.to_string(), Table::new()), |f| (f.name, f.values));
                    File {
                        stamp,
                        name,
                        values,
                        problems: vec![format!("{short}: {}", e.trim())],
                    }
                }
            };
            problems.extend(file.problems.iter().cloned());
            self.files.insert(path.clone(), file);
        }
        changed.then_some(problems)
    }
}

thread_local! {
    static THEMES: RefCell<Themes> = RefCell::new(Themes { wish: DEFAULT.into(), ..Default::default() });
    static NOW: RefCell<Rc<Theme>> = RefCell::new(Rc::new(Theme::read(&graphite())));
    static COLORS: Cell<Colors> = Cell::new(Colors::read(&graphite()));
    /// Counts the changes, for pictures that must be drawn again.
    static VERSION: Cell<u32> = const { Cell::new(0) };
}

/// The theme in use.
pub fn theme() -> Rc<Theme> {
    NOW.with_borrow(Rc::clone)
}

/// The colors of the theme in use.
pub fn hue() -> Colors {
    COLORS.get()
}

pub fn version() -> u32 {
    VERSION.get()
}

fn renew() {
    let theme = THEMES.with_borrow_mut(Themes::build);
    if *NOW.with_borrow(Rc::clone) != theme {
        COLORS.set(theme.color);
        NOW.set(Rc::new(theme));
        VERSION.set(VERSION.get() + 1);
    }
}

/// Where the user's own themes are.
pub fn folder() -> Option<PathBuf> {
    if cfg!(target_os = "ios") {
        // The Files app does not show the folder of the settings.
        let own = crate::files::folder(crate::files::Folder::Documents).ok()?;
        return Some(own.join("Themes"));
    }
    Some(crate::config::folder()?.join("themes"))
}

/// Tells which fonts there are. A theme that names another one gets the usual font.
pub fn set_fonts(names: Vec<String>) {
    THEMES.with_borrow_mut(|t| t.fonts = names.into_iter().collect());
    renew();
}

/// Uses a theme from now on. If there is none of this name, the usual one is used until it appears.
pub fn choose(name: &str) {
    THEMES.with_borrow_mut(|t| t.wish = name.into());
    renew();
}

/// The name of the chosen theme.
pub fn chosen() -> &'static str {
    THEMES.with_borrow(|t| keep(&t.wish))
}

/// Looks for changed files. Returns `None` if there are none, otherwise what is wrong with them.
pub fn reload() -> Option<Vec<String>> {
    let folder = folder()?;
    let problems = THEMES.with_borrow_mut(|t| t.scan(&folder))?;
    renew();
    Some(problems)
}

/// Everything that is wrong with the files and the theme in use.
pub fn problems() -> Vec<String> {
    THEMES.with_borrow(|t| {
        let files = t.files.values().flat_map(|f| &f.problems);
        files.chain(&t.problems).cloned().collect()
    })
}

/// What a theme looks like, without using it.
pub fn sample(name: &str) -> Theme {
    thread_local! {
        static READY: RefCell<HashMap<String, Theme>> = RefCell::default();
    }
    READY.with_borrow_mut(|ready| {
        let make = || {
            THEMES.with_borrow_mut(|t| {
                let wish = std::mem::replace(&mut t.wish, name.into());
                let theme = t.build();
                t.wish = wish;
                // What is wrong with the one in use.
                t.build();
                theme
            })
        };
        ready.entry(name.into()).or_insert_with(make).clone()
    })
}

pub fn offers() -> Vec<Offer> {
    THEMES.with_borrow(|t| t.all().into_iter().map(|t| t.0).collect())
}

pub fn names() -> Vec<&'static str> {
    offers().iter().map(|o| keep(&o.name)).collect()
}

/// Creates the folder, with a first theme to change if there is none yet.
pub fn prepare_folder() -> Result<PathBuf, String> {
    let folder = folder().ok_or("There is no home folder")?;
    let failed = |e: std::io::Error| format!("{}: {e}", folder.display());
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let mut entries = std::fs::read_dir(&folder).map_err(failed)?;
    if entries.next().is_none() {
        let text = GRAPHITE
            .replace(
                "# Perfect SDR theme: Graphite (the default)\n# Copy this file, change the name and edit the values.",
                "# My first theme. Choose it in Receive > View > Theme, change a value here and save.",
            )
            .replace("name = \"Graphite\"", "name = \"My theme\"\nextends = \"Graphite\"")
            .replace("author = \"Perfect SDR\"\n", "");
        std::fs::write(folder.join("my-theme.toml"), text).map_err(failed)?;
    }
    Ok(folder)
}

/// Names of options live as long as the app. There are only a few themes and card designs, so each name is kept once.
pub fn keep(name: &str) -> &'static str {
    thread_local! {
        static NAMES: RefCell<BTreeSet<&'static str>> = const { RefCell::new(BTreeSet::new()) };
    }
    NAMES.with_borrow_mut(|names| match names.get(name) {
        Some(known) => known,
        None => {
            let new: &'static str = Box::leak(name.to_string().into_boxed_str());
            names.insert(new);
            new
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(files: &[(&str, &str)], wish: &str) -> (Theme, Vec<String>, Themes) {
        let mut themes = Themes {
            wish: wish.into(),
            ..Default::default()
        };
        for (path, text) in files {
            let (values, problems) = clean(text.parse().unwrap());
            let name = values.get("name").and_then(Value::as_str).unwrap_or(path);
            themes.files.insert(
                path.into(),
                File {
                    stamp: None,
                    name: name.into(),
                    problems,
                    values,
                },
            );
        }
        let theme = themes.build();
        let problems = themes.files.values().flat_map(|f| f.problems.clone());
        let problems = problems.chain(themes.problems.clone()).collect();
        (theme, problems, themes)
    }

    #[test]
    fn built_in_themes_are_without_mistakes() {
        for text in BUILT_IN {
            let (values, problems) = clean(text.parse().unwrap());
            assert_eq!(problems, Vec::<String>::new());
            let (_, problems, _) = with(&[], values["name"].as_str().unwrap());
            assert_eq!(problems, Vec::<String>::new());
        }
        let (night, ..) = with(&[], "Night station");
        assert_eq!(
            (night.signal, night.meter),
            (Signal::Ridge, Meter::Segments)
        );
        assert_eq!(
            (night.color.panel, night.color.transmit),
            (0x0e1128, 0xd8372c)
        );
        assert_eq!(names().len(), 4);
    }

    #[test]
    fn short_theme_takes_the_rest_from_its_parent() {
        let text = "name = \"Mine\"\nextends = \"Night station\"\n[color]\npanel = \"#010203\"\n[style]\nsignal = \"glow\"";
        let (mine, problems, _) = with(&[("mine.toml", text)], "Mine");
        let (night, ..) = with(&[], "Night station");
        assert!(problems.is_empty());
        assert_eq!((mine.color.panel, mine.signal), (0x010203, Signal::Glow));
        assert_eq!(
            (mine.color.text, mine.meter),
            (night.color.text, night.meter)
        );
    }

    #[test]
    fn mistakes_cost_only_their_value() {
        let text = "name = \"Bad\"\nsound = 1\nformat = 7\nmap = 3\n[color]\npanel = \"red\"\nline = \"#112233\"\nfoo = 1\n\
                    [radio]\ncolors = [\"#112233\"]\n[style]\nmeter = \"clock\"\n[font]\nsize = 40\n\
                    [waterfall]\npalette = [[0.0, \"#000000\"], [0.5, \"#ffffff\"]]\n[signal]\ngradient = [\"#000000\"]";
        let (bad, problems, _) = with(&[("bad.toml", text)], "Bad");
        let (usual, ..) = with(&[], DEFAULT);
        assert_eq!(problems.len(), 10, "{problems:#?}");
        assert_eq!(bad.color.line, 0x112233);
        let mut rest = bad.clone();
        rest.color.line = usual.color.line;
        assert_eq!(rest, usual);
    }

    #[test]
    fn wrong_parents_lead_to_the_default() {
        let a = (
            "a.toml",
            "name = \"A\"\nextends = \"B\"\n[map]\nsea = \"#000001\"",
        );
        let b = ("b.toml", "name = \"B\"\nextends = \"A\"");
        let (theme, problems, _) = with(&[a, b], "A");
        assert_eq!((theme.sea, problems.len()), (1, 1), "{problems:?}");
        let (_, problems, _) = with(&[], "Gone");
        assert!(problems[0].contains("Gone"));
        // A changed copy of a built-in theme.
        let own = "name = \"Night station\"\nextends = \"Night station\"\n[map]\nsea = \"#000001\"";
        let (theme, problems, _) = with(&[("n.toml", own)], "Night station");
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!((theme.sea, theme.meter), (1, Meter::Segments));
    }

    #[test]
    fn follows_the_folder_and_survives_half_written_files() {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-themes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("mine.toml");
        let mut themes = Themes {
            wish: "Mine".into(),
            ..Default::default()
        };
        assert_eq!(themes.scan(&folder), None);
        std::fs::write(&file, "name = \"Mine\"\n[map]\nsea = \"#000001\"").unwrap();
        assert_eq!(themes.scan(&folder), Some(vec![]));
        assert_eq!(themes.scan(&folder), None);
        assert_eq!(themes.build().sea, 1);
        std::fs::write(&file, "name = \"Mine\"\n[map]\nsea = \"#0000").unwrap();
        let problems = themes.scan(&folder).unwrap();
        assert!(problems[0].starts_with("mine.toml: line 3"), "{problems:?}");
        assert_eq!(themes.build().sea, 1);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(themes.scan(&folder), Some(vec![]));
        assert_eq!(themes.build(), Theme::read(&graphite()));
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn a_missing_font_is_replaced() {
        let (_, _, mut themes) = with(&[], "Night station");
        themes.fonts = BTreeSet::from(["Roboto".to_string()]);
        assert_eq!(themes.build().font, "Roboto");
        assert_eq!(themes.problems.len(), 1);
    }

    #[test]
    fn mixes_colors() {
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(blend(&[0x000000, 0x0000ff, 0xff0000], 0.5), 0x0000ff);
        assert_eq!(blend(&[0x000000, 0x0000ff, 0xff0000], 1.0), 0xff0000);
    }
}
