// SPDX-License-Identifier: MPL-2.0

//! Finds the sample rate that the network carries.

/// Part of the samples that has to arrive in a good second.
const GOOD: f32 = 0.93;
/// Seconds with missing samples, more than good ones, after which a lower sample rate is used.
const SHORT_SECONDS: u32 = 3;
/// Good seconds in a row after which a higher sample rate is tried.
const PATIENCE: u32 = 30;
/// The longest wait for the next try, a quarter of an hour.
const MOST_PATIENCE: u32 = 960;
/// A higher rate that lasts this many seconds was right. Else it takes twice as long until the next try.
const TRIAL: u32 = 60;

/// Goes down quickly when samples are missing and up again when the connection is good. Every try that fails doubles
/// the wait for the next one, so that a network that is always too slow is left alone.
pub(crate) struct Pace {
    short: u32,
    good: u32,
    patience: u32,
    /// Seconds since a higher rate was tried, until it has proved itself.
    trial: Option<u32>,
}

impl Pace {
    pub fn new() -> Self {
        Self {
            short: 0,
            good: 0,
            patience: PATIENCE,
            trial: None,
        }
    }

    /// Whether a higher rate is being tried. Then a slow connection is the fault of the rate.
    pub fn is_trying(&self) -> bool {
        self.trial.is_some()
    }

    /// Takes the part of the samples that arrived in the last second, the rate now and all possible ones, lowest first. Returns the rate to use from now on if it changes,
    /// but not above `highest`. While `hold` is set it does not go up, which would interrupt the reception.
    pub fn second(
        &mut self,
        delivery: f32,
        (rate, rates): (u32, &[u32]),
        highest: u32,
        hold: bool,
    ) -> Option<u32> {
        if let Some(seconds) = &mut self.trial {
            *seconds += 1;
            // The samples that were still on their way at the change count for neither rate.
            if *seconds == 1 {
                return None;
            }
            if *seconds > TRIAL {
                self.trial = None;
                self.patience = PATIENCE;
            }
        }
        if delivery < GOOD {
            self.short += 1;
            self.good = 0;
        } else {
            // One bad second can be made up for in the next one.
            self.short = self.short.saturating_sub(1);
            self.good += 1;
        }
        let enough = if self.trial.is_some() {
            2
        } else {
            SHORT_SECONDS
        };
        if self.short >= enough {
            let lower = *rates.iter().rfind(|r| **r < rate)?;
            if self.trial.take().is_some() {
                self.patience = (self.patience * 2).min(MOST_PATIENCE);
            }
            (self.short, self.good) = (0, 0);
            return Some(lower);
        }
        if self.good >= self.patience && self.trial.is_none() && !hold {
            let higher = *rates.iter().find(|r| **r > rate && **r <= highest)?;
            (self.short, self.good) = (0, 0);
            self.trial = Some(0);
            return Some(higher);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SAMPLE_RATES;

    /// Runs a network that carries this many samples a second. Returns the changes with their time and the last rate.
    fn run(
        pace: &mut Pace,
        rate: &mut u32,
        seconds: u32,
        carries: impl Fn(u32) -> f32,
    ) -> Vec<(u32, u32)> {
        let mut changes = Vec::new();
        for second in 0..seconds {
            let delivery = (carries(second) / *rate as f32).min(1.0);
            if let Some(new) = pace.second(delivery, (*rate, &SAMPLE_RATES), 2_400_000, false) {
                *rate = new;
                changes.push((second, new));
            }
        }
        changes
    }

    #[test]
    fn comes_back_after_a_disturbance() {
        let (mut pace, mut rate) = (Pace::new(), 2_400_000);
        let changes = run(
            &mut pace,
            &mut rate,
            300,
            |s| if s < 10 { 1e6 } else { 9e6 },
        );
        let rates: Vec<u32> = changes.iter().map(|c| c.1).collect();
        assert_eq!(rates, [1_920_000, 960_000, 1_920_000, 2_400_000]);
        assert!(changes[2].0 < 45, "{changes:?}");
        assert!(changes[3].0 < 140, "{changes:?}");
    }

    #[test]
    fn leaves_a_slow_network_alone() {
        let (mut pace, mut rate) = (Pace::new(), 2_400_000);
        // Enough for 1.92, but not for 2.4 MS/s, for two hours.
        let changes = run(&mut pace, &mut rate, 7_200, |_| 2e6);
        assert_eq!(rate, 1_920_000);
        let tries = changes.iter().filter(|c| c.1 == 2_400_000).count();
        assert!((3..=12).contains(&tries), "{changes:?}");
        let last = changes.iter().rev().filter(|c| c.1 == 2_400_000);
        let times: Vec<u32> = last.map(|c| c.0).collect();
        assert!(times[0] - times[1] > 900, "{times:?}");
        // Every try is over soon.
        for pair in changes[1..].as_chunks::<2>().0 {
            assert!(pair[1].0 - pair[0].0 <= 3, "{pair:?}");
        }
    }

    #[test]
    fn short_gaps_change_nothing() {
        let (mut pace, mut rate) = (Pace::new(), 2_400_000);
        let network = |s: u32| if s.is_multiple_of(3) { 1.5e6 } else { 9e6 };
        assert!(run(&mut pace, &mut rate, 600, network).is_empty());
    }

    #[test]
    fn keeps_to_the_highest_rate_and_waits_while_held() {
        let mut pace = Pace::new();
        assert!((0..200).all(|_| {
            pace.second(1.0, (1_920_000, &SAMPLE_RATES), 1_920_000, false)
                .is_none()
        }));
        assert!((0..200).all(|_| {
            pace.second(1.0, (960_000, &SAMPLE_RATES), 2_400_000, true)
                .is_none()
        }));
        assert_eq!(
            pace.second(1.0, (960_000, &SAMPLE_RATES), 2_400_000, false),
            Some(1_920_000)
        );
    }
}
