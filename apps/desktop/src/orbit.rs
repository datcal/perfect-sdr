// SPDX-License-Identifier: MPL-2.0

//! Made-up satellite passes that move like real ones: circular orbits, fitted so that the first pass is always now.
//! They have nothing to do with where the satellites really are.

use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

const EARTH: f64 = 6371.0;
/// Latitude and longitude of the station, the middle of the locator JO62.
pub const HOME: (f64, f64) = (52.5, 13.0);

/// Something a satellite sends on.
pub struct Channel {
    pub name: &'static str,
    /// In MHz.
    pub down: f64,
    pub up: &'static str,
    pub mode: &'static str,
}

pub struct Satellite {
    pub name: &'static str,
    /// In degrees.
    inclination: f64,
    /// In km.
    pub height: f64,
    pub weather: bool,
    pub channels: &'static [Channel],
}

const fn channel(name: &'static str, down: f64, up: &'static str, mode: &'static str) -> Channel {
    Channel {
        name,
        down,
        up,
        mode,
    }
}

pub const SATELLITES: [Satellite; 6] = [
    Satellite {
        name: "ISS",
        inclination: 51.6,
        height: 420.0,
        weather: false,
        channels: &[
            channel("Voice", 145.8, "None", "NFM"),
            channel("APRS", 145.825, "145.825", "NFM"),
            channel("Repeater", 437.8, "145.990", "NFM"),
            channel("SSTV", 145.8, "None", "NFM"),
        ],
    },
    Satellite {
        name: "SO-50",
        inclination: 64.6,
        height: 650.0,
        weather: false,
        channels: &[channel("Repeater", 436.795, "145.850", "NFM")],
    },
    Satellite {
        name: "RS-44",
        inclination: 82.5,
        height: 1340.0,
        weather: false,
        channels: &[
            channel("Transponder", 435.64, "145.965", "USB"),
            channel("Beacon", 435.605, "None", "CW"),
        ],
    },
    Satellite {
        name: "AO-7",
        inclination: 101.5,
        height: 1450.0,
        weather: false,
        channels: &[
            channel("Transponder", 145.95, "432.150", "USB"),
            channel("Beacon", 145.9775, "None", "CW"),
        ],
    },
    Satellite {
        name: "FO-29",
        inclination: 98.5,
        height: 1050.0,
        weather: false,
        channels: &[
            channel("Transponder", 435.85, "145.950", "USB"),
            channel("Beacon", 435.795, "None", "CW"),
        ],
    },
    Satellite {
        name: "Meteor-M2 4",
        inclination: 98.8,
        height: 820.0,
        weather: true,
        channels: &[channel("Weather picture", 137.9, "None", "LRPT")],
    },
];

/// Satellite, minute, latitude and longitude of the point closest to the station, and whether it flies north.
const PASSES: [(usize, f64, f64, f64, bool); 15] = [
    (0, 2.4, 50.5, 16.0, true),
    (1, 24.0, 47.0, 3.0, true),
    (2, 41.0, 55.0, 24.0, false),
    (5, 63.0, 51.0, 12.0, true),
    (0, 95.0, 49.0, 2.0, true),
    (3, 118.0, 52.0, 9.0, false),
    (1, 131.0, 53.0, 18.0, true),
    (4, 149.0, 50.0, 30.0, false),
    (2, 166.0, 50.0, 10.0, false),
    (0, 188.0, 47.5, -4.0, false),
    (5, 214.0, 48.0, 33.0, true),
    (4, 243.0, 53.0, 6.0, true),
    (1, 266.0, 45.0, 22.0, false),
    (3, 301.0, 54.0, 16.0, true),
    (0, 331.0, 46.0, 20.0, false),
];

pub struct Pass {
    index: usize,
    pub satellite: usize,
    /// Seconds after the start of the program.
    pub rise: f64,
    pub set: f64,
    /// Highest elevation in degrees.
    pub highest: f64,
}

/// Where a satellite is, and how it is seen from the station. Degrees and km.
pub struct Place {
    pub latitude: f64,
    pub longitude: f64,
    pub elevation: f64,
    pub azimuth: f64,
    pub distance: f64,
}

