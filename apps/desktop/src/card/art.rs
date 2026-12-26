// SPDX-License-Identifier: MPL-2.0

//! Drawings on a card that are made anew for each contact, as SVG in the units of the card.

use std::f64::consts::PI;
use std::fmt::Write;
use std::sync::OnceLock;

use super::{Area, Facts, hex};

type Place = (f64, f64);

/// The sign of a letter; other characters have none.
fn sign(letter: char) -> Option<&'static str> {
    const LETTERS: [&str; 26] = [
        ".-", "-...", "-.-.", "-..", ".", "..-.", "--.", "....", "..", ".---", "-.-", ".-..", "--",
        "-.", "---", ".--.", "--.-", ".-.", "...", "-", "..-", "...-", ".--", "-..-", "-.--",
        "--..",
    ];
    const DIGITS: [&str; 10] = [
        "-----", ".----", "..---", "...--", "....-", ".....", "-....", "--...", "---..", "----.",
    ];
    match letter {
        'A'..='Z' => Some(LETTERS[letter as usize - 'A' as usize]),
        '0'..='9' => Some(DIGITS[letter as usize - '0' as usize]),
        '/' => Some("-..-."),
        _ => None,
    }
}

/// The own callsign, one letter in each line with its sign beside it. Colors: signs, letters.
pub fn morse(area: Area, colors: &[u32], facts: &Facts) -> String {
    let (signs, letters) = (hex(colors[0]), hex(colors[1]));
    let call = facts.get("my_callsign").to_uppercase();
    let lines: Vec<(char, &str)> = call.chars().filter_map(|c| Some((c, sign(c)?))).collect();
    let (x, y, w, h) = area;
    let step = h / lines.len().max(1) as f32;
    let height = step.min(h / 5.0) * 0.62;
    // The length of the longest sign with the gaps between its parts.
    let units = |sign: &str| {
        let parts = sign.chars().map(|c| if c == '-' { 3.0 } else { 1.0 });
        parts.sum::<f32>() + 0.7 * (sign.len() as f32 - 1.0)
    };
    let longest = lines.iter().map(|l| units(l.1)).fold(1.0, f32::max);
    let left = height + 60.0 * w / 900.0;
    let unit = ((w - left) / longest).clamp(1.0, height * 0.72);
    let mut text = String::new();
    for (i, (letter, sign)) in lines.iter().enumerate() {
        let top = y + i as f32 * step;
        let _ = write!(
            text,
            "<text x=\"{}\" y=\"{}\" font-family=\"Work Sans\" font-weight=\"700\" font-size=\"{}\" \
             text-anchor=\"middle\" fill=\"{letters}\">{letter}</text>",
            x + height * 0.5,
            top + height * 0.98,
            height * 1.36,
        );
        let mut at = x + left;
        for part in sign.chars() {
            let wide = if part == '-' { 3.0 * unit } else { unit };
            let _ = write!(
                text,
                "<rect x=\"{at}\" y=\"{}\" width=\"{wide}\" height=\"{unit}\" rx=\"{}\" fill=\"{signs}\"/>",
                top + (height - unit) / 2.0,
                unit / 2.0,
            );
            at += wide + 0.7 * unit;
        }
    }
    text
}

/// The outlines of all land in degrees, longitude first.
fn land() -> &'static [Vec<Place>] {
    static LAND: OnceLock<Vec<Vec<Place>>> = OnceLock::new();
    LAND.get_or_init(|| {
        // The other maps of the app leave the Antarctic out, because it fills their lower edge.
        let south = include_str!("../../assets/antarctica.txt").lines();
        let corner = |text: &str| {
            let (x, y) = text.split_once(',')?;
            let (x, y): (f64, f64) = (x.parse().ok()?, y.parse().ok()?);
            Some((x / 10.0 - 180.0, 90.0 - y / 10.0))
        };
        include_str!("../../assets/land.txt")
            .lines()
            .chain(south)
            .map(|line| line.split(' ').filter_map(corner).collect())
            .collect()
    })
}

