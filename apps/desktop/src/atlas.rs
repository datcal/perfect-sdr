// SPDX-License-Identifier: MPL-2.0

//! A map that is good enough to find one's own town: coasts, borders, towns and the squares of the grid locators. The
//! other maps show the whole world and get along with the few points in `draw.rs`.
//!
//! Its units are degrees from 180° west. Down it has the projection of the street maps on the web, where north and south
//! are as much too large as east and west, so that streets keep their shape. The equator is at 90 as on the other maps.

use std::sync::OnceLock;

use gpui::{TextAlign, rgb};

use crate::draw::Brush;
use crate::streets::Piece;
use crate::theme::*;
use perfect_sdr_orbit::Location;

type Point = (f32, f32);

/// Pixels for a degree from which on a small square of a locator does not fit on the map any more.
const FAR: f32 = 9000.0;
/// The largest latitude on the map, which is a square then.
const NORTH: f64 = 85.0511;

fn down(latitude: f64) -> f64 {
    let latitude = latitude.clamp(-NORTH, NORTH).to_radians();
    90.0 - latitude.tan().asinh().to_degrees()
}

/// A place on this map.
pub fn spot(latitude: f64, longitude: f64) -> (f64, f64) {
    (longitude + 180.0, down(latitude))
}

/// Latitude and longitude of a place on this map.
pub fn position((x, y): (f64, f64)) -> (f64, f64) {
    let latitude = (90.0 - y).to_radians().sinh().atan().to_degrees();
    (latitude, x - 180.0)
}

fn near((x, y): (f64, f64)) -> Point {
    (x as f32, y as f32)
}

struct Area {
    points: Vec<Point>,
    /// Left, top, right and bottom.
    edges: [f32; 4],
}

struct Town {
    place: Point,
    /// Pixels for a degree from which on it is named.
    from: f32,
    name: &'static str,
}

#[derive(Default)]
struct Atlas {
    land: Vec<Area>,
    /// Water inside of the land.
    holes: Vec<Area>,
    borders: Vec<Area>,
    /// The important ones first.
    towns: Vec<Town>,
}

/// Lines with a kind and points in hundredths of a degree. Each point counts from the one before.
fn atlas() -> &'static Atlas {
    static ATLAS: OnceLock<Atlas> = OnceLock::new();
    ATLAS.get_or_init(|| {
        let pair = |text: &str| -> Option<Point> {
            let (x, y) = text.split_once(',')?;
            Some((
                x.parse::<f32>().ok()? / 100.0,
                y.parse::<f32>().ok()? / 100.0,
            ))
        };
        // The file counts degrees down from the pole.
        let turned = |(x, y): Point| (x, down(90.0 - f64::from(y)) as f32);
        let mut atlas = Atlas::default();
        for line in include_str!("../assets/atlas.txt").lines() {
            let Some((kind, rest)) = line.split_once(' ') else {
                continue;
            };
            if kind == "city" {
                let mut parts = rest.splitn(3, ' ');
                let place = parts.next().and_then(pair).map(turned);
                let zoom = parts.next().and_then(|z| z.parse::<f32>().ok());
                if let (Some(place), Some(zoom), Some(name)) = (place, zoom, parts.next()) {
                    // The zoom of web maps, whose world is 256 pixels wide at first. A little earlier than there.
                    let from = 256.0 * (zoom - 0.6).exp2() / 360.0;
                    atlas.towns.push(Town { place, from, name });
                }
                continue;
            }
            let mut at = (0.0, 0.0);
            let points: Vec<Point> = rest
                .split(' ')
                .filter_map(pair)
                .map(|(x, y)| {
                    at = (at.0 + x, at.1 + y);
                    turned(at)
                })
                .collect();
            let start = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            let edges = points.iter().fold(start, |[l, t, r, b], p| {
                [l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1)]
            });
            let area = Area { points, edges };
            match kind {
                "land" => atlas.land.push(area),
                "hole" => atlas.holes.push(area),
                _ => atlas.borders.push(area),
            }
        }
        atlas
    })
}

/// What can be seen of an area. Without this, a large map would draw the whole of Asia for one town.
fn clipped(points: &[Point], [left, top, right, bottom]: [f32; 4]) -> Vec<Point> {
    let sides: [(bool, f32, f32); 4] = [
        (true, left, 1.0),
        (true, right, -1.0),
        (false, top, 1.0),
        (false, bottom, -1.0),
    ];
    let mut points = points.to_vec();
    for (across, limit, way) in sides {
        let inside = |p: &Point| ((if across { p.0 } else { p.1 }) - limit) * way >= 0.0;
        let mut cut = Vec::with_capacity(points.len());
        for (i, p) in points.iter().enumerate() {
            let q = &points[(i + 1) % points.len()];
            if inside(p) {
                cut.push(*p);
            }
            if inside(p) != inside(q) {
                let (from, to) = if across { (p.0, q.0) } else { (p.1, q.1) };
                let part = (limit - from) / (to - from);
                cut.push((p.0 + (q.0 - p.0) * part, p.1 + (q.1 - p.1) * part));
            }
        }
        points = cut;
    }
    points
}

