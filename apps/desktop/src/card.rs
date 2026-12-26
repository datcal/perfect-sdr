// SPDX-License-Identifier: MPL-2.0

//! QSL cards. A design is an open file with a list of parts, see `cards/README.md`. It becomes an SVG and that a picture;
//! the screen, the saved picture and the printed page all show this same picture.

mod art;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use perfect_sdr_orbit::Location;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{self, ImageKind, Options, Tree, fontdb};
use toml::{Table, Value};

use crate::files;
use crate::records::Contact;

/// Ten units are a millimetre: the usual size of a card in Europe, 140 by 90 mm.
pub const SIZE: (f32, f32) = (1400.0, 900.0);
/// Width of a saved or printed picture in dots, 300 for each inch.
const DOTS: u32 = 1680;
/// The number at the top of each file.
const FORMAT: i64 = 1;
const EXAMPLE: &str = "example";
const EXAMPLE_PHOTO: &[u8] = include_bytes!("../../../cards/example-photo.jpg");
/// The longer side of a picture inside a design; more would not be seen in print.
const LARGEST: u32 = 2100;

const BUILT_IN: [&str; 5] = [
    include_str!("../../../cards/letterpress.toml"),
    include_str!("../../../cards/great-circle-map.toml"),
    include_str!("../../../cards/photo.toml"),
    include_str!("../../../cards/morse.toml"),
    include_str!("../../../cards/satellite.toml"),
];

/// Left, top, width and height.
pub type Area = (f32, f32, f32, f32);

/// The fonts of a card and which of them have a bold and an italic cut.
pub const FONTS: [(&str, bool, bool); 10] = [
    ("Work Sans", true, false),
    ("Roboto", true, false),
    ("Saira", true, false),
    ("Saira Condensed", true, false),
    ("Old Standard TT", true, true),
    ("Ultra", false, false),
    ("Bebas Neue", false, false),
    ("Limelight", false, false),
    ("Special Elite", false, false),
    ("Bowlby One", false, false),
];

