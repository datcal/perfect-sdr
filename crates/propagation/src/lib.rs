// SPDX-License-Identifier: MPL-2.0

//! How far shortwave reaches right now, for somebody who hears nothing and wonders whether it is the radio.
//!
//! [`beacons`] knows which of the worldwide beacons sends at a moment. [`reports`] reads which stations heard each other
//! in the last hour and says how open every band is. [`space`] reads what the sun and the magnetic field do. [`verdict`]
//! puts it into words.
//!
//! Times are UTC in seconds since 1970, angles are in degrees and distances in km.

pub mod beacons;
pub mod reports;
pub mod space;
mod verdict;

pub use verdict::{Verdict, verdict};

/// Mean radius of the earth.
const EARTH: f64 = 6371.0;

/// A point on the earth: latitude and longitude, north and east are positive.
pub type Point = (f64, f64);

fn vector((latitude, longitude): Point) -> [f64; 3] {
    let (z, across) = latitude.to_radians().sin_cos();
    let (y, x) = longitude.to_radians().sin_cos();
    [across * x, across * y, z]
}

/// Angle between two points, seen from the middle of the earth, in radians.
fn angle(a: Point, b: Point) -> f64 {
    let (a, b) = (vector(a), vector(b));
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let along: f64 = a.iter().zip(b).map(|(a, b)| a * b).sum();
    cross.iter().map(|c| c * c).sum::<f64>().sqrt().atan2(along)
}

pub fn distance(a: Point, b: Point) -> f64 {
    angle(a, b) * EARTH
}

/// Points on the shortest way over the ground, both ends included.
pub fn way(a: Point, b: Point) -> Vec<Point> {
    let whole = angle(a, b);
    // The same place, or exactly opposite, where every way is as short.
    if whole.sin().abs() < 1e-6 {
        return vec![a, b];
    }
    let (from, to) = (vector(a), vector(b));
    let steps = (whole.to_degrees() / 3.0).ceil() as usize;
    (0..=steps)
        .map(|i| {
            let part = i as f64 / steps as f64;
            let (f, t) = (((1.0 - part) * whole).sin(), (part * whole).sin());
            let [x, y, z] = [0, 1, 2].map(|i| f * from[i] + t * to[i]);
            (z.atan2(x.hypot(y)).to_degrees(), y.atan2(x).to_degrees())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_shortest_way() {
        let (frankfurt, tokyo) = ((50.03, 8.57), (35.76, 140.39));
        assert!((distance(frankfurt, tokyo) - 9350.0).abs() < 40.0);
        let way = way(frankfurt, tokyo);
        // Over the north of Siberia, not straight east.
        assert!(way.iter().any(|p| p.0 > 65.0), "{way:?}");
        assert!(distance(way[0], frankfurt) < 0.1);
        assert!(distance(way[way.len() - 1], tokyo) < 0.1);
    }

    #[test]
    fn does_not_fail_where_there_is_no_way() {
        assert_eq!(way((10.0, 20.0), (10.0, 20.0)).len(), 2);
        assert_eq!(way((0.0, 0.0), (0.0, 180.0)).len(), 2);
    }
}
