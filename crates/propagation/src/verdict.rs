// SPDX-License-Identifier: MPL-2.0

//! Whether it is worth listening now, in words.

use crate::Point;
use crate::reports::{BANDS, Condition, Openings};
use crate::space::Scales;

#[derive(Debug, PartialEq, Eq)]
pub struct Verdict {
    pub title: &'static str,
    pub text: String,
}

/// Roughly the part of the world a place belongs to.
fn region((latitude, longitude): Point) -> &'static str {
    let within = |south: f64, north: f64, west: f64, east: f64| {
        (south..north).contains(&latitude) && (west..east).contains(&longitude)
    };
    if latitude < -60.0 {
        "Antarctica"
    } else if within(-60.0, 30.0, -180.0, -125.0) {
        "Oceania"
    } else if within(-60.0, 13.0, -93.0, -30.0) && !within(8.0, 13.0, -93.0, -77.0) {
        "South America"
    } else if within(7.0, 90.0, -170.0, -50.0) || within(60.0, 90.0, -50.0, -26.0) {
        "North America"
    } else if within(36.0, 90.0, -32.0, 45.0) && !within(36.0, 41.0, 28.0, 45.0) {
        "Europe"
    } else if within(-60.0, 36.0, -26.0, 35.0) || within(-60.0, 12.0, 35.0, 60.0) {
        "Africa"
    } else if within(-60.0, -10.0, 100.0, 180.0)
        || within(-60.0, 7.0, -125.0, -93.0)
        || within(-10.0, 25.0, 130.0, 180.0)
    {
        "Oceania"
    } else {
        "Asia"
    }
}

fn list(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Puts the state of the bands and of space into words.
pub fn verdict(openings: &Openings, scales: Option<Scales>) -> Verdict {
    let conditions: Vec<Condition> = openings.bands.iter().map(|b| b.condition()).collect();
    let best = conditions
        .iter()
        .max()
        .copied()
        .unwrap_or(Condition::Closed);
    let title = match best {
        Condition::VeryGood => "Very good conditions",
        Condition::Good => "Good conditions",
        Condition::Fair => "Fair conditions",
        Condition::Poor => "Poor conditions",
        Condition::Closed => "Hardly any band is open",
    };
    // The best ones, at most three, in the order of their wavelength.
    let mut open: Vec<usize> = (0..conditions.len())
        .filter(|i| conditions[*i] == best)
        .collect();
    open.sort_by_key(|i| std::cmp::Reverse(openings.bands[*i].count));
    open.truncate(3);
    open.sort_unstable();
    let names: Vec<&str> = open.iter().map(|i| BANDS[*i].name).collect();

    let mut regions: Vec<(&str, u32)> = Vec::new();
    for heard in open.iter().flat_map(|i| &openings.bands[*i].heard) {
        if heard.far {
            let name = region(heard.at);
            match regions.iter_mut().find(|r| r.0 == name) {
                Some(r) => r.1 += heard.count,
                None => regions.push((name, heard.count)),
            }
        }
    }
    regions.sort_by_key(|r| std::cmp::Reverse(r.1));
    let regions: Vec<&str> = regions.iter().take(3).map(|r| r.0).collect();

    let verb = |one: &'static str, more: &'static str| if names.len() == 1 { one } else { more };
    let mut text = if best == Condition::Closed {
        "Nobody around you is heard far away at the moment. It is not your radio.".to_string()
    } else if regions.is_empty() {
        format!(
            "{} only {} nearby stations.",
            list(&names),
            verb("reaches", "reach")
        )
    } else {
        format!(
            "{} {} open to {}.",
            list(&names),
            verb("is", "are"),
            list(&regions)
        )
    };
    let Scales {
        blackout,
        radiation,
        storm,
    } = scales.unwrap_or_default();
    if blackout > 0 {
        text += " A flare on the sun weakens signals on the day side of the earth.";
    }
    if storm > 0 {
        text += " A magnetic storm weakens signals, most of all near the poles.";
    } else if radiation > 0 {
        text += " Particles from the sun disturb the ways over the poles.";
    }
    if best >= Condition::Good {
        text += " If you hear nothing there, check the antenna, the gain and noise in the house.";
    }
    Verdict { title, text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reports::{Heard, Opening};

    fn openings(band: usize, places: &[Point]) -> Openings {
        let mut bands = vec![
            Opening {
                count: 0,
                heard: Vec::new()
            };
            BANDS.len()
        ];
        let home = (50.0, 9.0);
        let heard = |at: &Point| Heard {
            at: *at,
            count: 5,
            distance: crate::distance(home, *at),
            far: crate::distance(home, *at) > crate::reports::FAR,
        };
        bands[band].heard = places.iter().map(heard).collect();
        Openings {
            field: *b"JO",
            wide: false,
            bands,
        }
    }

    #[test]
    fn knows_the_parts_of_the_world() {
        for (place, name) in [
            ((52.5, 13.4), "Europe"),
            ((41.0, 29.0), "Europe"),
            ((39.9, 32.9), "Asia"),
            ((38.7, -9.1), "Europe"),
            ((28.1, -15.4), "Africa"),
            ((-25.7, 28.2), "Africa"),
            ((32.1, 34.8), "Africa"),
            ((55.0, 82.9), "Asia"),
            ((35.7, 139.7), "Asia"),
            ((-31.9, 115.9), "Oceania"),
            ((20.8, -156.3), "Oceania"),
            ((-41.0, 175.6), "Oceania"),
            ((40.7, -74.0), "North America"),
            ((9.9, -84.0), "North America"),
            ((-34.6, -58.4), "South America"),
            ((10.5, -66.9), "South America"),
            ((-77.8, 166.7), "Antarctica"),
        ] {
            assert_eq!(region(place), name, "{place:?}");
        }
    }

    #[test]
    fn says_where_a_band_reaches() {
        let usa: Vec<Point> = (0..20).map(|i| (40.0, -75.0 - f64::from(i))).collect();
        let good = verdict(&openings(4, &usa), None);
        assert_eq!(good.title, "Very good conditions");
        assert!(
            good.text.starts_with("20 m is open to North America. If"),
            "{good:?}"
        );

        let near = verdict(&openings(2, &[(47.0, 9.0)]), None);
        assert_eq!(near.title, "Poor conditions");
        assert_eq!(near.text, "40 m only reaches nearby stations.");

        let storm = Scales {
            storm: 1,
            ..Default::default()
        };
        let closed = verdict(&openings(0, &[]), Some(storm));
        assert_eq!(closed.title, "Hardly any band is open");
        assert!(closed.text.contains("not your radio") && closed.text.contains("storm"));
    }
}