/// What can stand on a card, with its name for people. In a text it is written in braces, like `{date}`.
pub const FIELDS: [(&str, &str); 19] = [
    ("their_callsign", "Their callsign"),
    ("their_name", "Their name"),
    ("their_locator", "Their locator"),
    ("date", "Date"),
    ("utc", "UTC"),
    ("band", "Band"),
    ("frequency", "Frequency"),
    ("mode", "Mode"),
    ("report", "Report"),
    ("satellite", "Satellite"),
    ("distance", "Distance"),
    ("bearing", "Bearing"),
    ("remark", "Remark"),
    ("my_callsign", "My callsign"),
    ("my_name", "My name"),
    ("my_place", "My place"),
    ("my_locator", "My locator"),
    ("my_power", "My power"),
    ("my_antenna", "My antenna"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub text: String,
    /// Height of the letters.
    pub size: f32,
    pub font: String,
    pub weight: u16,
    pub italic: bool,
    pub color: u32,
    pub align: Align,
    pub spacing: f32,
    /// A longer text becomes smaller until it is no wider than this.
    pub fit: Option<f32>,
    pub outline: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub color: u32,
    /// Only the outline, so thick.
    pub line: Option<f32>,
    pub opacity: f32,
    /// Fades away towards its lower edge.
    pub fade: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Art {
    Map,
    Morse,
    Earth,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Stands with the lower edge of its letters at the place of the part.
    Text(Text),
    Box(Shape),
    /// A JPEG or PNG file; `None` is the example that comes with the app.
    Picture(Option<Arc<Vec<u8>>>),
    Art(Art, Vec<u32>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: Kind,
    pub at: (f32, f32),
    /// Width and height; a text has its own.
    pub size: (f32, f32),
    /// The part is left out while this field is empty.
    pub needs: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Design {
    pub name: String,
    pub background: u32,
    pub parts: Vec<Part>,
    /// The file of an own design. The others come with the app.
    pub path: Option<PathBuf>,
}

/// What a card says about one contact.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    fields: BTreeMap<&'static str, String>,
    /// Longitude and latitude in degrees.
    pub home: Option<(f64, f64)>,
    pub there: Option<(f64, f64)>,
}

impl Facts {
    /// `own` are the fields about the own station.
    pub fn new(c: &Contact, own: &[(&'static str, String)], home: Option<Location>) -> Self {
        let place = |l: Location| (l.longitude, l.latitude);
        let (home, there) = (home.map(place), Location::from_grid(&c.grid).map(place));
        let frequency = match c.mhz.trim() {
            "" => String::new(),
            mhz => format!("{mhz} MHz"),
        };
        let mut fields = BTreeMap::from([
            ("their_callsign", c.call.clone()),
            ("their_name", c.name.clone()),
            ("their_locator", c.grid.clone()),
            ("date", c.date.clone()),
            ("utc", c.time.clone()),
            ("band", c.band.clone()),
            ("frequency", frequency),
            ("mode", c.mode.clone()),
            ("report", c.sent.clone()),
            ("satellite", c.satellite.clone()),
            ("remark", c.comment.clone()),
        ]);
        fields.extend(own.iter().cloned());
        if let (Some(home), Some(there)) = (home, there) {
            let (far, bearing) = art::way(home, there);
            fields.insert("distance", format!("{:.0} km", far * 6371.0));
            let bearing = bearing.to_degrees().rem_euclid(360.0).round() % 360.0;
            fields.insert("bearing", format!("{bearing:.0}°"));
        }
        Self {
            fields,
            home,
            there,
        }
    }

    pub fn get(&self, name: &str) -> &str {
        self.fields.get(name).map_or("", |f| f.trim())
    }

    /// Empty fields show their name, so that the editor has something to take hold of.
    pub fn with_names(mut self) -> Self {
        for (field, name) in FIELDS {
            if self.get(field).is_empty() {
                self.fields.insert(field, name.into());
            }
        }
        self
    }

    /// The text with its fields filled in. A piece between commas whose fields are all empty is left out, and so is a
    /// text of which only such pieces were there.
    fn fill(&self, text: &str) -> Option<String> {
        let mut had_field = false;
        let mut filled = false;
        let mut pieces = Vec::new();
        for piece in text.split(", ") {
            let mut piece = piece.to_string();
            let (mut fields, mut full) = (0, 0);
            for (field, _) in FIELDS {
                let mark = format!("{{{field}}}");
                if piece.contains(&mark) {
                    fields += 1;
                    full += usize::from(!self.get(field).is_empty());
                    piece = piece.replace(&mark, self.get(field));
                }
            }
            had_field |= fields > 0;
            filled |= full > 0;
            if fields == 0 || full > 0 {
                pieces.push(piece);
            }
        }
        (filled || !had_field).then(|| pieces.join(", ").trim().to_string())
    }
}

/// A drawn card and where its parts are on it; a part that is left out has no place.
pub struct Drawn {
    pub pixels: Pixmap,
    pub places: Vec<Option<Area>>,
}

pub fn built_in() -> &'static [Arc<Design>] {
    static DESIGNS: OnceLock<Vec<Arc<Design>>> = OnceLock::new();
    DESIGNS.get_or_init(|| {
        let designs = BUILT_IN.iter().map(|t| Design::read(t));
        designs.filter_map(Result::ok).map(Arc::new).collect()
    })
}

/// The designs that come with the app and then those in the folder, by name, and what is wrong with the others.
pub fn all(folder: &Path) -> (Vec<Arc<Design>>, Vec<String>) {
    let mut designs = built_in().to_vec();
    let mut problems = Vec::new();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    paths.sort();
    for path in paths {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let design = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| Design::read(&text));
        match design {
            Ok(design) if designs.iter().any(|d| d.name == design.name) => problems.push(format!(
                "{file}: there is already a card design named {}",
                design.name
            )),
            Ok(design) => designs.push(Arc::new(Design {
                path: Some(path),
                ..design
            })),
            Err(problem) => problems.push(format!("{file}: {problem}")),
        }
    }
    let own = built_in().len();
    designs[own..].sort_by_key(|d| d.name.to_lowercase());
    (designs, problems)
}

thread_local! {
    /// Those of the window; other threads get what they need handed over.
    static DESIGNS: RefCell<Vec<Arc<Design>>> = const { RefCell::new(Vec::new()) };
}

/// Where the own designs are.
pub fn folder() -> Option<PathBuf> {
    if cfg!(target_os = "ios") {
        // The Files app does not show the folder of the settings.
        let own = files::folder(files::Folder::Documents).ok()?;
        return Some(own.join("Cards"));
    }
    Some(crate::config::folder()?.join("cards"))
}

/// Reads the own designs again and returns what is wrong with their files.
pub fn reload() -> Vec<String> {
    let (designs, problems) = match folder() {
        Some(folder) => all(&folder),
        None => (built_in().to_vec(), Vec::new()),
    };
    DESIGNS.set(designs);
    problems
}

/// Every design there is, first those that come with the app.
pub fn designs() -> Vec<Arc<Design>> {
    let designs = DESIGNS.with_borrow(Clone::clone);
    if designs.is_empty() {
        return built_in().to_vec();
    }
    designs
}

/// The design with this name. The first one stands in for one that is gone, or from another device.
pub fn find(name: &str) -> Arc<Design> {
    let designs = designs();
    let found = designs.iter().find(|d| d.name == name);
    found.unwrap_or(&designs[0]).clone()
}

/// Puts a design in the place of the one with the name `old`, or behind the others.
pub fn put(old: &str, design: Arc<Design>) {
    let mut all = designs();
    match all.iter_mut().find(|d| d.name == old) {
        Some(place) => *place = design,
        None => all.push(design),
    }
    DESIGNS.set(all);
}

pub fn remove(name: &str) {
    let mut all = designs();
    all.retain(|d| d.name != name);
    DESIGNS.set(all);
}

pub fn hex(color: u32) -> String {
    format!("#{color:06x}")
}

pub fn color(text: &str) -> Option<u32> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok())?
}

/// Makes a picture small enough for a design and turns it the right way up. Nothing else of the file is kept, such as
/// the place where it was taken.
pub fn shrink(file: &[u8]) -> Result<Vec<u8>, String> {
    use image::{DynamicImage, ImageDecoder, ImageReader, metadata::Orientation};
    let wrong = |_| "Only JPEG and PNG pictures can stand on a card".to_string();
    let reader = ImageReader::new(std::io::Cursor::new(file)).with_guessed_format();
    let reader = reader.map_err(|e| e.to_string())?;
    let is_png = reader.format() == Some(image::ImageFormat::Png);
    let mut decoder = reader.into_decoder().map_err(wrong)?;
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(wrong)?;
    picture.apply_orientation(turned);
    if picture.width().max(picture.height()) > LARGEST {
        picture = picture.resize(LARGEST, LARGEST, image::imageops::FilterType::Triangle);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    // Only a picture with transparent places, such as the badge of a club, has to stay a PNG.
    let written = if is_png && picture.color().has_alpha() {
        DynamicImage::from(picture.to_rgba8()).write_to(&mut out, image::ImageFormat::Png)
    } else {
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88);
        picture.to_rgb8().write_with_encoder(encoder)
    };
    written.map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Reads the values of one table and remembers which were there.
struct Values<'a>(&'a Table);

impl Values<'_> {
    fn text(&self, name: &str) -> Result<Option<&str>, String> {
        let wrong = || format!("{name} is not a text");
        self.0
            .get(name)
            .map(|v| v.as_str().ok_or_else(wrong))
            .transpose()
    }

    fn color(&self, name: &str) -> Result<Option<u32>, String> {
        self.text(name)?.map(read_color).transpose()
    }

    fn number(&self, name: &str) -> Result<Option<f32>, String> {
        self.0.get(name).map(|v| read_number(name, v)).transpose()
    }

    fn pair(&self, name: &str) -> Result<(f32, f32), String> {
        let list = self.0.get(name).and_then(Value::as_array);
        match list.map(Vec::as_slice) {
            Some([a, b]) => Ok((read_number(name, a)?, read_number(name, b)?)),
            _ => Err(format!("{name} must be two numbers")),
        }
    }

    fn flag(&self, name: &str) -> Result<bool, String> {
        match self.0.get(name) {
            None => Ok(false),
            Some(v) => v.as_bool().ok_or(format!("{name} must be true or false")),
        }
    }

    fn only(&self, names: &[&str]) -> Result<(), String> {
        match self.0.keys().find(|k| !names.contains(&k.as_str())) {
            Some(name) => Err(format!("there is no value {name} here")),
            None => Ok(()),
        }
    }
}

