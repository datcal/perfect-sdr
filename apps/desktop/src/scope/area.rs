// SPDX-License-Identifier: MPL-2.0

//! A marked part of the spectrum or the waterfall, and what is measured in it.

use std::time::Duration;

use gpui::{Bounds, Pixels, Point, point, px, size};

use super::{GUTTER, SCALE, Scope};

/// What somebody has marked. In the waterfall it stays on the signal and moves down with it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    /// In Hz.
    pub low: f64,
    pub high: f64,
    /// First and last row, counted from the start. `None` if the mark is in the spectrum.
    pub rows: Option<(u64, u64)>,
    /// Lowest and highest level, if the mark is in the spectrum and has a height.
    pub levels: Option<(f32, f32)>,
}

/// A place in the spectrum, with its level, or in the waterfall, with its row.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub hz: f64,
    pub row: Option<u64>,
    pub level: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Measures {
    /// The strongest value and where it is, in Hz.
    pub peak: f32,
    pub peak_at: f64,
    pub noise: f32,
    /// Width in Hz that holds 99 % of the power above the noise, and its middle. `None` without a signal.
    pub signal: Option<(f64, f64)>,
}

impl Area {
    /// Between two places, whichever is the first.
    pub fn between(a: Spot, b: Spot) -> Self {
        let rows = a.row.zip(b.row).map(|(a, b)| (a.min(b), a.max(b)));
        let levels = a.level.zip(b.level).map(|(a, b)| (a.min(b), a.max(b)));
        Self {
            low: a.hz.min(b.hz),
            high: a.hz.max(b.hz),
            rows,
            levels,
        }
    }

    pub fn middle(&self) -> f64 {
        (self.low + self.high) / 2.0
    }

    pub fn width(&self) -> f64 {
        self.high - self.low
    }
}

impl Scope {
    fn width_of_plot(&self) -> f32 {
        f32::from(self.bounds.size.width) - GUTTER - self.levels
    }

    /// Height of the spectrum, and where the waterfall begins.
    fn heights(&self) -> (f32, f32) {
        let spectrum = (f32::from(self.bounds.size.height) * self.part).round();
        (spectrum, spectrum + SCALE)
    }

    /// Where a position is. With `like`, the part of the display it is in stays the same however far the mouse goes.
    pub fn spot(
        &self,
        position: Point<Pixels>,
        view: (f64, f64),
        like: Option<Spot>,
    ) -> Option<Spot> {
        let (width, height) = (self.width_of_plot(), f32::from(self.bounds.size.height));
        let x = f32::from(position.x - self.bounds.origin.x) - GUTTER;
        let y = f32::from(position.y - self.bounds.origin.y);
        let (spectrum, below) = self.heights();
        let within = (0.0..=width).contains(&x) && (0.0..=height).contains(&y);
        if width < 1.0 || self.count == 0 || (like.is_none() && !within) {
            return None;
        }
        let hz = match like {
            // Far away things are narrower in the 3D view.
            None => self.frequency_at(position, view.0, view.1)?.0,
            Some(_) => view.0 + ((x / width).clamp(0.0, 1.0) as f64 - 0.5) * view.1,
        };
        let above = like.map_or(y < spectrum, |l| l.row.is_none());
        let (highest, range) = self.shown_levels;
        let oldest = self.count - self.rows.len() as u64;
        let down = (y.clamp(below, height.max(below)) - below) as u64;
        let row = (self.head() - 1).saturating_sub(down).max(oldest);
        Some(Spot {
            hz,
            row: (!above && !self.relief).then_some(row),
            level: above.then(|| highest - y.clamp(0.0, spectrum) / spectrum.max(1.0) * range),
        })
    }

