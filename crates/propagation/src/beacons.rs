// SPDX-License-Identifier: MPL-2.0

//! The beacons of the NCDXF and the IARU: 18 stations around the world that take turns on five frequencies.
//!
//! Each sends for ten seconds, first on 14.100 MHz and then on the next higher frequency, and starts again after three
//! minutes. It sends its callsign and four dashes: the callsign and the first dash with 100 W, then 10, 1 and 0.1 W.
//! Who hears more dashes has better conditions. Schedule: <https://www.ncdxf.org/beacon/beaconschedule.html>.

use perfect_sdr_orbit::Location;

use crate::Point;

/// How long each beacon sends, in seconds.
pub const TURN: f64 = 10.0;

pub struct Beacon {
    pub call: &'static str,
    pub place: &'static str,
    grid: &'static str,
    /// Whether it was on the air according to the schedule page in December 2026.
    pub active: bool,
}

impl Beacon {
    pub fn at(&self) -> Point {
        let place = Location::from_grid(self.grid).expect("the table has valid grid locators");
        (place.latitude, place.longitude)
    }
}

const fn beacon(
    call: &'static str,
    place: &'static str,
    grid: &'static str,
    active: bool,
) -> Beacon {
    Beacon {
        call,
        place,
        grid,
        active,
    }
}

/// In the order in which they send.
pub const BEACONS: [Beacon; 18] = [
    beacon("4U1UN", "New York", "FN30as", false),
    beacon("VE8AT", "Northern Canada", "CP38gh", false),
    beacon("W6WX", "California", "CM97bd", true),
    beacon("KH6RS", "Hawaii", "BL10ts", true),
    beacon("ZL6B", "New Zealand", "RE78tw", true),
    beacon("VK6RBP", "Western Australia", "OF87av", true),
    beacon("JA2IGY", "Japan", "PM84jk", true),
    beacon("RR9O", "Siberia", "NO14kx", true),
    beacon("VR2B", "Hong Kong", "OL72bg", false),
    beacon("4S7B", "Sri Lanka", "MJ96wv", true),
    beacon("ZS6DN", "South Africa", "KG44dc", true),
    beacon("5Z4B", "Kenya", "KI88ks", false),
    beacon("4X6TU", "Israel", "KM72jb", true),
    beacon("OH2B", "Finland", "KP20eh", true),
    beacon("CS3B", "Madeira", "IM12or", true),
    beacon("LU4AA", "Argentina", "GF05tj", true),
    beacon("OA4B", "Peru", "FH17mw", true),
    beacon("YV5B", "Venezuela", "FJ69cc", false),
];

/// Name of the band and frequency in Hz, in the order in which a beacon uses them.
pub const FREQUENCIES: [(&str, f64); 5] = [
    ("20 m", 14.100e6),
    ("17 m", 18.110e6),
    ("15 m", 21.150e6),
    ("12 m", 24.930e6),
    ("10 m", 28.200e6),
];

/// The beacon whose turn it is on one of the [`FREQUENCIES`].
pub fn sending(frequency: usize, time: f64) -> &'static Beacon {
    let turn = (time / TURN).floor() as i64;
    &BEACONS[(turn - frequency as i64).rem_euclid(BEACONS.len() as i64) as usize]
}

/// Seconds until the next beacon begins.
pub fn remaining(time: f64) -> f64 {
    TURN - time.rem_euclid(TURN)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds after a full hour, as on the schedule page.
    fn call(frequency: usize, minute: u32, second: u32) -> &'static str {
        const HOUR: f64 = 1_798_070_400.0;
        sending(frequency, HOUR + f64::from(minute * 60 + second)).call
    }

    #[test]
    fn follows_the_schedule() {
        assert_eq!(call(0, 0, 0), "4U1UN");
        assert_eq!(call(0, 0, 9), "4U1UN");
        assert_eq!(call(0, 0, 10), "VE8AT");
        assert_eq!(call(1, 0, 10), "4U1UN");
        assert_eq!(call(4, 0, 40), "4U1UN");
        assert_eq!(call(0, 2, 50), "YV5B");
        assert_eq!(call(4, 0, 0), "CS3B");
        assert_eq!(call(0, 3, 0), "4U1UN");
        assert_eq!(remaining(1_798_070_407.0), 3.0);
    }

    #[test]
    fn beacons_are_where_they_should_be() {
        let near = |call: &str, place: Point| {
            let beacon = BEACONS.iter().find(|b| b.call == call).unwrap();
            crate::distance(beacon.at(), place) < 60.0
        };
        assert!(near("4X6TU", (32.08, 34.78)));
        assert!(near("ZL6B", (-40.95, 175.66)));
        assert!(near("OA4B", (-12.05, -77.04)));
        assert!(BEACONS.iter().all(|b| b.at().0.abs() < 90.0));
    }
}
