// SPDX-License-Identifier: MPL-2.0

//! Which stations heard each other: reports of WSPR, a mode that many stations send and receive by themselves all day.
//!
//! The reports are read from <https://wspr.live>, already added up there by band and by the field of both stations. A
//! field is the large square of the first two letters of a grid locator, 20° wide and 10° high. Nothing in the
//! questions says where the user is; what matters for their field is picked out here.

use std::collections::HashMap;

use perfect_sdr_orbit::Location;

use crate::{Point, distance};

/// The large square of a grid locator, such as `JO`.
pub type Field = [u8; 2];

pub struct Band {
    pub name: &'static str,
    /// The database's name for it.
    number: i32,
}

pub const BANDS: [Band; 10] = [
    Band {
        name: "160 m",
        number: 1,
    },
    Band {
        name: "80 m",
        number: 3,
    },
    Band {
        name: "40 m",
        number: 7,
    },
    Band {
        name: "30 m",
        number: 10,
    },
    Band {
        name: "20 m",
        number: 14,
    },
    Band {
        name: "17 m",
        number: 18,
    },
    Band {
        name: "15 m",
        number: 21,
    },
    Band {
        name: "12 m",
        number: 24,
    },
    Band {
        name: "10 m",
        number: 28,
    },
    Band {
        name: "6 m",
        number: 50,
    },
];

/// The shortwave broadcast bands: name, edges in MHz, and the closest of the [`BANDS`], which behaves much the same.
pub const BROADCAST: [(&str, f64, f64, usize); 8] = [
    ("49 m", 5.9, 6.2, 2),
    ("41 m", 7.2, 7.45, 2),
    ("31 m", 9.4, 9.9, 3),
    ("25 m", 11.6, 12.1, 3),
    ("22 m", 13.57, 13.87, 4),
    ("19 m", 15.1, 15.83, 4),
    ("16 m", 17.48, 17.9, 5),
    ("13 m", 21.45, 21.85, 6),
];

/// Hours of history, without the present one.
pub const HOURS: usize = 23;

/// Fewer reports between two fields than this can be a mistake.
const CERTAIN: u32 = 2;
/// With fewer reports than this from the own field, those of its neighbors count too.
const ENOUGH: u32 = 30;
/// A way of this many km needs more than one hop.
pub const FAR: f64 = 3000.0;
/// On the bands from 20 m on, stations closer than this are heard directly and not through the ionosphere.
const DIRECT: f64 = 500.0;
/// The first of [`BANDS`] for which [`DIRECT`] counts; the ones below also come back down from high above.
const HIGH: usize = 4;

/// The question for the last hour, for [`Reports::read`].
pub fn question() -> String {
    format!(
        "SELECT band, substring(tx_loc, 1, 2) AS f, substring(rx_loc, 1, 2) AS t, count(), max(distance), \
         round(avg(tx_lat), 1), round(avg(tx_lon), 1), round(avg(rx_lat), 1), round(avg(rx_lon), 1) FROM wspr.rx \
         WHERE time > now() - INTERVAL 1 HOUR AND band IN ({}) GROUP BY band, f, t FORMAT TabSeparated",
        numbers()
    )
}

/// The question for the full hours before, for [`History::read`].
pub fn history_question() -> String {
    format!(
        "SELECT toUnixTimestamp(toStartOfHour(time)) AS h, band, \
         arrayJoin(arrayDistinct([substring(tx_loc, 1, 2), substring(rx_loc, 1, 2)])) AS f, count() FROM wspr.rx \
         WHERE time >= toStartOfHour(now()) - INTERVAL {HOURS} HOUR AND time < toStartOfHour(now()) AND band IN ({}) \
         GROUP BY h, band, f FORMAT TabSeparated",
        numbers()
    )
}

fn numbers() -> String {
    BANDS.map(|b| b.number.to_string()).join(", ")
}

fn field(text: &str) -> Option<Field> {
    let upper = text.to_ascii_uppercase();
    let field: Field = upper.as_bytes().try_into().ok()?;
    field
        .iter()
        .all(|c| (b'A'..=b'R').contains(c))
        .then_some(field)
}

