// SPDX-License-Identifier: MPL-2.0

use crate::{Location, Orbit};

/// The time between a satellite's rise above the horizon and its set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    pub rise: f64,
    pub set: f64,
    /// When it is highest, and how high that is in degrees.
    pub top: f64,
    pub highest: f64,
}

/// The passes over a place that end after `from` and begin before `to`, in their order. The first may be running.
/// A satellite that stands still in the sky has none.
pub fn passes(orbit: &Orbit, place: &Location, from: f64, to: f64) -> Vec<Pass> {
    let mut found: Vec<Pass> = Vec::new();
    if orbit.stationary {
        return found;
    }
    let elevation = |time: f64| {
        orbit
            .at(time)
            .map_or(-90.0, |p| p.seen_from(place).elevation)
    };
    // Fine enough that every pass has a highest point of its own between the samples.
    let step = (orbit.period / 90.0).min(120.0);
    let mut time = from - orbit.period;
    let mut around = [
        elevation(time - step),
        elevation(time),
        elevation(time + step),
    ];
    while time - step < to {
        if around[1] >= around[0] && around[1] > around[2] {
            let top = highest(elevation, time - step, time + step);
            let new = found.last().is_none_or(|p| p.set < top);
            if elevation(top) > 0.0 && new {
                let edge = |way: f64| {
                    let mut inside = top;
                    // Nothing stays up for longer than one turn, but a wrong orbit must not search forever.
                    while elevation(inside + way) > 0.0 && (inside - top).abs() < orbit.period {
                        inside += way;
                    }
                    let (mut up, mut down) = (inside, inside + way);
                    while (down - up).abs() > 0.05 {
                        let middle = (up + down) / 2.0;
                        *(if elevation(middle) > 0.0 {
                            &mut up
                        } else {
                            &mut down
                        }) = middle;
                    }
                    up
                };
                found.push(Pass {
                    rise: edge(-step),
                    set: edge(step),
                    top,
                    highest: elevation(top),
                });
            }
        }
        time += step;
        around = [around[1], around[2], elevation(time + step)];
    }
    found.retain(|p| p.set > from && p.rise < to);
    found
}

/// The moment of the highest value between two times with only one peak between them.
fn highest(elevation: impl Fn(f64) -> f64, mut from: f64, mut to: f64) -> f64 {
    while to - from > 0.05 {
        let third = (to - from) / 3.0;
        if elevation(from + third) < elevation(to - third) {
            from += third;
        } else {
            to -= third;
        }
    }
    (from + to) / 2.0
}
