// SPDX-License-Identifier: MPL-2.0

//! Where satellites are, when they pass over a place, and how their signals shift.
//!
//! An [`Orbit`] comes from the orbital elements that are published for every satellite, as CSV (the keywords of a CCSDS
//! orbit mean elements message) or as a TLE. It is propagated with SGP4, the method these elements are made for, and is
//! good to a few km around its [`Orbit::epoch`], less with every day further away.
//!
//! Times are UTC in seconds since 1970, angles are in degrees and distances in km, unless a name says otherwise.
//! Refraction and the small motion of the poles are left out; both matter far less than the age of the elements.

mod elements;
mod passes;

pub use passes::{Pass, passes};

use sgp4::{Constants, MinutesSinceEpoch};

/// Speed of light in km/s.
pub const LIGHT_SPEED: f64 = 299_792.458;

/// Equatorial radius (km) and flattening of the earth, WGS 84.
const EQUATOR: f64 = 6378.137;
const FLATTENING: f64 = 1.0 / 298.257_223_563;
/// Turn of the earth in radians per second.
const TURN: f64 = 7.292_115_146_7e-5;

/// A place on the earth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Location {
    /// North is positive.
    pub latitude: f64,
    /// East is positive.
    pub longitude: f64,
    /// Above sea level, in m.
    pub height: f64,
}

impl Location {
    /// The middle of a Maidenhead grid locator of 4, 6 or 8 characters, such as JO40 or JO40ab, at sea level.
    pub fn from_grid(grid: &str) -> Option<Self> {
        let grid = grid.trim().to_ascii_uppercase();
        let grid = grid.as_bytes();
        if ![4, 6, 8].contains(&grid.len()) {
            return None;
        }
        let (mut longitude, mut latitude) = (-180.0, -90.0);
        // Width of the field above; every pair of characters divides it further.
        let mut width = 360.0;
        for (pair, (first, count)) in
            grid.chunks(2)
                .zip([(b'A', 18), (b'0', 10), (b'A', 24), (b'0', 10)])
        {
            width /= f64::from(count);
            let part = |c: u8| c.checked_sub(first).filter(|n| *n < count).map(f64::from);
            longitude += part(pair[0])? * width;
            latitude += part(pair[1])? * width / 2.0;
        }
        Some(Self {
            latitude: latitude + width / 4.0,
            longitude: longitude + width / 2.0,
            height: 0.0,
        })
    }

    /// The grid locator of six characters that this place is in, such as JO40ab.
    pub fn grid(&self) -> String {
        // In squares of the last pair, of which a degree has 12 to the east and 24 to the north.
        let east = (self.longitude + 180.0).rem_euclid(360.0) * 12.0;
        let north = (self.latitude + 90.0).clamp(0.0, 180.0) * 24.0;
        let (east, north) = ((east as u32).min(4319), (north as u32).min(4319));
        let letter = |first: u8, n: u32| char::from(first + n as u8);
        [
            letter(b'A', east / 240),
            letter(b'A', north / 240),
            letter(b'0', east / 24 % 10),
            letter(b'0', north / 24 % 10),
            letter(b'a', east % 24),
            letter(b'a', north % 24),
        ]
        .iter()
        .collect()
    }

    /// Position turning with the earth.
    fn position(&self) -> [f64; 3] {
        let (sin, cos) = self.latitude.to_radians().sin_cos();
        let height = self.height / 1000.0;
        let square = FLATTENING * (2.0 - FLATTENING);
        let radius = EQUATOR / (1.0 - square * sin * sin).sqrt();
        let (east, x) = self.longitude.to_radians().sin_cos();
        [
            (radius + height) * cos * x,
            (radius + height) * cos * east,
            (radius * (1.0 - square) + height) * sin,
        ]
    }
}

/// How a satellite is seen from a [`Location`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Clockwise from north, 0 to 360.
    pub azimuth: f64,
    /// Above the horizon; negative below it.
    pub elevation: f64,
    pub distance: f64,
    /// How fast the distance grows, in km/s.
    pub speed: f64,
}

impl View {
    /// How much higher than sent a signal of this frequency arrives, in the same unit. Negative while the satellite
    /// moves away.
    pub fn doppler(&self, frequency: f64) -> f64 {
        -self.speed / LIGHT_SPEED * frequency
    }
}

/// Where a satellite is at a moment.
#[derive(Clone, Copy, Debug)]
pub struct Position {
    /// The point below it.
    pub latitude: f64,
    pub longitude: f64,
    /// Above the ellipsoid of the earth.
    pub height: f64,
    /// Position and velocity turning with the earth, in km and km/s.
    position: [f64; 3],
    velocity: [f64; 3],
}

impl Position {
    fn new(position: [f64; 3], velocity: [f64; 3]) -> Self {
        let [x, y, z] = position;
        let across = x.hypot(y);
        let square = FLATTENING * (2.0 - FLATTENING);
        let mut latitude = z.atan2(across);
        let mut bulge = 0.0;
        // Converges to far below a metre.
        for _ in 0..5 {
            let sin = latitude.sin();
            bulge = EQUATOR / (1.0 - square * sin * sin).sqrt();
            latitude = (z + bulge * square * sin).atan2(across);
        }
        let (sin, cos) = latitude.sin_cos();
        // The second way also works above the poles.
        let height = if cos.abs() > 0.1 {
            across / cos - bulge
        } else {
            z / sin - bulge * (1.0 - square)
        };
        Self {
            latitude: latitude.to_degrees(),
            longitude: y.atan2(x).to_degrees(),
            height,
            position,
            velocity,
        }
    }