fn is_inside(ring: &[Place], (x, y): Place) -> bool {
    let mut inside = false;
    let mut last = ring[ring.len() - 1];
    for &corner in ring {
        if (corner.1 > y) != (last.1 > y)
            && x < (last.0 - corner.0) * (y - corner.1) / (last.1 - corner.1) + corner.0
        {
            inside = !inside;
        }
        last = corner;
    }
    inside
}

/// Points on land in rows that are one degree apart, the same distance beside each other everywhere.
fn dots() -> &'static [Place] {
    static DOTS: OnceLock<Vec<Place>> = OnceLock::new();
    DOTS.get_or_init(|| {
        let mut rings = Vec::new();
        for ring in land().iter().filter(|r| r.len() > 2) {
            let edge = |pick: fn(&Place) -> f64| {
                let all = ring.iter().map(pick);
                all.fold((f64::MAX, f64::MIN), |e, v| (e.0.min(v), e.1.max(v)))
            };
            rings.push((ring, edge(|p| p.0), edge(|p| p.1)));
        }
        let mut all = Vec::new();
        for latitude in -88..=88 {
            let latitude = latitude as f64;
            let row: Vec<_> = rings
                .iter()
                .filter(|r| (r.2.0..=r.2.1).contains(&latitude))
                .collect();
            let count = (360.0 * latitude.to_radians().cos()).max(1.0) as usize;
            for i in 0..count {
                let place = (-180.0 + 360.0 * i as f64 / count as f64, latitude);
                let hit = |r: &&&(&Vec<Place>, Place, Place)| {
                    (r.1.0..=r.1.1).contains(&place.0) && is_inside(r.0, place)
                };
                if row.iter().any(|r| hit(&r)) {
                    all.push(place);
                }
            }
        }
        all
    })
}

/// Points between the corners, so that a straight line of the flat map can bend.
fn dense(ring: &[Place]) -> impl Iterator<Item = Place> + '_ {
    ring.iter().enumerate().flat_map(|(i, &a)| {
        let b = ring[(i + 1) % ring.len()];
        let count = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) / 1.5)
            .ceil()
            .max(1.0) as usize;
        (0..count).map(move |n| {
            let part = n as f64 / count as f64;
            (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
        })
    })
}

/// How far it is from one place to another, and in which direction one starts. Both in radians, north is 0.
pub fn way(from: Place, to: Place) -> (f64, f64) {
    let (a, b) = (from.1.to_radians(), to.1.to_radians());
    let turn = (to.0 - from.0).to_radians();
    let far = (a.sin() * b.sin() + a.cos() * b.cos() * turn.cos()).clamp(-1.0, 1.0);
    let bearing = (turn.sin() * b.cos()).atan2(a.cos() * b.sin() - a.sin() * b.cos() * turn.cos());
    (far.acos(), bearing)
}

/// The place one reaches from another one, so far away in this direction.
fn beyond(from: Place, far: f64, bearing: f64) -> Place {
    let a = from.1.to_radians();
    let latitude = (a.sin() * far.cos() + a.cos() * far.sin() * bearing.cos())
        .clamp(-1.0, 1.0)
        .asin();
    let turn = (bearing.sin() * far.sin() * a.cos()).atan2(far.cos() - a.sin() * latitude.sin());
    let longitude = (from.0 + turn.to_degrees() + 540.0).rem_euclid(360.0) - 180.0;
    (longitude, latitude.to_degrees())
}

fn add(path: &mut String, points: impl IntoIterator<Item = Place>, close: bool) {
    for (i, (x, y)) in points.into_iter().enumerate() {
        let _ = write!(path, "{}{x:.1} {y:.1}", if i == 0 { 'M' } else { 'L' });
    }
    if close {
        path.push('Z');
    }
}