    /// Where the mark is on the screen, as far as it can be seen: its box, and the same frequencies in the other part.
    pub fn place_of(
        &self,
        area: &Area,
        view: (f64, f64),
    ) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        let width = self.width_of_plot();
        let x_of = |hz: f64| (((hz - view.0) / view.1 + 0.5) as f32 * width).clamp(0.0, width);
        let (from, to) = (x_of(area.low), x_of(area.high));
        let seen = area.high > view.0 - view.1 / 2.0 && area.low < view.0 + view.1 / 2.0;
        let height = f32::from(self.bounds.size.height);
        let (spectrum, below) = self.heights();
        if !seen || width < 40.0 || height < 60.0 {
            return None;
        }
        let place = |top: f32, bottom: f32| Bounds {
            origin: self.bounds.origin + point(px(GUTTER + from.round()), px(top.round())),
            size: size(
                px((to - from).round().max(1.0)),
                px((bottom - top).round().max(0.0)),
            ),
        };
        let (upper, lower) = (place(0.0, spectrum), place(below, height));
        let Some((first, last)) = area.rows.filter(|_| !self.relief) else {
            let (highest, range) = self.shown_levels;
            let y_of = |level: f32| ((highest - level) / range * spectrum).clamp(0.0, spectrum);
            let marked = area.levels.map(|l| place(y_of(l.1), y_of(l.0)));
            return Some((marked.unwrap_or(upper), lower));
        };
        // Newer than what is shown of the past.
        if first >= self.head() {
            return None;
        }
        let y_of = |row: u64| (below + self.head().saturating_sub(row) as f32).min(height);
        Some((place(y_of(last + 1), y_of(first)), upper))
    }

    /// How long the marked rows took to receive.
    pub fn duration(&self, area: &Area) -> Option<Duration> {
        let (first, last) = area.rows?;
        Some(self.row_time * (last - first + 1) as u32)
    }

    /// The rows between two moments, in seconds before now.
    pub fn rows_between(&self, earlier: f32, later: f32) -> Option<(u64, u64)> {
        let newest = self.count.checked_sub(1)?;
        let oldest = self.count - self.rows.len() as u64;
        let row = |seconds: f32| {
            newest.saturating_sub((seconds.max(0.0) / self.row_time.as_secs_f32()) as u64)
        };
        let (first, last) = (row(earlier).max(oldest), row(later));
        (first <= last).then_some((first, last))
    }

    /// Mean of the marked rows as power, or the curve that is shown, and the band it belongs to.
    fn powers(&self, rows: Option<(u64, u64)>) -> Option<(Vec<f32>, (f64, f64))> {
        let power = |level: &f32| 10f32.powf(level / 10.0);
        let Some((first, last)) = rows else {
            let (curve, band) = self.curve();
            let curve: Vec<f32> = curve.iter().map(power).collect();
            return (!curve.is_empty()).then_some((curve, band));
        };
        let oldest = self.count - self.rows.len() as u64;
        if last < oldest {
            return None;
        }
        let from = (first.max(oldest) - oldest) as usize;
        let to = ((last - oldest) as usize).min(self.rows.len().checked_sub(1)?);
        // The radio may have been tuned in between; then only what is like the newest row counts.
        let newest = &self.rows[to];
        let band = (newest.center, newest.rate);
        let mut sums = vec![0.0; newest.levels.len()];
        let mut count = 0.0;
        for row in self.rows.range(from.min(to)..=to) {
            if (row.center, row.rate, row.levels.len()) == (band.0, band.1, sums.len()) {
                sums.iter_mut()
                    .zip(&row.levels)
                    .for_each(|(s, l)| *s += power(l));
                count += 1.0;
            }
        }
        sums.iter_mut().for_each(|s| *s /= count);
        Some((sums, band))
    }

    pub fn measure(&self, area: &Area) -> Option<Measures> {
        let (powers, (center, rate)) = self.powers(area.rows)?;
        let bin = rate / powers.len() as f64;
        let hz = |i: usize| center - rate / 2.0 + i as f64 * bin;
        let place = |hz: f64| ((hz - center + rate / 2.0) / bin).round();
        let (from, to) = (place(area.low), place(area.high));
        if to < 0.0 || from >= powers.len() as f64 {
            return None;
        }
        let from = from.max(0.0) as usize;
        let to = (to as usize).min(powers.len() - 1);
        let level = |power: f32| 10.0 * power.max(1e-15).log10();
        let marked = &powers[from..=to];
        let top = (0..marked.len()).max_by(|a, b| marked[*a].total_cmp(&marked[*b]))?;

        let mut sorted: Vec<f32> = powers.iter().step_by(4).copied().collect();
        sorted.sort_by(f32::total_cmp);
        let noise = sorted[sorted.len() * 3 / 10];
        let above = |p: &f32| if *p > noise * 2.0 { p - noise } else { 0.0 };
        let total: f32 = marked.iter().map(above).sum();
        let signal = (marked[top] > noise * 4.0).then(|| {
            let (mut seen, mut first, mut last) = (0.0, None, 0);
            for (i, p) in marked.iter().enumerate() {
                seen += above(p);
                if seen > total * 0.005 {
                    first.get_or_insert(i);
                }
                if seen <= total * 0.995 {
                    last = i + 1;
                }
            }
            let first = first.unwrap_or(top).min(top);
            let last = last.clamp(top, marked.len() - 1);
            let (low, high) = (hz(from + first), hz(from + last));
            (high - low + bin, (low + high) / 2.0)
        });
        Some(Measures {
            peak: level(marked[top]),
            peak_at: hz(from + top),
            noise: level(noise),
            signal,
        })
    }

    /// The edges of the signal at a frequency or right beside it, with some room, from the last seconds.
    pub fn signal_at(&self, frequency: f64, near: f64) -> Option<(f64, f64)> {
        let (powers, (center, rate)) = self.powers(self.rows_between(4.0, 0.0))?;
        let bin = rate / powers.len() as f64;
        let place = |hz: f64| (((hz - center) / rate + 0.5) * powers.len() as f64).round() as i64;
        let last = powers.len() as i64 - 1;
        if !(0..=last).contains(&place(frequency)) {
            return None;
        }
        let mut sorted: Vec<f32> = powers.iter().step_by(4).copied().collect();
        sorted.sort_by(f32::total_cmp);
        let noise = sorted[sorted.len() * 3 / 10];
        let (from, to) = (
            place(frequency - near).max(0),
            place(frequency + near).min(last),
        );
        let at = |i: i64| powers[i.clamp(0, last) as usize];
        let top = (from..=to).max_by(|a, b| at(*a).total_cmp(&at(*b)))?;
        if at(top) < noise * 4.0 {
            return None;
        }
        // Up to where it is much weaker, or lost in the noise. Short gaps belong to it.
        let least = (at(top) * 0.002).max(noise * 2.0);
        let gap = ((2_500.0 / bin) as i64).max(2);
        let edge = |step: i64| {
            let (mut edge, mut i) = (top, top);
            while (0..=last).contains(&i) && (i - edge).abs() <= gap {
                if at(i) > least {
                    edge = i;
                }
                i += step;
            }
            center + (edge as f64 / powers.len() as f64 - 0.5) * rate
        };
        let (low, high) = (edge(-1), edge(1));
        let room = ((high - low) * 0.12).max(1_200.0);
        let (lowest, highest) = (center - rate / 2.0, center + rate / 2.0);
        Some(((low - room).max(lowest), (high + room).min(highest)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use perfect_sdr_engine::SpectrumFrame;

    /// Noise at -80 dB, and a signal of 20 kHz at -40 dB around 100.1 MHz in every row from `on` to `off`.
    fn scope(rows: u64, on: u64, off: u64) -> Scope {
        let mut scope = Scope::new();
        for n in 0..rows {
            let mut levels = vec![-80.0; 960];
            if (on..off).contains(&n) {
                levels[570..590].fill(-40.0);
            }
            scope.push_row(SpectrumFrame {
                center: 100e6,
                sample_rate: 960_000,
                levels,
            });
        }
        scope.bounds = Bounds {
            origin: point(px(10.0), px(20.0)),
            size: size(px(960.0 + GUTTER), px(500.0)),
        };
        scope.part = 0.4;
        scope.shown_levels = (0.0, 100.0);
        scope
    }

    const VIEW: (f64, f64) = (100e6, 960e3);

    #[test]
    fn measures_a_marked_signal() {
        let scope = scope(100, 20, 60);
        let area = Area {
            low: 100.05e6,
            high: 100.15e6,
            rows: Some((20, 59)),
            levels: None,
        };
        let found = scope.measure(&area).unwrap();
        assert!(
            (found.peak + 40.0).abs() < 0.1 && (found.noise + 80.0).abs() < 0.1,
            "{found:?}"
        );
        let (width, middle) = found.signal.unwrap();
        assert!((width - 20e3).abs() < 1.1e3, "{found:?}");
        assert!((middle - 100.0995e6).abs() < 1e3, "{found:?}");
        assert_eq!(scope.duration(&area), Some(scope.row_time() * 40));
        // Before and beside it is nothing.
        let before = Area {
            rows: Some((0, 10)),
            ..area
        };
        assert_eq!(scope.measure(&before).unwrap().signal, None);
        let beside = Area {
            low: 99.7e6,
            high: 99.8e6,
            ..area
        };
        assert_eq!(scope.measure(&beside).unwrap().signal, None);
        let outside = Area {
            low: 110e6,
            high: 111e6,
            ..area
        };
        assert_eq!(scope.measure(&outside), None);
    }

    #[test]
    fn a_mark_stays_on_its_signal() {
        let mut scope = scope(100, 0, 0);
        // The spectrum is 200 high, the scale 20: ten rows below the newest one.
        let at = |x: f32, y: f32| point(px(10.0 + GUTTER + x), px(20.0 + y));
        let from = scope.spot(at(480.0, 230.0), VIEW, None).unwrap();
        assert_eq!((from.hz, from.row, from.level), (100e6, Some(89), None));
        let to = scope.spot(at(580.0, 250.0), VIEW, Some(from)).unwrap();
        let area = Area::between(from, to);
        assert_eq!((area.low, area.rows), (100e6, Some((69, 89))));
        assert!((area.width() - 100e3).abs() < 1.0);
        let top = |scope: &Scope| f32::from(scope.place_of(&area, VIEW).unwrap().0.origin.y);
        let before = top(&scope);
        assert_eq!(before, 20.0 + 230.0);
        for _ in 0..5 {
            let row = scope.rows.back().unwrap();
            let frame = SpectrumFrame {
                center: row.center,
                sample_rate: 960_000,
                levels: row.levels.clone(),
            };
            scope.push_row(frame);
        }
        assert_eq!(top(&scope), before + 5.0);
        // The same in the past, and a mark that is newer than what is shown is not seen.
        let measured = scope.measure(&area);
        let past = scope.rows[94].time;
        scope.show_past(Some(past));
        let hidden = (scope.count - scope.head()) as f32;
        assert_eq!(top(&scope), before + 5.0 - hidden);
        let there = scope.spot(at(480.0, 230.0), VIEW, None).unwrap();
        assert_eq!(there.row, Some(scope.head() - 11));
        assert_eq!(scope.measure(&area), measured);
        let oldest = scope.rows[20].time;
        scope.show_past(Some(oldest));
        assert_eq!(scope.place_of(&area, VIEW), None);
        scope.show_past(None);
        // In the spectrum it has levels, also when the mouse leaves it.
        let from = scope.spot(at(100.0, 50.0), VIEW, None).unwrap();
        let to = scope.spot(at(200.0, 400.0), VIEW, Some(from)).unwrap();
        assert_eq!(Area::between(from, to).levels, Some((-100.0, -25.0)));
        assert_eq!(scope.spot(at(-5.0, 50.0), VIEW, None), None);
    }

    #[test]
    fn finds_the_edges_of_a_signal() {
        let scope = scope(100, 80, 95);
        let (low, high) = scope.signal_at(100.095e6, 1e3).unwrap();
        assert!((100.08e6..100.09e6).contains(&low), "{low}");
        assert!((100.109e6..100.115e6).contains(&high), "{high}");
        assert_eq!(scope.signal_at(99.9e6, 1e3), None);
        assert_eq!(scope.signal_at(90e6, 1e3), None);
    }
}