pub fn field_of((latitude, longitude): Point) -> Field {
    let letter = |part: f64| b'A' + (part * 18.0).clamp(0.0, 17.0) as u8;
    [
        letter((longitude + 180.0) / 360.0),
        letter((latitude + 90.0) / 180.0),
    ]
}

fn are_neighbors(a: Field, b: Field) -> bool {
    let across = a[0].abs_diff(b[0]);
    // The map closes at 180°.
    (across <= 1 || across == 17) && a[1].abs_diff(b[1]) <= 1
}

fn band_index(text: &str) -> Option<usize> {
    let number: i32 = text.parse().ok()?;
    BANDS.iter().position(|b| b.number == number)
}

/// The reports from the stations of one field that were heard in another.
struct Link {
    band: usize,
    fields: [Field; 2],
    count: u32,
    farthest: f64,
    /// Where the stations of both fields are on average.
    places: [Point; 2],
}

/// All reports of an hour.
#[derive(Default)]
pub struct Reports(Vec<Link>);

/// Somewhere that was heard, or that heard the stations here.
#[derive(Clone, Debug)]
pub struct Heard {
    pub at: Point,
    pub count: u32,
    /// The longest way of a single report. Fields are large, so it can be much longer than the usual one.
    pub distance: f64,
    /// Whether the stations there are [`FAR`] from the user, and not only from the edge of their field.
    pub far: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Condition {
    Closed,
    Poor,
    Fair,
    Good,
    VeryGood,
}

impl Condition {
    pub fn label(self) -> &'static str {
        match self {
            Condition::Closed => "Closed",
            Condition::Poor => "Poor",
            Condition::Fair => "Fair",
            Condition::Good => "Good",
            Condition::VeryGood => "Very good",
        }
    }
}

/// One band as it is around the user.
#[derive(Clone, Debug)]
pub struct Opening {
    /// Reports to and from here, also over short ways.
    pub count: u32,
    /// Other fields with a connection, those with the most reports first.
    pub heard: Vec<Heard>,
}

impl Opening {
    /// The longest certain way in km.
    pub fn farthest(&self) -> Option<f64> {
        self.heard.iter().map(|h| h.distance).reduce(f64::max)
    }

    /// Our own estimate: how many fields are reached, where far ones count three times.
    pub fn condition(&self) -> Condition {
        let score: u32 = self.heard.iter().map(|h| if h.far { 3 } else { 1 }).sum();
        match score {
            0 => Condition::Closed,
            1..6 => Condition::Poor,
            6..20 => Condition::Fair,
            20..60 => Condition::Good,
            _ => Condition::VeryGood,
        }
    }
}

/// All bands as they are around one place.
pub struct Openings {
    pub field: Field,
    /// Whether the fields around count too, because the own one has few stations.
    pub wide: bool,
    /// In the order of [`BANDS`].
    pub bands: Vec<Opening>,
}

impl Openings {
    pub fn name(&self) -> String {
        let field = String::from_utf8_lossy(&self.field);
        match self.wide {
            true => format!("the fields around {field}"),
            false => format!("field {field}"),
        }
    }
}