/// Leaves out points that are closer than this to the one before.
fn thinned(points: &[Point], step: f32) -> Vec<Point> {
    let mut all: Vec<Point> = Vec::new();
    for (i, p) in points.iter().enumerate() {
        let near = |q: &Point| (p.0 - q.0).abs().max((p.1 - q.1).abs()) < step;
        if i + 1 == points.len() || !all.last().is_some_and(near) {
            all.push(*p);
        }
    }
    all
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Corner and size of the square of a grid locator of 4 or 6 characters.
fn square(grid: &str) -> Option<(Point, Point)> {
    let middle = Location::from_grid(grid)?;
    let size = match grid.trim().len() {
        4 => (2.0, 1.0),
        6 => (1.0 / 12.0, 1.0 / 24.0),
        _ => (1.0 / 120.0, 1.0 / 240.0),
    };
    let (north, west) = (
        middle.latitude + size.1 / 2.0,
        middle.longitude - size.0 / 2.0,
    );
    let (from, to) = (spot(north, west), spot(north - size.1, west + size.0));
    Some((near(from), near((to.0 - from.0, to.1 - from.1))))
}

/// Draws the map with the square of this grid locator, perhaps a place with its name, and streets if there are some.
pub fn paint(b: &mut Brush, grid: &str, pin: Option<&((f64, f64), String)>, streets: &[Piece]) {
    let seen = b.seen();
    let pixel = 1.0 / b.scale;
    // The map is drawn three times beside each other, mostly out of sight.
    if !overlap(seen, [0.0, -90.0, 360.0, 270.0]) {
        return;
    }
    let atlas = atlas();
    // A bit more, so that the cut is not seen.
    let more = 4.0 * pixel;
    let room = [
        seen[0] - more,
        seen[1] - more,
        seen[2] + more,
        seen[3] + more,
    ];
    for (areas, color) in [(&atlas.land, theme().land), (&atlas.holes, theme().sea)] {
        for area in areas.iter().filter(|a| overlap(a.edges, room)) {
            let points = thinned(&clipped(&area.points, room), 0.7 * pixel);
            if points.len() > 2 {
                b.shape(&points, None, rgb(color));
            }
        }
    }
    for border in atlas.borders.iter().filter(|a| overlap(a.edges, room)) {
        b.shape(
            &thinned(&border.points, 0.7 * pixel),
            Some(1.0),
            rgb(hue().mark),
        );
    }

    crate::streets::paint(b, streets);

    // Large squares first, small ones when there is room for them.
    let lines = |b: &mut Brush, (wide, high): (f64, f64), color: gpui::Rgba| {
        let first = |from: f64, step: f64| (from / step).floor() as i32;
        let [west, top, east, bottom] = seen.map(f64::from);
        let (north, south) = (position((0.0, top)).0, position((0.0, bottom)).0);
        for i in first(west, wide)..=first(east, wide) {
            let x = (f64::from(i) * wide) as f32;
            b.rect(x, seen[1], pixel, seen[3] - seen[1], color);
        }
        for i in first(south, high)..=first(north, high) {
            let y = down(f64::from(i) * high) as f32;
            b.rect(seen[0], y, seen[2] - seen[0], pixel, color);
        }
    };
    let faint = |opacity| clear(hue().text_dim, opacity);
    // Among houses, the edges of squares would only be long lines without a meaning.
    let far = b.scale < FAR;
    if far && b.scale > 200.0 {
        lines(b, (1.0 / 12.0, 1.0 / 24.0), faint(0x24));
    }
    if far && b.scale > 14.0 {
        lines(
            b,
            (2.0, 1.0),
            faint(if b.scale > 200.0 { 0x70 } else { 0x38 }),
        );
    } else if far {
        lines(b, (20.0, 10.0), faint(0x38));
    }

    if let Some(((x, y), (w, h))) = square(grid).filter(|_| far) {
        let strong = hue().text_strong;
        // Streets have to stay readable.
        if streets.is_empty() {
            b.rect(x, y, w, h, clear(strong, 0x30));
        }
        let frame = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)];
        b.shape(&frame, Some(2.0), rgb(strong));
        // Too small to be found otherwise.
        if w * b.scale < 14.0 {
            let middle = (x + w / 2.0, y + h / 2.0);
            b.circle(middle, 9.0 * pixel, Some(2.0), rgb(strong));
        }
    }

    // A name is left out if it would lie on a more important one.
    let mut taken: Vec<[f32; 4]> = Vec::new();
    if let Some((place, name)) = pin {
        let place = near(*place);
        let strong = hue().text_strong;
        b.circle(place, 5.0 * pixel, None, rgb(strong));
        let at = (place.0 + 11.0 * pixel, place.1 + 5.0 * pixel);
        b.text(name, at, 15.0, TextAlign::Left, strong, Some(theme().land));
        let wide = (name.chars().count() as f32 * 8.5 + 24.0) * pixel;
        let (left, top) = (place.0 - 8.0 * pixel, place.1 - 11.0 * pixel);
        taken.push([left, top, place.0 + wide, place.1 + 11.0 * pixel]);
    }
    // Street maps have names of their own.
    let towns = if streets.is_empty() {
        &atlas.towns[..]
    } else {
        &[]
    };
    for town in towns {
        let (x, y) = town.place;
        if town.from > b.scale || !overlap([x, y, x + pixel, y + pixel], seen) {
            continue;
        }
        let wide = (town.name.chars().count() as f32 * 7.2 + 18.0) * pixel;
        let place = [x - 6.0 * pixel, y - 9.0 * pixel, x + wide, y + 9.0 * pixel];
        if taken.iter().any(|t| overlap(*t, place)) {
            continue;
        }
        taken.push(place);
        b.circle((x, y), 2.4 * pixel, None, rgb(hue().text));
        let at = (x + 7.0 * pixel, y + 4.5 * pixel);
        b.text(
            town.name,
            at,
            13.0,
            TextAlign::Left,
            hue().text,
            Some(theme().land),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_whole_atlas() {
        let atlas = atlas();
        assert_eq!((atlas.land.len(), atlas.holes.len()), (1420, 1));
        assert_eq!((atlas.borders.len(), atlas.towns.len()), (392, 7342));
        let all = atlas.land.iter().chain(&atlas.holes).chain(&atlas.borders);
        for area in all {
            assert!(area.points.len() > 1);
            assert!(overlap(area.edges, [0.0, -90.0, 360.0, 270.0]));
        }
        let town = |name| atlas.towns.iter().find(|t| t.name == name).unwrap();
        let (x, y) = town("Berlin").place;
        assert!((x - 193.4).abs() < 0.1 && (f64::from(y) - down(52.5)).abs() < 0.2);
        assert!(town("Berlin").from < town("Frankfurt").from);
    }

    #[test]
    fn cuts_off_what_is_out_of_sight() {
        let area = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let cut = clipped(&area, [5.0, -5.0, 20.0, 5.0]);
        assert_eq!(cut.len(), 4);
        for corner in [(5.0, 0.0), (10.0, 0.0), (10.0, 5.0), (5.0, 5.0)] {
            assert!(cut.contains(&corner), "{cut:?}");
        }
        assert!(clipped(&area, [20.0, 20.0, 30.0, 30.0]).is_empty());
        // All around the view: the view itself is left.
        assert_eq!(clipped(&area, [2.0, 2.0, 3.0, 3.0]).len(), 4);
    }

    #[test]
    fn keeps_the_ends_of_a_line() {
        let line = [(0.0, 0.0), (0.1, 0.0), (0.2, 0.0), (2.0, 0.0), (2.1, 0.0)];
        assert_eq!(thinned(&line, 1.0), [(0.0, 0.0), (2.0, 0.0), (2.1, 0.0)]);
    }

    #[test]
    fn finds_the_way_back_from_the_map() {
        let (latitude, longitude) = position(spot(52.5163, 13.3777));
        assert!((latitude - 52.5163).abs() < 1e-9 && (longitude - 13.3777).abs() < 1e-9);
        assert_eq!(spot(0.0, 0.0), (180.0, 90.0));
        assert!((down(NORTH) + 90.0).abs() < 0.01);
    }

    #[test]
    fn knows_the_square_of_a_locator() {
        let near = |a: Point, b: Point| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-3;
        let (corner, size) = square("JO40").unwrap();
        assert!(near(corner, (188.0, down(51.0) as f32)));
        assert!(near(size, (2.0, (down(50.0) - down(51.0)) as f32)));
        let (corner, _) = square("JO40aa").unwrap();
        assert!(near(corner, (188.0, down(50.0 + 1.0 / 24.0) as f32)));
        assert!(square("JO4").is_none());
    }
}