fn read_color(text: &str) -> Result<u32, String> {
    color(text).ok_or(format!("\"{text}\" is not a color like #c2301f"))
}

fn read_number(name: &str, value: &Value) -> Result<f32, String> {
    let number = value.as_float().or(value.as_integer().map(|i| i as f64));
    let number = number.filter(|n| n.is_finite() && n.abs() <= 10_000.0);
    number
        .map(|n| n as f32)
        .ok_or(format!("{name} is not a number up to 10000"))
}

impl Part {
    fn read(table: &Table) -> Result<Self, String> {
        let values = Values(table);
        let kind = values.text("kind")?.ok_or("kind is missing")?;
        let allowed: &[&str] = match kind {
            "text" => &[
                "kind", "at", "needs", "text", "size", "font", "weight", "italic", "color",
                "align", "spacing", "fit", "outline",
            ],
            "box" => &[
                "kind", "at", "needs", "size", "color", "line", "opacity", "fade",
            ],
            "picture" => &["kind", "at", "needs", "size", "file", "data"],
            _ => &["kind", "at", "needs", "size", "colors"],
        };
        values.only(allowed)?;
        let color = || {
            values
                .color("color")
                .and_then(|c| c.ok_or("color is missing".into()))
        };
        let size = || match values.pair("size")? {
            (w, h) if w > 0.0 && h > 0.0 => Ok((w, h)),
            _ => Err("size must be more than 0".to_string()),
        };
        let art = |art, count| {
            let list = table.get("colors").and_then(Value::as_array);
            let colors: Option<Vec<u32>> = list
                .into_iter()
                .flatten()
                .map(|v| v.as_str().and_then(self::color))
                .collect();
            match colors.filter(|c| c.len() == count) {
                Some(colors) => Ok((Kind::Art(art, colors), size()?)),
                None => Err(format!("colors must be {count} colors like #c2301f")),
            }
        };
        let (kind, size) = match kind {
            "text" => {
                let positive = |name| match values.number(name)? {
                    Some(n) if n < 1.0 => Err(format!("{name} must be 1 or more")),
                    n => Ok(n),
                };
                let align = match values.text("align")?.unwrap_or("left") {
                    "left" => Align::Left,
                    "center" => Align::Center,
                    "right" => Align::Right,
                    _ => return Err("align must be left, center or right".into()),
                };
                let text = Text {
                    text: values.text("text")?.ok_or("text is missing")?.into(),
                    size: positive("size")?.ok_or("size is missing")?,
                    font: values.text("font")?.unwrap_or(FONTS[0].0).into(),
                    weight: values
                        .number("weight")?
                        .unwrap_or(400.0)
                        .clamp(100.0, 900.0) as u16,
                    italic: values.flag("italic")?,
                    color: color()?,
                    align,
                    spacing: values.number("spacing")?.unwrap_or_default(),
                    fit: positive("fit")?,
                    outline: values.color("outline")?,
                };
                (Kind::Text(text), (0.0, 0.0))
            }
            "box" => {
                let shape = Shape {
                    color: color()?,
                    line: values.number("line")?.map(|l| l.max(0.1)),
                    opacity: values.number("opacity")?.unwrap_or(1.0).clamp(0.0, 1.0),
                    fade: values.flag("fade")?,
                };
                (Kind::Box(shape), size()?)
            }
            "picture" => {
                let data = match (values.text("file")?, values.text("data")?) {
                    (Some(EXAMPLE), None) => None,
                    (None, Some(data)) => {
                        let file = BASE64_STANDARD.decode(data);
                        let file = file.map_err(|_| "data is not a picture in Base64")?;
                        let known = file.starts_with(&[0xff, 0xd8]) || file.starts_with(b"\x89PNG");
                        if !known {
                            return Err("data is not a JPEG or PNG picture".into());
                        }
                        Some(Arc::new(file))
                    }
                    _ => return Err("a picture needs data, or file = \"example\"".into()),
                };
                (Kind::Picture(data), size()?)
            }
            "map" => art(Art::Map, 4)?,
            "morse" => art(Art::Morse, 2)?,
            "earth" => art(Art::Earth, 4)?,
            other => return Err(format!("there is no kind of part named {other}")),
        };
        Ok(Self {
            kind,
            size,
            at: values.pair("at")?,
            needs: values.text("needs")?.unwrap_or_default().into(),
        })
    }