impl Reports {
    /// Reads the answer to [`question`]. Lines that make no sense are left out.
    pub fn read(text: &str) -> Self {
        let link = |line: &str| {
            let mut cells = line.split('\t');
            let band = band_index(cells.next()?)?;
            let fields = [field(cells.next()?)?, field(cells.next()?)?];
            let count = cells.next()?.parse().ok()?;
            let mut number = || cells.next()?.parse::<f64>().ok().filter(|n| n.is_finite());
            Some(Link {
                band,
                fields,
                count,
                farthest: number()?,
                places: [(number()?, number()?), (number()?, number()?)],
            })
        };
        Self(text.lines().filter_map(link).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn around(&self, home: &Location) -> Openings {
        let home = (home.latitude, home.longitude);
        let own = field_of(home);
        let count: u32 = self
            .0
            .iter()
            .filter(|l| l.fields.contains(&own))
            .map(|l| l.count)
            .sum();
        let wide = count < ENOUGH;
        let here = |f: Field| f == own || (wide && are_neighbors(f, own));
        let bands = (0..BANDS.len())
            .map(|band| {
                let mut count = 0;
                let mut far: HashMap<Field, Heard> = HashMap::new();
                for link in self.0.iter().filter(|l| l.band == band) {
                    let other = match link.fields.map(here) {
                        [false, false] => continue,
                        [true, true] => None,
                        [true, false] => Some(1),
                        [false, true] => Some(0),
                    };
                    count += link.count;
                    let Some(other) = other else { continue };
                    let place = link.places[other];
                    let heard = far.entry(link.fields[other]).or_insert(Heard {
                        at: place,
                        count: 0,
                        distance: 0.0,
                        far: false,
                    });
                    // The place of the direction with more reports is as good as a mean of both.
                    if link.count > heard.count {
                        heard.at = place;
                    }
                    heard.count += link.count;
                    heard.distance = heard.distance.max(link.farthest);
                }
                let direct = if band >= HIGH { DIRECT } else { 0.0 };
                let mut heard: Vec<Heard> = far
                    .into_values()
                    .filter(|h| h.count >= CERTAIN && h.distance > direct)
                    .map(|h| Heard {
                        far: distance(home, h.at) > FAR,
                        ..h
                    })
                    .collect();
                heard.sort_by(|a, b| {
                    b.count
                        .cmp(&a.count)
                        .then(distance(home, a.at).total_cmp(&distance(home, b.at)))
                });
                Opening { count, heard }
            })
            .collect();
        Openings {
            field: own,
            wide,
            bands,
        }
    }
}

/// How many reports there were in the hours before.
#[derive(Default)]
pub struct History(HashMap<(Field, usize), HashMap<u64, u32>>);

impl History {
    /// Reads the answer to [`history_question`].
    pub fn read(text: &str) -> Self {
        let mut all: HashMap<(Field, usize), HashMap<u64, u32>> = HashMap::new();
        for line in text.lines() {
            let mut cells = line.split('\t');
            let mut entry = || {
                let hour = cells.next()?.parse::<u64>().ok()? / 3600;
                let band = band_index(cells.next()?)?;
                Some((
                    hour,
                    (field(cells.next()?)?, band),
                    cells.next()?.parse().ok()?,
                ))
            };
            if let Some((hour, key, count)) = entry() {
                all.entry(key).or_default().insert(hour, count);
            }
        }
        Self(all)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Reports in each of the [`HOURS`] full hours before this time, the oldest first. Hours that were not loaded yet
    /// are missing. With `wide`, a report between two of the fields counts twice, which does not matter for the shape.
    pub fn around(&self, openings: &Openings, band: usize, time: f64) -> Vec<Option<u32>> {
        let present = (time / 3600.0) as u64;
        let newest = self.0.values().flat_map(HashMap::keys).max().copied();
        let own = openings.field;
        let lines: Vec<_> = self
            .0
            .iter()
            .filter(|((f, b), _)| {
                *b == band && (*f == own || (openings.wide && are_neighbors(*f, own)))
            })
            .map(|(_, hours)| hours)
            .collect();
        (0..HOURS as u64)
            .map(|i| (present + i).checked_sub(HOURS as u64))
            .map(|hour| {
                let hour = hour.filter(|h| newest.is_some_and(|n| *h <= n))?;
                Some(lines.iter().filter_map(|l| l.get(&hour)).sum())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(grid: &str) -> Location {
        Location::from_grid(grid).unwrap()
    }

    #[test]
    fn finds_the_field() {
        for grid in ["JO40", "AA00", "RR99", "FN30"] {
            let place = home(grid);
            let field = field_of((place.latitude, place.longitude));
            assert_eq!(field, grid.as_bytes()[..2]);
        }
        assert!(are_neighbors(*b"AO", *b"RN"));
        assert!(!are_neighbors(*b"JO", *b"LO"));
    }

    /// 20 m is open from JO to the USA in both directions, once to Japan by mistake; 40 m only nearby.
    const HOUR: &str = "14\tJO\tFN\t40\t6600\t51.0\t9.0\t41.0\t-74.0\n\
        14\tFN\tJO\t70\t6900\t42.0\t-73.0\t50.0\t8.0\n\
        14\tJO\tPM\t1\t9300\t51.0\t9.0\t35.0\t137.0\n\
        14\tJO\tJO\t5\t400\t51.0\t9.0\t52.0\t10.0\n\
        7\tJN\tJO\t9\t800\t47.0\t9.0\t50.0\t8.0\n\
        7\tFN\tEM\t900\t1500\t42.0\t-73.0\t33.0\t-90.0\n\
        99\tJO\tJN\t9\t800\t47.0\t9.0\t50.0\t8.0\n\
        14\t??\tJN\t9\t800\t47.0\t9.0\t50.0\t8.0\nnonsense\n";

    #[test]
    fn picks_out_the_own_field() {
        let reports = Reports::read(HOUR);
        assert_eq!(reports.0.len(), 6);
        let openings = reports.around(&home("JO40"));
        assert!(!openings.wide);
        let twenty = &openings.bands[4];
        assert_eq!(twenty.count, 116);
        assert_eq!(twenty.heard.len(), 1, "one report to Japan is not certain");
        assert_eq!(twenty.heard[0].count, 110);
        assert_eq!(twenty.heard[0].at, (42.0, -73.0));
        assert_eq!(twenty.farthest(), Some(6900.0));
        assert_eq!(twenty.condition(), Condition::Poor);
        assert_eq!(openings.bands[2].count, 9);
        assert_eq!(openings.bands[0].condition(), Condition::Closed);
    }

    #[test]
    fn a_long_way_between_near_fields_is_not_far() {
        // Portugal and Germany: 2000 km, but one report came from the far edges of both fields.
        let text = "14\tJO\tIM\t50\t3400\t51.0\t9.0\t38.5\t-9.0\n";
        let openings = Reports::read(text).around(&home("JO40"));
        assert_eq!(openings.bands[4].farthest(), Some(3400.0));
        assert!(!openings.bands[4].heard[0].far);
        assert_eq!(openings.bands[4].condition(), Condition::Poor);
    }

    #[test]
    fn neighbors_do_not_open_a_high_band() {
        let line = |band: u32| format!("{band}\tJO\tJN\t40\t282\t50.0\t9.0\t49.0\t9.0\n");
        let text = [line(50), line(3)].concat();
        let openings = Reports::read(&text).around(&home("JO40"));
        assert_eq!(openings.bands[9].condition(), Condition::Closed);
        assert_eq!(openings.bands[9].count, 40);
        assert_eq!(openings.bands[1].condition(), Condition::Poor);
    }

    #[test]
    fn asks_the_neighbors_where_stations_are_rare() {
        let openings = Reports::read(HOUR).around(&home("KO02"));
        assert!(openings.wide);
        assert_eq!(openings.name(), "the fields around KO");
        // JN and JO both lie around KO, so 40 m has no way to somewhere else.
        assert_eq!(openings.bands[2].count, 9);
        assert!(openings.bands[2].heard.is_empty());
        assert_eq!(openings.bands[4].heard.len(), 1);
    }

    #[test]
    fn puts_the_hours_in_order() {
        let time = 1_798_070_400.0 + 600.0;
        let hour = (time / 3600.0) as u64;
        let line = |ago: u64, count: u32| format!("{}\t14\tJO\t{count}\n", (hour - ago) * 3600);
        let history = History::read(&[line(23, 7), line(1, 9)].concat());
        let openings = Reports::read(HOUR).around(&home("JO40"));
        let bars = history.around(&openings, 4, time);
        assert_eq!(bars.len(), HOURS);
        assert_eq!((bars[0], bars[1], bars[22]), (Some(7), Some(0), Some(9)));
        // Two hours later the last two hours are not known yet.
        let bars = history.around(&openings, 4, time + 7200.0);
        assert_eq!((bars[20], bars[21], bars[22]), (Some(9), None, None));
    }
}
