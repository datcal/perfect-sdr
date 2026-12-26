// SPDX-License-Identifier: MPL-2.0

//! Pictures of the streets for the map in the settings, from OpenStreetMap.
//!
//! Its servers are run on donations. By their rules (https://operations.osmfoundation.org/policies/tiles/) only what
//! somebody looks at is loaded, each picture is kept for a week, and the map says where it is from.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use gpui::RenderImage;
use image::{Frame, RgbaImage};

use crate::draw::Brush;
use crate::orbit_data::agent;
use crate::theme::*;

const SOURCE: &str = "https://tile.openstreetmap.org";
/// Who made the map.
pub const RIGHTS: &str = "https://www.openstreetmap.org/copyright";
/// Pixels of a picture, across and down.
const SIDE: f64 = 256.0;
/// Pixels for a degree from which on there are streets. Before that nothing is loaded.
const FROM: f32 = 257.0;
/// The largest map there is.
const DEEPEST: u32 = 19;
/// So many are loaded at once.
const AT_ONCE: usize = 4;
/// So many stay in memory.
const MOST: usize = 160;
const FRESH: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How long to wait after an error.
const PAUSE: Duration = Duration::from_secs(20);

/// The zoom, and how many pictures there are to the left and above.
type Key = (u32, u32, u32);
type Answer = (Key, Option<Vec<u8>>);

enum Tile {
    Coming,
    Here(Arc<RenderImage>),
    Failed(Instant),
}

/// A picture and where it belongs: left, top and size in the degrees of the map.
#[derive(Clone)]
pub struct Piece {
    corner: (f64, f64),
    size: f64,
    image: Arc<RenderImage>,
}

pub struct Streets {
    tiles: HashMap<Key, Tile>,
    /// Of the theme the pictures were made for.
    version: u32,
    answers: (Sender<Answer>, Receiver<Answer>),
    agent: Option<ureq::Agent>,
}

impl Default for Streets {
    fn default() -> Self {
        Self {
            tiles: HashMap::new(),
            version: 0,
            answers: channel(),
            agent: None,
        }
    }
}

/// Pixels for a degree at this zoom.
pub fn scale_of(zoom: u32) -> f32 {
    (SIDE * f64::from(zoom).exp2() / 360.0) as f32
}

/// The zoom whose pictures fit best.
pub fn zoom_of(scale: f32) -> u32 {
    let zoom = (f64::from(scale) * 360.0 / SIDE).log2().round();
    zoom.clamp(0.0, f64::from(DEEPEST)) as u32
}