    fn write(&self, out: &mut String) {
        let quote = |text: &str| Value::from(text).to_string();
        let round = |n: f32| (n * 10.0).round() / 10.0;
        let size = |out: &mut String| {
            let _ = writeln!(
                out,
                "size = [{}, {}]",
                round(self.size.0),
                round(self.size.1)
            );
        };
        let kind = match &self.kind {
            Kind::Text(_) => "text",
            Kind::Box(_) => "box",
            Kind::Picture(_) => "picture",
            Kind::Art(Art::Map, _) => "map",
            Kind::Art(Art::Morse, _) => "morse",
            Kind::Art(Art::Earth, _) => "earth",
        };
        let _ = writeln!(
            out,
            "\n[[part]]\nkind = \"{kind}\"\nat = [{}, {}]",
            round(self.at.0),
            round(self.at.1)
        );
        match &self.kind {
            Kind::Text(t) => {
                let _ = writeln!(
                    out,
                    "text = {}\nsize = {}\nfont = {}\ncolor = \"{}\"",
                    quote(&t.text),
                    round(t.size),
                    quote(&t.font),
                    hex(t.color)
                );
                if t.weight != 400 {
                    let _ = writeln!(out, "weight = {}", t.weight);
                }
                if t.italic {
                    out.push_str("italic = true\n");
                }
                match t.align {
                    Align::Left => {}
                    Align::Center => out.push_str("align = \"center\"\n"),
                    Align::Right => out.push_str("align = \"right\"\n"),
                }
                if t.spacing != 0.0 {
                    let _ = writeln!(out, "spacing = {}", round(t.spacing));
                }
                if let Some(fit) = t.fit {
                    let _ = writeln!(out, "fit = {}", round(fit));
                }
                if let Some(outline) = t.outline {
                    let _ = writeln!(out, "outline = \"{}\"", hex(outline));
                }
            }
            Kind::Box(b) => {
                size(out);
                let _ = writeln!(out, "color = \"{}\"", hex(b.color));
                if let Some(line) = b.line {
                    let _ = writeln!(out, "line = {}", round(line));
                }
                if b.opacity < 1.0 {
                    let _ = writeln!(out, "opacity = {}", (b.opacity * 100.0).round() / 100.0);
                }
                if b.fade {
                    out.push_str("fade = true\n");
                }
            }
            Kind::Picture(None) => {
                size(out);
                let _ = writeln!(out, "file = \"{EXAMPLE}\"");
            }
            Kind::Picture(Some(file)) => {
                size(out);
                let _ = writeln!(
                    out,
                    "data = \"{}\"",
                    BASE64_STANDARD.encode(file.as_slice())
                );
            }
            Kind::Art(_, colors) => {
                size(out);
                let colors: Vec<String> =
                    colors.iter().map(|c| format!("\"{}\"", hex(*c))).collect();
                let _ = writeln!(out, "colors = [{}]", colors.join(", "));
            }
        }
        if !self.needs.is_empty() {
            let _ = writeln!(out, "needs = {}", quote(&self.needs));
        }
    }

    /// Changes width and height; the letters of a text grow with it.
    pub fn scale(&mut self, by: f32) {
        match &mut self.kind {
            Kind::Text(t) => {
                let new = (t.size * by).clamp(8.0, 600.0);
                let by = new / t.size;
                t.size = new;
                t.spacing *= by;
                t.fit = t.fit.map(|f| f * by);
            }
            _ => self.size = (self.size.0 * by, self.size.1 * by),
        }
    }