impl Pass {
    pub fn satellite(&self) -> &'static Satellite {
        &SATELLITES[self.satellite]
    }

    /// Seconds for one orbit.
    pub fn period(&self) -> f64 {
        TAU / motion(self.satellite())
    }

    pub fn at(&self, seconds: f64) -> Place {
        place(self.index, seconds)
    }

    /// How fast the distance grows, in km/s.
    pub fn speed(&self, seconds: f64) -> f64 {
        (self.at(seconds + 1.0).distance - self.at(seconds - 1.0).distance) / 2.0
    }
}

/// Angle per second.
fn motion(satellite: &Satellite) -> f64 {
    (398_600.0 / (EARTH + satellite.height).powi(3)).sqrt()
}

fn place(index: usize, seconds: f64) -> Place {
    let (satellite, minute, lat, lon, north) = PASSES[index];
    let satellite = &SATELLITES[satellite];
    let radius = EARTH + satellite.height;
    let tilt = satellite.inclination.to_radians();
    let rising = (lat.to_radians().sin() / tilt.sin())
        .clamp(-1.0, 1.0)
        .asin();
    let middle = if north { rising } else { PI - rising };
    let along = |u: f64| (tilt.cos() * u.sin()).atan2(u.cos());
    let time = seconds - minute * 60.0;
    let u = middle + motion(satellite) * time;
    let latitude = (tilt.sin() * u.sin()).asin();
    // The earth turns below the orbit.
    let longitude = lon + (along(u) - along(middle)).to_degrees() - time * 0.004_178_1;
    let longitude = (longitude + 180.0).rem_euclid(360.0) - 180.0;

    let home = HOME.0.to_radians();
    let turn = (longitude - HOME.1).to_radians();
    let cos = home.sin() * latitude.sin() + home.cos() * latitude.cos() * turn.cos();
    let angle = cos.clamp(-1.0, 1.0).acos();
    Place {
        latitude: latitude.to_degrees(),
        longitude,
        elevation: (cos - EARTH / radius).atan2(angle.sin()).to_degrees(),
        azimuth: (turn.sin() * latitude.cos())
            .atan2(home.cos() * latitude.sin() - home.sin() * latitude.cos() * turn.cos())
            .to_degrees()
            .rem_euclid(360.0),
        distance: (EARTH * EARTH + radius * radius - 2.0 * EARTH * radius * cos).sqrt(),
    }
}

pub fn passes() -> &'static [Pass] {
    static READY: OnceLock<Vec<Pass>> = OnceLock::new();
    READY.get_or_init(|| {
        PASSES
            .iter()
            .enumerate()
            .map(|(index, p)| {
                let around = (-300..=300).map(|i| p.1 * 60.0 + i as f64 * 5.0);
                let seen: Vec<(f64, f64)> = around
                    .map(|t| (t, place(index, t).elevation))
                    .filter(|s| s.1 >= 0.0)
                    .collect();
                Pass {
                    index,
                    satellite: p.0,
                    rise: seen.first().map_or(0.0, |s| s.0),
                    set: seen.last().map_or(0.0, |s| s.0),
                    highest: seen.iter().fold(0.0, |m, s| m.max(s.1)),
                }
            })
            .collect()
    })
}

/// The pass of a satellite that is running or comes next.
pub fn next(satellite: usize, now: f64) -> &'static Pass {
    let all = passes();
    let mut own = all.iter().filter(|p| p.satellite == satellite);
    own.clone()
        .find(|p| p.set > now)
        .or_else(|| own.next())
        .unwrap_or(&all[0])
}

/// The way over the ground, cut where it leaves the map. One unit is one degree, 180° west and the north pole at 0, 0.
pub fn ground(pass: &Pass, from: f64, to: f64) -> Vec<Vec<(f32, f32)>> {
    let steps = ((to - from) / 40.0).max(0.0) as usize;
    cut((0..=steps).map(|i| {
        let p = pass.at(from + i as f64 * 40.0);
        spot(p.latitude, p.longitude)
    }))
}

pub fn spot(latitude: f64, longitude: f64) -> (f32, f32) {
    ((longitude + 180.0) as f32, (90.0 - latitude) as f32)
}

