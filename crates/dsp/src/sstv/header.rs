// SPDX-License-Identifier: MPL-2.0

//! Finds the header of a picture: 300 ms of the leader tone and ten tones of 30 ms with the number of the mode.

use num_complex::Complex32;

use super::line::{RATE, frequency, power, slip};
use super::{LEADER, Mode, SYNC};

/// Samples of a tone, and of the leader before the first one.
const TONE: usize = (RATE * 0.03) as usize;
const LEAD: usize = (RATE * 0.28) as usize;
/// Distance between two places that are tried.
const HOP: usize = (RATE * 0.0025) as usize;
/// A better place may follow within this many samples.
const PATIENCE: usize = TONE / 2;

/// How far a sender or receiver may be off, in Hz.
pub const REACH: f64 = 200.0;

#[derive(Clone, Copy, Debug)]
pub struct Header {
    pub mode: Mode,
    /// Position after the last tone.
    pub end: usize,
    /// By how many Hz all tones are wrong.
    pub offset: f64,
    score: f32,
}

/// Goes once over the signal, whose positions count from its beginning.
#[derive(Default)]
pub struct Search {
    next: usize,
    best: Option<Header>,
}

impl Search {
    /// `signal` starts at position `first`.
    pub fn run(&mut self, signal: &[Complex32], first: usize) -> Option<Header> {
        self.next = self.next.max(first + LEAD + TONE / 2);
        let end = first + signal.len();
        while self.next + 10 * TONE + PATIENCE <= end {
            let at = self.next - first;
            self.next += HOP;
            if let Some(mut found) = read(signal, at)
                && self.best.is_none_or(|b| found.score > b.score)
            {
                found.end += first;
                self.best = Some(found);
            }
            if let Some(best) = self.best
                && self.next > best.end - 10 * TONE + PATIENCE
            {
                self.best = None;
                // Exactly where the tones change.
                let from = best.end - 10 * TONE - first;
                let exact = (from.saturating_sub(HOP)..=from + HOP)
                    .step_by(3)
                    .filter_map(|at| read(signal, at))
                    .max_by(|a, b| a.score.total_cmp(&b.score));
                return Some(exact.map_or(best, |h| Header {
                    end: h.end + first,
                    ..h
                }));
            }
        }
        None
    }
}

/// Reads the header whose first tone of 30 ms would start at `at`.
fn read(signal: &[Complex32], at: usize) -> Option<Header> {
    let leader = signal.get(at.checked_sub(LEAD + TONE / 4)?..at - TONE / 4)?;
    let energy: f32 = leader.iter().map(|x| x.norm_sqr()).sum();
    // Noise is not alike over five samples, so it does not pull the result to the middle of the filter.
    let alike = slip(leader, 5);
    if energy < 1e-12 || alike.norm() < 0.2 * energy {
        return None;
    }
    let coarse = frequency(alike, 5);
    if (coarse - LEADER).abs() > REACH + 30.0 {
        return None;
    }
    // Over a longer time it is more exact, but only known up to a multiple of 200 Hz.
    let lag = 60;
    let turn = RATE / lag as f64;
    let fine = frequency(slip(leader, lag), lag);
    let tone = fine + ((coarse - fine) / turn).round() * turn;
    let offset = tone - LEADER;
    if offset.abs() > REACH {
        return None;
    }

    let (mut score, mut code) = (0.0, 0u8);
    for number in 0..10 {
        let start = at + number * TONE;
        let part = signal.get(start..start + TONE)?;
        let strength = |tone: f64| power(part, tone + offset);
        let (mark, one, zero) = (strength(SYNC), strength(1100.0), strength(1300.0));
        let margin = if matches!(number, 0 | 9) {
            mark - one.max(zero)
        } else {
            if one > zero {
                code |= 1 << (number - 1);
            }
            one.max(zero) - one.min(zero).max(mark)
        };
        if margin < 0.05 {
            return None;
        }
        score += margin / 10.0;
    }
    // The eighth bit makes the number of ones even.
    if score < 0.2 || !code.count_ones().is_multiple_of(2) {
        return None;
    }
    Some(Header {
        mode: Mode::from_code(code & 0x7f)?,
        end: at + 10 * TONE,
        offset,
        score,
    })
}