    pub fn is_text(&self) -> bool {
        matches!(self.kind, Kind::Text(_))
    }
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&apos;".into(),
            c => c.to_string(),
        })
        .collect()
}

fn wrap(body: &str) -> String {
    let (width, height) = SIZE;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
         viewBox=\"0 0 {width} {height}\">{body}</svg>"
    )
}

/// `by` makes a text smaller.
fn letters(part: &Part, t: &Text, words: &str, index: usize, by: f32) -> String {
    let (size, spacing) = (t.size * by, t.spacing * by);
    let (mut x, mut y) = part.at;
    let anchor = match t.align {
        Align::Left => "start",
        // The gap behind the last letter does not count.
        Align::Center => {
            x += spacing / 2.0;
            "middle"
        }
        Align::Right => {
            x += spacing;
            "end"
        }
    };
    if t.align == Align::Center {
        // A smaller text stays in the middle of its line.
        y -= (t.size - size) * 0.36;
    }
    let style = if t.italic {
        " font-style=\"italic\""
    } else {
        ""
    };
    let common = format!(
        "font-family=\"'{}', Roboto\" font-size=\"{size}\" font-weight=\"{}\"{style} text-anchor=\"{anchor}\" \
         letter-spacing=\"{spacing}\"",
        escape(&t.font.replace('\'', "")),
        t.weight,
    );
    let words = escape(words);
    let mut text = String::new();
    if let Some(outline) = t.outline {
        // The same letters below, a little aside, as if two colors were printed one after the other.
        let (off, line, outline) = (size * 0.018, size * 0.012, hex(outline));
        let _ = write!(
            text,
            "<text x=\"{}\" y=\"{}\" fill=\"{outline}\" stroke=\"{outline}\" stroke-width=\"{line}\" {common}>{words}</text>",
            x + off,
            y + off,
        );
    }
    let _ = write!(
        text,
        "<text id=\"p{index}\" x=\"{x}\" y=\"{y}\" fill=\"{}\" {common}>{words}</text>",
        hex(t.color)
    );
    text
}