/// All directions and distances from the own station are right on this map. Colors: way, land, sea, lines.
pub fn map(area: Area, colors: &[u32], facts: &Facts) -> String {
    let [way_color, land_color, sea, ink] = std::array::from_fn(|i| hex(colors[i]));
    let size = (area.2.min(area.3) / 852.0) as f64;
    let (cx, cy) = (
        (area.0 + area.2 / 2.0) as f64,
        (area.1 + area.3 / 2.0) as f64 + 8.0 * size,
    );
    let radius = 388.0 * size;
    let home = facts.home.unwrap_or((0.0, 0.0));
    let at = |place: Place| {
        let (far, bearing) = way(home, place);
        let r = radius * far / PI;
        (cx + r * bearing.sin(), cy - r * bearing.cos())
    };
    let mut land_path = String::new();
    let other_side = ((home.0 + 360.0) % 360.0 - 180.0, -home.1);
    // What crosses the edge of the flat map is there twice, once at each side.
    let once = |r: &&Vec<Place>| {
        r.len() > 2 && r.iter().map(|p| p.0).sum::<f64>() >= -180.0 * r.len() as f64
    };
    for ring in land().iter().filter(once) {
        add(&mut land_path, dense(ring).map(at), true);
        // The land at the opposite side of the earth lies around the edge, outside of its own outline.
        if [0.0, 360.0]
            .iter()
            .any(|turn| is_inside(ring, (other_side.0 + turn, other_side.1)))
        {
            let edge = (0..180).map(|i| {
                let turn = i as f64 * PI / 90.0;
                (cx + radius * turn.sin(), cy - radius * turn.cos())
            });
            add(&mut land_path, edge, true);
        }
    }
    let mut text = format!(
        "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{radius}\" fill=\"{sea}\"/>\
         <path d=\"{land_path}\" fill=\"{land_color}\" fill-rule=\"evenodd\" stroke=\"{ink}\" stroke-opacity=\".45\" \
         stroke-width=\"{}\"/>",
        1.4 * size
    );
    for i in 1..4 {
        let _ = write!(
            text,
            "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{}\" fill=\"none\" stroke=\"{ink}\" stroke-opacity=\".6\" \
             stroke-width=\"{}\" stroke-dasharray=\"{} {}\"/>",
            radius * i as f64 / 4.0,
            1.3 * size,
            3.0 * size,
            6.0 * size,
        );
    }
    let (mut lines, mut ticks) = (String::new(), String::new());
    for degree in (0..360).step_by(5) {
        let (x, y) = (degree as f64).to_radians().sin_cos();
        let out = |r: f64| (cx + x * r, cy - y * r);
        let long = if degree % 10 == 0 { 12.0 } else { 7.0 } * size;
        add(&mut ticks, [out(radius - long), out(radius)], false);
        if degree % 30 != 0 {
            continue;
        }
        add(&mut lines, [out(24.0 * size), out(radius)], false);
        let (name, height, weight) = match degree {
            0 => ("N".to_string(), 28.0, 700),
            _ => (degree.to_string(), 20.0, 400),
        };
        let (nx, ny) = out(radius + 23.0 * size);
        let _ = write!(
            text,
            "<text x=\"{nx}\" y=\"{}\" font-family=\"Old Standard TT\" font-size=\"{}\" font-weight=\"{weight}\" \
             text-anchor=\"middle\" fill=\"{ink}\">{name}</text>",
            ny + height * 0.35 * size,
            height * size,
        );
    }
    let _ = write!(
        text,
        "<path d=\"{lines}\" stroke=\"{ink}\" stroke-opacity=\".55\" stroke-width=\"{}\"/>\
         <path d=\"{ticks}\" stroke=\"{ink}\" stroke-width=\"{}\"/>\
         <circle cx=\"{cx}\" cy=\"{cy}\" r=\"{radius}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"{}\"/>",
        size,
        1.5 * size,
        4.0 * size,
    );
    if facts.home.is_none() {
        return text;
    }
    if let Some((x, y)) = facts.there.map(at) {
        let _ = write!(
            text,
            "<path d=\"M{cx} {cy}L{x} {y}\" stroke=\"{way_color}\" stroke-width=\"{}\"/>\
             <circle cx=\"{x}\" cy=\"{y}\" r=\"{}\" fill=\"{way_color}\" stroke=\"#ffffff\" stroke-width=\"{}\"/>",
            6.0 * size,
            13.0 * size,
            4.0 * size,
        );
    }
    let _ = write!(
        text,
        "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{}\" fill=\"#ffffff\" stroke=\"{way_color}\" stroke-width=\"{}\"/>",
        10.0 * size,
        5.0 * size,
    );
    text
}