/// The pictures in an area of this many pixels, the ones in the middle first.
fn seen((x, y): (f64, f64), scale: f32, (w, h): (f32, f32)) -> Vec<Key> {
    let zoom = zoom_of(scale);
    let count = 1i64 << zoom;
    let size = 360.0 / count as f64;
    let half = |pixels: f32| f64::from(pixels / scale) / 2.0;
    let range = |at: f64, half: f64| {
        ((at - half) / size).floor() as i64..=((at + half) / size).floor() as i64
    };
    // The map starts 90 degrees above the pole of the other maps.
    let y = y + 90.0;
    let mut all: Vec<(f64, Key)> = Vec::new();
    for row in range(y, half(h)).filter(|row| (0..count).contains(row)) {
        for column in range(x, half(w)) {
            let away = ((column as f64 + 0.5) * size - x).hypot((row as f64 + 0.5) * size - y);
            all.push((away, (zoom, column.rem_euclid(count) as u32, row as u32)));
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|a| a.1).collect()
}

fn folder() -> Option<PathBuf> {
    Some(crate::config::folder()?.join("streets"))
}

fn is_younger(path: &Path, age: Duration) -> bool {
    let changed = path.metadata().and_then(|m| m.modified()).ok();
    changed.is_some_and(|c| c.elapsed().is_ok_and(|a| a < age))
}

/// Removes the pictures that are too old to be shown again.
fn tidy(folder: &Path) {
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if !is_younger(&file.path(), FRESH) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// A picture from the disk or from the server. Errors have no words, because the address says where somebody lives.
fn load(agent: &ureq::Agent, source: &str, folder: Option<&Path>, key: Key) -> Option<Vec<u8>> {
    let (zoom, x, y) = key;
    let kept = folder.map(|f| f.join(format!("{zoom}-{x}-{y}.png")));
    if let Some(path) = kept.as_ref().filter(|p| is_younger(p, FRESH))
        && let Ok(bytes) = std::fs::read(path)
    {
        return Some(bytes);
    }
    let url = format!("{source}/{zoom}/{x}/{y}.png");
    let bytes = agent.get(&url).call().ok()?.body_mut().read_to_vec().ok()?;
    if let (Some(path), Some(folder)) = (kept, folder) {
        // Written beside its place first, so that a crash leaves no half of a picture.
        let new = path.with_extension("new");
        let _ = std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::write(&new, &bytes))
            .and_then(|()| std::fs::rename(&new, &path));
    }
    Some(bytes)
}

/// Makes the picture fit the theme: on a dark one, light becomes dark and the colors get weak.
fn dressed(bytes: &[u8], dark: bool) -> Option<Arc<RenderImage>> {
    let mut image: RgbaImage = image::load_from_memory(bytes).ok()?.to_rgba8();
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0.map(f32::from);
        let light = 0.3 * r + 0.59 * g + 0.11 * b;
        let (base, color) = match dark {
            true => (34.0 + (255.0 - light) * 0.82, 0.35),
            false => (light, 0.8),
        };
        let part = |c: f32| (base + (c - light) * color).clamp(0.0, 255.0) as u8;
        // The other way around, as the window wants it.
        pixel.0 = [part(b), part(g), part(r), a as u8];
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

impl Streets {
    /// What there is to draw for this part of the map, the coarse pictures first. Loads what is missing.
    pub fn look(
        &mut self,
        center: (f64, f64),
        scale: f32,
        area: (f32, f32),
        cx: &mut gpui::App,
    ) -> Vec<Piece> {
        let land = theme().land;
        let dark = ((land >> 16) & 0xff) + ((land >> 8) & 0xff) + (land & 0xff) < 3 * 128;
        let version = crate::themes::version();
        if self.version != version {
            self.version = version;
            self.keep_only(cx, |_, tile| matches!(tile, Tile::Coming));
        }
        while let Ok((key, bytes)) = self.answers.1.try_recv() {
            let image = bytes.and_then(|b| dressed(&b, dark));
            let tile = image.map_or_else(|| Tile::Failed(Instant::now()), Tile::Here);
            self.tiles.insert(key, tile);
        }
        if scale < FROM {
            return Vec::new();
        }
        let wanted = seen(center, scale, area);
        let coming = |tiles: &HashMap<Key, Tile>| {
            let coming = tiles.values().filter(|t| matches!(t, Tile::Coming));
            coming.count()
        };
        for key in &wanted {
            let missing = match self.tiles.get(key) {
                None => true,
                Some(Tile::Failed(time)) => time.elapsed() > PAUSE,
                Some(_) => false,
            };
            if missing && coming(&self.tiles) < AT_ONCE {
                self.start(*key);
            }
        }
        // While a picture is on its way, a part of a coarser one is in its place.
        let shown = |key: &Key| {
            let (zoom, x, y) = *key;
            wanted.iter().any(|w| {
                w.0.checked_sub(zoom)
                    .is_some_and(|up| (w.1 >> up, w.2 >> up) == (x, y))
            })
        };
        if self.tiles.len() > MOST {
            self.keep_only(cx, |key, tile| shown(key) || matches!(tile, Tile::Coming));
        }
        let mut pieces: Vec<(u32, Piece)> = self
            .tiles
            .iter()
            .filter(|(key, _)| shown(key))
            .filter_map(|(&(zoom, x, y), tile)| {
                let Tile::Here(image) = tile else { return None };
                let size = 360.0 / f64::from(zoom).exp2();
                let corner = (f64::from(x) * size, f64::from(y) * size - 90.0);
                let image = image.clone();
                Some((
                    zoom,
                    Piece {
                        corner,
                        size,
                        image,
                    },
                ))
            })
            .collect();
        pieces.sort_by_key(|p| p.0);
        pieces.into_iter().map(|p| p.1).collect()
    }

    /// Whether the last try to load something went wrong.
    pub fn is_away(&self) -> bool {
        self.tiles.values().any(|t| matches!(t, Tile::Failed(_)))
    }

    /// Whether there are streets on a map with so many pixels for a degree.
    pub fn has(scale: f32) -> bool {
        scale >= FROM
    }

    fn start(&mut self, key: Key) {
        let agent = match &self.agent {
            Some(agent) => agent.clone(),
            None => {
                std::thread::spawn(|| folder().iter().for_each(|f| tidy(f)));
                self.agent.insert(agent()).clone()
            }
        };
        self.tiles.insert(key, Tile::Coming);
        let sender = self.answers.0.clone();
        std::thread::spawn(move || {
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send((key, load(&agent, SOURCE, folder().as_deref(), key)));
        });
    }

    /// Forgets the other pictures, also in the memory of the graphics card.
    fn keep_only(&mut self, cx: &mut gpui::App, keep: impl Fn(&Key, &Tile) -> bool) {
        self.tiles.retain(|key, tile| {
            let stays = keep(key, tile);
            if let (false, Tile::Here(image)) = (stays, tile) {
                cx.drop_image(image.clone(), None);
            }
            stays
        });
    }
}

pub fn paint(b: &mut Brush, pieces: &[Piece]) {
    for piece in pieces {
        b.image(piece.corner, piece.size, piece.image.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_only_for_what_is_seen() {
        // Pariser Platz in Berlin, compared with the numbers of openstreetmap.org.
        let place = crate::atlas::spot(52.5163, 13.3777);
        let keys = seen(place, scale_of(16), (100.0, 100.0));
        assert_eq!(keys[0], (16, 35203, 21493));
        assert!(keys.len() <= 4);
        assert!(seen(place, scale_of(16), (940.0, 440.0)).len() <= 15);
        // Around the back of the earth.
        let keys = seen((0.0, 90.0), scale_of(3), (300.0, 10.0));
        assert!(keys.iter().any(|k| k.1 == 7) && keys.iter().any(|k| k.1 == 0));
        assert_eq!(zoom_of(scale_of(17) * 1.3), 17);
        assert_eq!(zoom_of(1e9), DEEPEST);
    }

    #[test]
    fn makes_the_picture_dark_on_a_dark_theme() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let white = RgbaImage::from_pixel(2, 2, image::Rgba([255; 4]));
        white.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let first = |dark| dressed(bytes.get_ref(), dark).unwrap().as_bytes(0).unwrap()[0];
        assert!(first(true) < 60);
        assert_eq!(first(false), 255);
        assert!(dressed(b"<html>", true).is_none());
    }

    #[test]
    fn a_kept_picture_is_not_loaded_again() {
        let folder = std::env::temp_dir().join(format!("streets-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("3-1-2.png"), "kept").unwrap();
        let nobody = "http://127.0.0.1:1";
        let agent = agent();
        let kept = load(&agent, nobody, Some(&folder), (3, 1, 2));
        assert_eq!(kept.as_deref(), Some(&b"kept"[..]));
        assert_eq!(load(&agent, nobody, Some(&folder), (3, 1, 3)), None);
        let old = std::time::SystemTime::now() - 2 * FRESH;
        let file = std::fs::File::options()
            .write(true)
            .open(folder.join("3-1-2.png"));
        file.unwrap().set_modified(old).unwrap();
        assert_eq!(load(&agent, nobody, Some(&folder), (3, 1, 2)), None);
        tidy(&folder);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