fn options(pictures: Vec<Option<Arc<Vec<u8>>>>) -> Options<'static> {
    static LOADED: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    let fonts = LOADED.get_or_init(|| {
        let mut fonts = fontdb::Database::new();
        for font in crate::FONTS {
            fonts.load_font_data(font.to_vec());
        }
        Arc::new(fonts)
    });
    let find = move |name: &str, _: &Options| {
        let index: usize = name.strip_prefix("picture:")?.parse().ok()?;
        let file = pictures.get(index)?.clone()?;
        Some(if file.starts_with(b"\x89PNG") {
            ImageKind::PNG(file)
        } else {
            ImageKind::JPEG(file)
        })
    };
    Options {
        fontdb: fonts.clone(),
        font_family: "Roboto".into(),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(find),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn place(tree: &Tree, index: usize) -> Option<Area> {
    let node = tree.node_by_id(&format!("p{index}"))?;
    let b = node.abs_bounding_box();
    Some((b.x(), b.y(), b.width(), b.height()))
}

impl Design {
    /// Whether it comes with the app. Such a design never changes; the editor makes a copy.
    pub fn is_built_in(&self) -> bool {
        built_in().iter().any(|d| d.name == self.name)
    }

    pub fn read(text: &str) -> Result<Self, String> {
        let table: Table = text.parse().map_err(|e: toml::de::Error| {
            let line = e.span().map(|s| text[..s.start].lines().count().max(1));
            let line = line.map_or(String::new(), |l| format!("line {l}: "));
            format!("{line}{}", e.message())
        })?;
        let values = Values(&table);
        values.only(&["format", "name", "background", "part"])?;
        match table.get("format").and_then(Value::as_integer) {
            Some(FORMAT) => {}
            Some(newer) if newer > FORMAT => {
                return Err("it is from a newer version of the app".into());
            }
            _ => return Err(format!("format = {FORMAT} is missing")),
        }
        let name = values.text("name")?.unwrap_or_default().trim().to_string();
        check_name(&name)?;
        let parts = match table.get("part") {
            None => &Vec::new(),
            Some(list) => list.as_array().ok_or("each part begins with [[part]]")?,
        };
        if parts.len() > 200 {
            return Err("a card has 200 parts at most".into());
        }
        let part = |(i, value): (usize, &Value)| {
            let table = value.as_table().ok_or("it is not a table".to_string());
            let part = table.and_then(Part::read);
            part.map_err(|e| format!("part {}: {e}", i + 1))
        };
        Ok(Self {
            name,
            background: values.color("background")?.unwrap_or(0xffffff),
            parts: parts
                .iter()
                .enumerate()
                .map(part)
                .collect::<Result<_, _>>()?,
            path: None,
        })
    }

    /// The same, but a picture can also be a file on this computer, or one of a design that is there: `data = "part 3"`
    /// is the picture of its third part.
    pub fn read_with_pictures(text: &str, from: Option<&Self>) -> Result<Self, String> {
        let mut table: Table = text
            .parse()
            .map_err(|e: toml::de::Error| e.message().to_string())?;
        let name = table.get("name").and_then(Value::as_str);
        let same = name.map(find).filter(|d| Some(d.name.as_str()) == name);
        let from = from.or(same.as_deref());
        let parts = table.get_mut("part").and_then(Value::as_array_mut);
        for part in parts.into_iter().flatten().filter_map(Value::as_table_mut) {
            let text = |key: &str| part.get(key).and_then(Value::as_str).map(String::from);
            if text("kind").as_deref() != Some("picture") {
                continue;
            }
            let file = if let Some(path) = text("file").filter(|f| f != EXAMPLE) {
                part.remove("file");
                Arc::new(crate::cards::read_picture(Path::new(&path))?)
            } else if let Some(data) = text("data")
                && let Some(number) = data.strip_prefix("part ")
            {
                let number = number.trim().parse::<usize>().ok();
                let old = number.and_then(|n| from?.parts.get(n.checked_sub(1)?));
                match old.map(|p| &p.kind) {
                    Some(Kind::Picture(Some(file))) => file.clone(),
                    _ => return Err(format!("there is no picture \"{data}\"")),
                }
            } else {
                continue;
            };
            part.insert(
                "data".into(),
                BASE64_STANDARD.encode(file.as_slice()).into(),
            );
        }
        Self::read(&table.to_string())
    }

    /// For somebody who reads it: the pictures are only named, see [`Self::read_with_pictures`].
    pub fn write_short(&self) -> String {
        let mut table: Table = self.write().parse().unwrap_or_default();
        let parts = table.get_mut("part").and_then(Value::as_array_mut);
        for (i, part) in parts.into_iter().flatten().enumerate() {
            if let Some(data) = part.get_mut("data") {
                *data = format!("part {}", i + 1).into();
            }
        }
        table.to_string()
    }

    pub fn write(&self) -> String {
        let mut out = format!(
            "format = {FORMAT}\nname = {}\nbackground = \"{}\"\n",
            Value::from(self.name.as_str()),
            hex(self.background)
        );
        for part in &self.parts {
            part.write(&mut out);
        }
        out
    }

    /// Writes an own design to its file, which has the name of the design.
    pub fn save(&mut self, folder: &Path) -> Result<(), String> {
        let wanted = folder.join(format!("{}.toml", files::clean(&self.name)));
        let old = self.path.take().filter(|old| *old != wanted);
        let failed = |e: std::io::Error| format!("Cannot save the card design: {e}");
        perfect_sdr_logbook::write_safely(&wanted, self.write().as_bytes()).map_err(failed)?;
        // On a disk that takes capital letters for small ones, the old name can be the new file.
        let same =
            |old: &Path| std::fs::canonicalize(old).ok() == std::fs::canonicalize(&wanted).ok();
        if let Some(old) = old.filter(|old| !same(old)) {
            std::fs::remove_file(old).map_err(failed)?;
        }
        self.path = Some(wanted);
        Ok(())
    }

    fn has_example(&self) -> bool {
        self.parts.iter().any(|p| p.kind == Kind::Picture(None))
    }

    /// The text of a part as it stands on the card.
    pub fn words(&self, part: &Part, facts: &Facts) -> Option<String> {
        let needed = match part.needs.as_str() {
            "" => true,
            "example_photo" => self.has_example(),
            field => !facts.get(field).is_empty(),
        };
        match &part.kind {
            _ if !needed => None,
            Kind::Text(t) => facts.fill(&t.text).filter(|words| !words.is_empty()),
            _ => Some(String::new()),
        }
    }

    fn tree(&self, facts: &Facts) -> Result<Tree, String> {
        let words: Vec<Option<String>> = self.parts.iter().map(|p| self.words(p, facts)).collect();
        // How wide the texts would be that must fit somewhere.
        let mut full = String::new();
        for (i, (part, words)) in self.parts.iter().zip(&words).enumerate() {
            if let (Kind::Text(t @ Text { fit: Some(_), .. }), Some(words)) = (&part.kind, words) {
                full += &letters(part, t, words, i, 1.0);
            }
        }
        let full = Tree::from_str(&wrap(&full), &options(Vec::new())).map_err(|e| e.to_string())?;

        let (width, height) = SIZE;
        let mut body = format!(
            "<rect width=\"{width}\" height=\"{height}\" fill=\"{}\"/>",
            hex(self.background)
        );
        for (i, (part, words)) in self.parts.iter().zip(&words).enumerate() {
            let Some(words) = words else {
                continue;
            };
            let ((x, y), (w, h)) = (part.at, part.size);
            let area = (x, y, w, h);
            match &part.kind {
                Kind::Text(t) => {
                    let wide = t.fit.and(place(&full, i)).map_or(0.0, |p| p.2);
                    let by = t.fit.map_or(1.0, |fit| (fit / wide.max(1.0)).min(1.0));
                    body += &letters(part, t, words, i, by);
                }
                Kind::Box(b) => {
                    let color = hex(b.color);
                    let paint = match (b.line, b.fade) {
                        (Some(line), _) => {
                            format!("fill=\"none\" stroke=\"{color}\" stroke-width=\"{line}\"")
                        }
                        (None, false) => format!("fill=\"{color}\""),
                        (None, true) => {
                            let _ = write!(
                                body,
                                "<linearGradient id=\"f{i}\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">\
                                 <stop stop-color=\"{color}\"/>\
                                 <stop offset=\"1\" stop-color=\"{color}\" stop-opacity=\"0\"/></linearGradient>"
                            );
                            format!("fill=\"url(#f{i})\"")
                        }
                    };
                    let _ = write!(
                        body,
                        "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" opacity=\"{}\" {paint}/>",
                        b.opacity
                    );
                }
                Kind::Picture(_) => {
                    let _ = write!(
                        body,
                        "<image x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" \
                         preserveAspectRatio=\"xMidYMid slice\" href=\"picture:{i}\"/>"
                    );
                }
                Kind::Art(Art::Map, colors) => body += &art::map(area, colors, facts),
                Kind::Art(Art::Morse, colors) => body += &art::morse(area, colors, facts),
                Kind::Art(Art::Earth, colors) => body += &art::earth(area, colors, facts),
            }
        }
        static PHOTO: OnceLock<Arc<Vec<u8>>> = OnceLock::new();
        let picture = |part: &Part| match &part.kind {
            Kind::Picture(Some(file)) => Some(file.clone()),
            Kind::Picture(None) => Some(
                PHOTO
                    .get_or_init(|| Arc::new(EXAMPLE_PHOTO.to_vec()))
                    .clone(),
            ),
            _ => None,
        };
        let pictures = self.parts.iter().map(picture).collect();
        Tree::from_str(&wrap(&body), &options(pictures)).map_err(|e| e.to_string())
    }

    /// The card as a picture that is so many dots wide.
    pub fn draw(&self, facts: &Facts, dots: u32) -> Result<Drawn, String> {
        let tree = self.tree(facts)?;
        let scale = dots as f32 / SIZE.0;
        let mut pixels =
            Pixmap::new(dots, (SIZE.1 * scale).round() as u32).ok_or("The picture is too large")?;
        resvg::render(
            &tree,
            Transform::from_scale(scale, scale),
            &mut pixels.as_mut(),
        );
        let places = self.parts.iter().enumerate().map(|(i, part)| {
            self.words(part, facts)?;
            match part.kind {
                Kind::Text(_) => place(&tree, i),
                _ => Some((part.at.0, part.at.1, part.size.0, part.size.1)),
            }
        });
        let places = places.collect();
        Ok(Drawn { pixels, places })
    }

    /// The card as a PNG file to send or print.
    pub fn png(&self, facts: &Facts) -> Result<Vec<u8>, String> {
        let pixels = self.draw(facts, DOTS)?.pixels;
        let (width, height) = (pixels.width(), pixels.height());
        // Nothing on the card is transparent, so the colors need no conversion.
        let image = image::RgbaImage::from_raw(width, height, pixels.take())
            .ok_or("The picture is damaged")?;
        let mut file = std::io::Cursor::new(Vec::new());
        image::DynamicImage::from(image)
            .to_rgb8()
            .write_to(&mut file, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(file.into_inner())
    }
}

/// The name is also the name of the file.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || files::clean(name).trim().is_empty() {
        return Err("a card design needs a name".into());
    }
    if name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err("the name of a card design has 60 characters at most".into());
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn contact(call: &str) -> Contact {
        Contact {
            date: "2026-12-23".into(),
            time: "21:47".into(),
            call: call.into(),
            name: "Ayşe".into(),
            grid: "KN41".into(),
            band: "70 cm".into(),
            mhz: "436.795".into(),
            mode: "FM".into(),
            sent: "59".into(),
            satellite: "SO-50".into(),
            ..Default::default()
        }
    }

    pub fn facts(own: &str, their: &str) -> Facts {
        let own = [
            ("my_callsign", own),
            ("my_name", "Deniz"),
            ("my_place", "Frankfurt, Germany"),
            ("my_locator", "JO40"),
            ("my_power", "100 W"),
            ("my_antenna", "dipole"),
        ]
        .map(|(field, text)| (field, text.to_string()));
        Facts::new(&contact(their), &own, Location::from_grid("JO40"))
    }

    /// To look at them: PERFECT_SDR_CARDS=/tmp cargo test -p perfect-sdr card::
    fn save(name: &str, file: &[u8]) {
        if let Some(folder) = std::env::var_os("PERFECT_SDR_CARDS") {
            std::fs::write(PathBuf::from(folder).join(format!("{name}.png")), file).unwrap();
        }
    }

    #[test]
    fn draws_every_design() {
        assert_eq!(built_in().len(), BUILT_IN.len());
        for design in built_in() {
            for (own, their) in [("Q0ABC", "<Q1&Z>"), ("Q0/Q99ABCDE/P", "Q99/Q1ABCDE/MM")] {
                let facts = facts(own, their);
                let file = design.png(&facts).unwrap();
                save(&format!("{} {}", design.name, own.len()), &file);
                let image = image::load_from_memory(&file).unwrap();
                assert_eq!((image.width(), image.height()), (1680, 1080));
                let places = design.draw(&facts, 420).unwrap().places;
                for (part, place) in design.parts.iter().zip(places) {
                    let (x, y, w, h) = place.expect("every field is filled");
                    let fits = x >= -1.0 && y >= -20.0 && x + w <= 1401.0 && y + h <= 915.0;
                    assert!(fits || !part.is_text(), "{}: {part:?}", design.name);
                }
            }
        }
    }

    /// Station without a place and contact with a callsign only.
    #[test]
    fn draws_with_almost_nothing_known() {
        let contact = Contact {
            call: "Q0ABC".into(),
            ..Default::default()
        };
        let facts = Facts::new(&contact, &[("my_callsign", String::new())], None);
        for design in built_in() {
            design.draw(&facts, 420).unwrap();
        }
    }

    /// The land at the opposite side of the earth lies around the edge of the map, the sea does as well.
    #[test]
    fn fills_the_land_of_the_map() {
        let design = &built_in()[1];
        for (home, edge_is_land) in [("OM75", true), ("JO40", false)] {
            let facts = Facts::new(&contact("Q1ABC"), &[], Location::from_grid(home));
            let pixels = design.draw(&facts, 1400).unwrap().pixels;
            save(&format!("map {home}"), &design.png(&facts).unwrap());
            let is_land = |x, y| {
                let c = pixels.pixel(x, y).unwrap();
                (c.red(), c.green(), c.blue()) == (0xb9, 0xc3, 0xa6)
            };
            // Beside the middle, and near the edge between two lines.
            assert!(is_land(426, 464), "{home}");
            assert_eq!(is_land(540, 88), edge_is_land, "{home}");
        }
    }

    #[test]
    fn files_come_back_as_they_were() {
        for design in built_in() {
            assert_eq!(Design::read(&design.write()).as_ref(), Ok(&**design));
        }
        let mut own = Design::clone(&built_in()[2]);
        own.name = "Mine \"&\" <yours>".into();
        own.parts[0].kind = Kind::Picture(Some(Arc::new(shrink(EXAMPLE_PHOTO).unwrap())));
        assert_eq!(Design::read(&own.write()), Ok(own));
    }

    #[test]
    fn says_what_is_wrong_with_a_file() {
        let part =
            |text: &str| Design::read(&format!("format = 1\nname = \"A\"\n[[part]]\n{text}"));
        for (text, problem) in [
            ("kind = \"cube\"\nat = [0, 0]", "part 1: there is no kind"),
            (
                "kind = \"box\"\nat = [0, 0]\nsize = [1, 1]",
                "part 1: color",
            ),
            ("kind = \"box\"\nat = [0]", "part 1: color"),
            ("kind = \"morse\"\ncolors = [\"red\"]", "part 1: colors"),
            (
                "kind = \"box\"\ncolour = 1",
                "part 1: there is no value colour",
            ),
        ] {
            let result = part(text).unwrap_err();
            assert!(result.starts_with(problem), "{result}");
        }
        assert!(Design::read("name = \"A\"").is_err());
        assert!(Design::read("format = 2\nname = \"A\"").is_err());
        assert!(
            Design::read("format = 1\nname = 7 7")
                .unwrap_err()
                .starts_with("line 2")
        );
    }

    #[test]
    fn leaves_out_what_is_empty() {
        let mut facts = facts("Q0ABC", "Q1ABC");
        let place = "{my_place}, {my_locator}";
        assert_eq!(
            facts.fill(place).as_deref(),
            Some("Frankfurt, Germany, JO40")
        );
        facts.fields.insert("my_place", String::new());
        assert_eq!(facts.fill(place).as_deref(), Some("JO40"));
        facts.fields.insert("my_locator", " ".into());
        assert_eq!(facts.fill(place), None);
        assert_eq!(facts.fill("73").as_deref(), Some("73"));
        assert_eq!(facts.fill("{other}").as_deref(), Some("{other}"));
        assert_eq!(
            facts.clone().with_names().fill(place).as_deref(),
            Some("My place, My locator")
        );
        assert_eq!(facts.get("distance"), "1832 km");
    }

    #[test]
    fn makes_pictures_small() {
        let large = image::DynamicImage::new_rgb8(3000, 1000);
        let mut file = std::io::Cursor::new(Vec::new());
        large.write_to(&mut file, image::ImageFormat::Png).unwrap();
        let small = shrink(file.get_ref()).unwrap();
        let small = image::load_from_memory(&small).unwrap();
        assert_eq!((small.width(), small.height()), (2100, 700));
        assert!(shrink(b"not a picture").is_err());
    }

    #[test]
    fn own_designs_have_their_file() {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-cards-{}", std::process::id()));
        let mut own = Design::clone(&built_in()[0]);
        own.name = "Mine".into();
        own.save(&folder).unwrap();
        own.name = "Yours".into();
        own.save(&folder).unwrap();
        std::fs::write(folder.join("bad.toml"), "format = 1").unwrap();
        std::fs::write(folder.join("same.toml"), built_in()[1].write()).unwrap();
        let (designs, problems) = all(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(designs.len(), 6);
        assert_eq!(*designs[5], own);
        assert_eq!(problems.len(), 2, "{problems:?}");
    }
}