    pub fn seen_from(&self, place: &Location) -> View {
        let here = place.position();
        let way: [f64; 3] = std::array::from_fn(|i| self.position[i] - here[i]);
        let dot = |a: &[f64; 3], b: &[f64; 3]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let distance = dot(&way, &way).sqrt();
        let (lat_sin, lat_cos) = place.latitude.to_radians().sin_cos();
        let (lon_sin, lon_cos) = place.longitude.to_radians().sin_cos();
        let east = dot(&way, &[-lon_sin, lon_cos, 0.0]);
        let north = dot(&way, &[-lat_sin * lon_cos, -lat_sin * lon_sin, lat_cos]);
        let up = dot(&way, &[lat_cos * lon_cos, lat_cos * lon_sin, lat_sin]);
        View {
            azimuth: east.atan2(north).to_degrees().rem_euclid(360.0),
            elevation: (up / distance).clamp(-1.0, 1.0).asin().to_degrees(),
            distance,
            speed: dot(&way, &self.velocity) / distance,
        }
    }
}

/// The orbit of one satellite.
pub struct Orbit {
    /// Number in the catalog of the US Space Force (NORAD).
    pub number: u64,
    pub name: String,
    /// The moment the elements were made for.
    pub epoch: f64,
    /// Time for one turn in seconds.
    pub period: f64,
    /// Whether it stands still in the sky, more or less.
    pub stationary: bool,
    constants: Constants,
}

impl Orbit {
    /// Where the satellite is, or nothing if the elements give no answer for this moment, for example because it has
    /// come down.
    pub fn at(&self, time: f64) -> Option<Position> {
        let minutes = MinutesSinceEpoch((time - self.epoch) / 60.0);
        let state = self.constants.propagate(minutes).ok()?;
        // The elements do not turn with the earth, everything here does.
        let (sin, cos) = sidereal(time).sin_cos();
        let turn = |v: [f64; 3]| [cos * v[0] + sin * v[1], cos * v[1] - sin * v[0], v[2]];
        let position = turn(state.position);
        let mut velocity = turn(state.velocity);
        velocity[0] += TURN * position[1];
        velocity[1] -= TURN * position[0];
        position
            .iter()
            .chain(&velocity)
            .all(|n| n.is_finite())
            .then(|| Position::new(position, velocity))
    }
}

/// Greenwich mean sidereal time as an angle in radians (IAU 1982).
fn sidereal(time: f64) -> f64 {
    // Days since noon on 1 January 2000.
    let days = (time - 946_728_000.0) / 86_400.0;
    let centuries = days / 36_525.0;
    (280.460_618_37 + 360.985_647_366_29 * days + 0.000_387_933 * centuries * centuries)
        .rem_euclid(360.0)
        .to_radians()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_grid_locator_of_a_place() {
        for grid in ["JO40ab", "AA00aa", "RR99xx", "KN41mb", "FF46xk"] {
            assert_eq!(Location::from_grid(grid).unwrap().grid(), grid);
        }
        let edge = |latitude, longitude| Location {
            latitude,
            longitude,
            height: 0.0,
        };
        assert_eq!(edge(90.0, 180.0).grid(), "AR09ax");
        assert_eq!(edge(-90.0, -180.0).grid(), "AA00aa");
    }

    #[test]
    fn reads_grid_locators() {
        let place = |grid| Location::from_grid(grid).map(|l| (l.latitude, l.longitude));
        assert_eq!(place("JO40"), Some((50.5, 9.0)));
        assert_eq!(place(" fn31PR "), place("FN31pr"));
        // The station of the ARRL, W1AW, at 41.7148 north and 72.7272 west.
        let (latitude, longitude) = place("FN31PR").unwrap();
        assert!((latitude - 41.7148).abs() < 0.03 && (longitude + 72.7272).abs() < 0.05);
        let (latitude, longitude) = place("FN31PR21").unwrap();
        assert!((latitude - 41.7148).abs() < 0.01 && (longitude + 72.7272).abs() < 0.01);
        for wrong in [
            "", "JO", "J040", "ZZ99", "JO4", "Ö40", "JO40Z", "JO40ZZ", "JO40AB1",
        ] {
            assert_eq!(place(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn knows_the_shape_of_the_earth() {
        for (latitude, longitude, height) in [
            (0.0, 0.0, 0.0),
            (50.5, 9.0, 400e3),
            (-89.9, 100.0, 850e3),
            (90.0, 0.0, 1e3),
        ] {
            let place = Location {
                latitude,
                longitude,
                height,
            };
            let back = Position::new(place.position(), [0.0; 3]);
            assert!((back.latitude - latitude).abs() < 1e-7, "{back:?}");
            assert!((back.height - height / 1e3).abs() < 1e-4, "{back:?}");
        }
        // Straight up, and moving away with 3 km/s.
        let place = Location {
            latitude: 0.0,
            longitude: 0.0,
            height: 0.0,
        };
        let view = Position::new([EQUATOR + 500.0, 0.0, 0.0], [3.0, 0.0, 0.0]).seen_from(&place);
        assert_eq!(
            (view.elevation.round(), view.distance.round(), view.speed),
            (90.0, 500.0, 3.0)
        );
        assert!((view.doppler(145.8e6) + 1459.0).abs() < 1.0);
    }

    #[test]
    fn knows_the_sidereal_time() {
        // Meeus, Astronomical Algorithms, example 12.b: 10 April 1987, 19:21 UT, is 8h 34m 57.0896s.
        let expected = (8.0 + 34.0 / 60.0 + 57.0896 / 3600.0) * 15.0;
        assert!((sidereal(545_080_860.0).to_degrees() - expected).abs() < 1e-5);
    }
}