/// The earth from above, with both stations, and a satellite between them that sees both. Where the satellite really was
/// is not in the logbook. Colors: what it sees, land, stations, earth.
pub fn earth(area: Area, colors: &[u32], facts: &Facts) -> String {
    let [seen, land_color, ink, ground] = std::array::from_fn(|i| hex(colors[i]));
    let (left, top, w, h) = area;
    let size = (w / 1400.0) as f64;
    let (home, there) = (facts.home, facts.there);
    // The satellite is above the middle between the stations.
    let (below, reach) = match (home, there) {
        (Some(a), Some(b)) => {
            let (far, bearing) = way(a, b);
            (
                beyond(a, far / 2.0, bearing),
                (far / 2.0 + 0.1).clamp(0.42, 1.35),
            )
        }
        (Some(a), None) | (None, Some(a)) => (a, 0.42),
        _ => ((8.0, 48.0), 0.42),
    };
    // The earth is turned so that this is a little below its upper edge.
    let turned = below.1 - 50.0;
    let (sin, cos) = turned.to_radians().sin_cos();
    let (cx, cy, radius) = (
        left as f64 + 640.0 * size,
        top as f64 + 1230.0 * size,
        860.0 * size,
    );
    // Where a place is, and how far in front of the edge.
    let at = |place: Place, high: f64| {
        let (latitude, turn) = (place.1.to_radians(), (place.0 - below.0 - 5.0).to_radians());
        let front = sin * latitude.sin() + cos * latitude.cos() * turn.cos();
        let x = cx + high * radius * latitude.cos() * turn.sin();
        let y = cy - high * radius * (cos * latitude.sin() - sin * latitude.cos() * turn.cos());
        (x, y, front)
    };
    let mut text = format!(
        "<svg x=\"{left}\" y=\"{top}\" width=\"{w}\" height=\"{h}\" viewBox=\"{left} {top} {w} {h}\">"
    );
    // Stars, the same on every card.
    let mut number = 7_u32;
    let mut chance = |most: f64| {
        number = number.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (number >> 16 & 0x7fff) as f64 / 32_768.0 * most
    };
    for _ in 0..150 {
        let (x, y) = (
            left as f64 + chance(w as f64),
            top as f64 + chance(h as f64 * 0.9),
        );
        let r = (0.8 + chance(1.2)) * size;
        let _ = write!(
            text,
            "<circle cx=\"{x:.0}\" cy=\"{y:.0}\" r=\"{r:.1}\" fill=\"{ink}\" fill-opacity=\".55\"/>"
        );
    }
    let _ = write!(
        text,
        "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{radius}\" fill=\"{ground}\" stroke=\"{land_color}\" \
         stroke-opacity=\".5\" stroke-width=\"{}\"/>",
        2.0 * size
    );
    let (mut far_dots, mut near_dots) = (String::new(), String::new());
    let floor = (top + h) as f64 + 10.0;
    for &place in dots() {
        let (x, y, front) = at(place, 1.0);
        if front < 0.03 || y > floor {
            continue;
        }
        let near = way(below, place).0 < reach;
        let path = if near { &mut near_dots } else { &mut far_dots };
        // A line without length whose round ends are the dot.
        let _ = write!(path, "M{x:.1} {y:.1}h.01");
    }
    for (dots, color, wide) in [(far_dots, &land_color, 6.8), (near_dots, &seen, 9.0)] {
        let _ = write!(
            text,
            "<path d=\"{dots}\" stroke=\"{color}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>",
            wide * size
        );
    }
    let mut edge = String::new();
    let around = (0..180).map(|i| {
        let (x, y, front) = at(beyond(below, reach, i as f64 * PI / 90.0), 1.0);
        if front >= 0.0 {
            return (x, y);
        }
        // Behind the earth the edge of the earth is what can be seen.
        let far = (x - cx).hypot(y - cy).max(1.0);
        (cx + (x - cx) / far * radius, cy + (y - cy) / far * radius)
    });
    add(&mut edge, around, true);
    let _ = write!(
        text,
        "<path d=\"{edge}\" fill=\"{seen}\" fill-opacity=\".1\" stroke=\"{seen}\" stroke-width=\"{}\"/>",
        2.5 * size
    );
    const HIGH: f64 = 1.17;
    let mut orbit = String::new();
    let path = (-35..=32)
        .map(|i| {
            let turn = i as f64 * 2.0;
            at((below.0 + turn * 0.55, below.1 + turn), HIGH)
        })
        .filter(|p| p.2 > -0.35);
    add(&mut orbit, path.map(|p| (p.0, p.1)), false);
    let _ = write!(
        text,
        "<path d=\"{orbit}\" fill=\"none\" stroke=\"{land_color}\" stroke-opacity=\".8\" stroke-width=\"{}\" \
         stroke-dasharray=\"{} {}\"/>",
        2.5 * size,
        10.0 * size,
        9.0 * size,
    );
    let (sx, sy, _) = at(below, HIGH);
    for (x, y, front) in [home, there].into_iter().flatten().map(|p| at(p, 1.0)) {
        if front < 0.0 {
            continue;
        }
        let _ = write!(
            text,
            "<path d=\"M{sx} {sy}L{x} {y}\" stroke=\"{ink}\" stroke-width=\"{}\"/>\
             <circle cx=\"{x}\" cy=\"{y}\" r=\"{}\" fill=\"{ink}\" stroke=\"{ground}\" stroke-width=\"{}\"/>",
            3.0 * size,
            9.0 * size,
            3.0 * size,
        );
    }
    let _ = write!(
        text,
        "<g transform=\"translate({sx} {sy}) rotate(-28) scale({size})\" fill=\"{ink}\">\
         <path d=\"M-17 -17h34v34h-34zM-78 -12h52v24h-52zM26 -12h52v24h-52zM-26 -2.5h52v5h-52z\"/>\
         <path d=\"M-65 -12v24M-52 -12v24M-39 -12v24M39 -12v24M52 -12v24M65 -12v24\" stroke=\"{ground}\" \
         stroke-width=\"2\"/></g></svg>"
    );
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_way_and_direction() {
        let (lisbon, tokyo) = ((-9.1, 38.7), (139.7, 35.7));
        let (far, bearing) = way(lisbon, tokyo);
        assert!((far * 6371.0 - 11_143.0).abs() < 20.0);
        assert!((bearing.to_degrees() - 25.0).abs() < 1.0);
        let (x, y) = beyond(lisbon, far, bearing);
        assert!((x - tokyo.0).abs() < 1e-6 && (y - tokyo.1).abs() < 1e-6);
    }

    #[test]
    fn knows_land_from_sea() {
        let is_land = |place| land().iter().any(|r| r.len() > 2 && is_inside(r, place));
        for place in [
            (9.0, 50.0),
            (133.0, -25.0),
            (0.0, -80.0),
            (90.0, -89.0),
            (-175.0, 67.0),
        ] {
            assert!(is_land(place), "{place:?}");
        }
        assert!(!is_land((-30.0, 30.0)));
        assert!((5_000..20_000).contains(&dots().len()));
    }

    #[test]
    fn has_a_sign_for_each_letter_of_a_callsign() {
        assert_eq!(sign('Q'), Some("--.-"));
        assert_eq!(sign('/'), Some("-..-."));
        assert_eq!(sign('é'), None);
    }
}
