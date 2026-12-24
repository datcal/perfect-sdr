// SPDX-License-Identifier: MPL-2.0

//! Compares with values from Skyfield 1.55 (https://rhodesmill.org/skyfield/), a program that shares no code with this
//! one: its SGP4 is the one by David Vallado in C++, and the way from there to azimuth and passes is its own.
//! The orbits are real ones of December 2026. Two days from 2026-12-24 00:00 UTC, seen from three places.

use perfect_sdr_orbit::{Location, Orbit, passes};

const START: f64 = 1_798_070_400.0;
const PLACES: [Location; 3] = [
    place(50.5, 9.0, 0.0),
    place(-33.5, 151.0, 100.0),
    place(69.5, 19.0, 10.0),
];

const fn place(latitude: f64, longitude: f64, height: f64) -> Location {
    Location {
        latitude,
        longitude,
        height,
    }
}

fn orbits() -> Vec<Orbit> {
    let lines: Vec<&str> = include_str!("skyfield/orbits.tle").lines().collect();
    lines
        .chunks(3)
        .map(|l| Orbit::from_tle(l[0], l[1], l[2]).expect(l[0]))
        .collect()
}

/// Satellite, number of the place and the values of each line.
fn table(text: &str) -> Vec<(&str, usize, Vec<f64>)> {
    text.lines()
        .map(|line| {
            let mut cells = line.split(',');
            let (name, place) = (cells.next().unwrap(), cells.next().unwrap());
            (
                name,
                place.parse().unwrap(),
                cells.map(|c| c.parse().unwrap()).collect(),
            )
        })
        .collect()
}

#[test]
fn positions_agree() {
    let orbits = orbits();
    let lines = table(include_str!("skyfield/positions.csv"));
    assert_eq!(lines.len(), 84);
    for (name, place, v) in lines {
        let orbit = orbits.iter().find(|o| o.name == name).unwrap();
        let at = orbit.at(v[0]).unwrap();
        let view = at.seen_from(&PLACES[place]);
        let turned = |a: f64, b: f64| ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs();
        // Skyfield also knows the motion of the poles and the exact turn of the earth, which moves things by some
        // hundred metres.
        let sideways = turned(view.azimuth, v[4]) * v[5].to_radians().cos();
        assert!(
            (at.latitude - v[1]).abs() < 0.01 && turned(at.longitude, v[2]) < 0.01,
            "{name} {at:?} {v:?}"
        );
        assert!((at.height - v[3]).abs() < 0.1, "{name} {at:?} {v:?}");
        assert!(
            sideways < 0.03 && (view.elevation - v[5]).abs() < 0.03,
            "{name} {view:?} {v:?}"
        );
        // 0.001 km/s are 1.5 Hz on 70 cm.
        assert!(
            (view.distance - v[6]).abs() < 0.5 && (view.speed - v[7]).abs() < 0.001,
            "{name} {view:?} {v:?}"
        );
    }
}

#[test]
fn passes_agree() {
    let expected = table(include_str!("skyfield/passes.csv"));
    assert_eq!(expected.len(), 302);
    for orbit in orbits() {
        for (i, place) in PLACES.iter().enumerate() {
            let end = START + 2.0 * 86_400.0;
            let all = passes(&orbit, place, START, end);
            // Those cut off at the edges of the two days are not in the list of Skyfield.
            let whole: Vec<_> = all
                .iter()
                .filter(|p| p.rise > START && p.set < end)
                .collect();
            let theirs: Vec<_> = expected
                .iter()
                .filter(|e| e.0 == orbit.name && e.1 == i)
                .collect();
            assert_eq!(whole.len(), theirs.len(), "{} from place {i}", orbit.name);
            for (ours, (.., v)) in whole.into_iter().zip(theirs) {
                assert!(
                    (ours.rise - v[0]).abs() < 2.0 && (ours.set - v[2]).abs() < 2.0,
                    "{ours:?} {v:?}"
                );
                assert!(
                    (ours.top - v[1]).abs() < 2.0 && (ours.highest - v[3]).abs() < 0.03,
                    "{ours:?} {v:?}"
                );
            }
        }
    }
}

#[test]
fn a_running_pass_comes_first_and_a_standing_satellite_has_none() {
    let orbits = orbits();
    let find = |name| orbits.iter().find(|o| o.name == name).unwrap();
    let iss = passes(find("ISS"), &PLACES[0], START, START + 86_400.0);
    let running = passes(find("ISS"), &PLACES[0], iss[1].top, START + 86_400.0);
    assert!(
        (running[0].rise - iss[1].rise).abs() < 0.2 && (running[0].set - iss[1].set).abs() < 0.2
    );
    assert_eq!(running.len(), iss.len() - 1);

    let qo_100 = find("QO-100");
    assert!(qo_100.stationary && passes(qo_100, &PLACES[0], START, START + 1e6).is_empty());
    let view = qo_100.at(START).unwrap().seen_from(&PLACES[0]);
    // A dish at 9 degrees east and 50.5 degrees north looks a little east of south.
    assert!(
        (157.0..161.0).contains(&view.azimuth) && (30.0..32.0).contains(&view.elevation),
        "{view:?}"
    );
    assert!(view.doppler(10_489.75e6).abs() < 500.0);
}