fn cut(points: impl Iterator<Item = (f32, f32)>) -> Vec<Vec<(f32, f32)>> {
    let mut parts: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
    let mut last = None;
    for p in points {
        if last.is_some_and(|x: f32| (p.0 - x).abs() > 180.0) {
            parts.push(Vec::new());
        }
        last = Some(p.0);
        parts.last_mut().expect("at least one part").push(p);
    }
    parts
}

/// The area from which the satellite can be heard.
pub fn footprint(at: &Place, height: f64) -> Vec<Vec<(f32, f32)>> {
    let radius = (EARTH / (EARTH + height)).acos();
    let center = at.latitude.to_radians();
    cut((0..=72).map(|i| {
        let way = (i as f64 * 5.0).to_radians();
        let latitude =
            (center.sin() * radius.cos() + center.cos() * radius.sin() * way.cos()).asin();
        let turn = (way.sin() * radius.sin() * center.cos())
            .atan2(radius.cos() - center.sin() * latitude.sin());
        let longitude = (at.longitude + turn.to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
        spot(latitude.to_degrees(), longitude)
    }))
}

/// The dark half of the earth at a time in seconds since 1970. This one is real, to about a degree.
pub fn night(time: f64) -> Vec<(f32, f32)> {
    let day = time / 86_400.0;
    // 1970 began ten days after the winter solstice.
    let tilt = -23.44 * (TAU * (day + 10.0) / 365.2425).cos();
    let sun = (0.5 - day.fract()) * 360.0;
    let edge = if tilt < 0.0 { 0.0 } else { 180.0 };
    let tilt = if tilt.abs() < 0.6 {
        0.6f64.copysign(tilt)
    } else {
        tilt
    }
    .to_radians();
    let mut points = vec![(0.0, edge)];
    points.extend((0..=90).map(|i| {
        let x = i as f64 * 4.0;
        let border = (-(x - 180.0 - sun).to_radians().cos() / tilt.tan())
            .atan()
            .to_degrees();
        (x as f32, (90.0 - border) as f32)
    }));
    points.push((360.0, edge));
    points
}

/// Position in a sky plot: the middle is straight up, the edge at `radius` is the horizon.
pub fn sky(at: &Place, radius: f64, center: f64) -> (f32, f32) {
    let r = radius * (90.0 - at.elevation.max(0.0)) / 90.0;
    let (sin, cos) = at.azimuth.to_radians().sin_cos();
    ((center + r * sin) as f32, (center - r * cos) as f32)
}

pub fn compass(azimuth: f64) -> &'static str {
    ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][(azimuth / 45.0).round() as usize % 8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_pass_runs_at_the_start_and_looks_like_the_design() {
        let first = &passes()[0];
        assert_eq!(first.satellite().name, "ISS");
        assert!(first.rise < 0.0 && first.set > 0.0);
        assert_eq!(first.highest.round(), 56.0);
        assert_eq!(first.set - first.rise, 640.0);
        assert!((first.period() / 60.0 - 92.8).abs() < 0.5);
        let top = first.at((first.rise + first.set) / 2.0);
        assert!((top.distance - 502.0).abs() < 3.0, "{}", top.distance);
        assert!(passes().iter().all(|p| p.highest > 10.0 && p.set > p.rise));
    }

    #[test]
    fn finds_the_next_pass_and_survives_the_last() {
        assert_eq!(next(0, 0.0).rise, passes()[0].rise);
        assert_eq!(next(0, 1000.0).rise, passes()[4].rise);
        assert_eq!(next(0, 1e9).rise, passes()[0].rise);
    }

    #[test]
    fn night_is_dark_at_midnight() {
        // Noon in Greenwich on 21 June 2026: light at the north pole, dark in the south.
        let summer = night(1_782_043_200.0);
        assert_eq!(summer[0].1, 180.0);
        // The border is furthest north at 180° and furthest south at 0°, where it is noon.
        assert!(
            summer[1].1 < 90.0 && summer[46].1 > 90.0,
            "{:?} {:?}",
            summer[1],
            summer[46]
        );
    }
}
