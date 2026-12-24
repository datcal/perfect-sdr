// SPDX-License-Identifier: MPL-2.0

//! Follows the beacon of QO-100 and listens for its siren, in a thread of its own so that it does not disturb the
//! sound. It only runs while it is wanted.

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_dsp::Complex32;
use perfect_sdr_dsp::qo100::{Heard, Report, Watch};

use crate::lock;

/// Blocks of samples that may wait, about half a second.
const WAITING: usize = 64;

/// What the watch has to know about the reception.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Reception {
    pub sample_rate: u32,
    pub center: f64,
    /// Where the beacon would arrive without any drift, in Hz.
    pub beacon: f64,
    pub heard: Heard,
}

enum Order {
    Samples(Vec<Complex32>),
    Reception(Reception),
    Interrupt,
}

/// Runs until dropped.
pub(crate) struct Lookout {
    orders: SyncSender<Order>,
    last: Reception,
    settling: bool,
}

impl Lookout {
    pub fn start(reception: Reception, shared: Arc<Mutex<Option<Report>>>) -> Self {
        let (orders, inbox) = sync_channel(WAITING);
        *lock(&shared) = Some(Report::default());
        std::thread::Builder::new()
            .name("sdr-qo100".into())
            .spawn(move || {
                run(reception, &inbox, &shared);
                *lock(&shared) = None;
            })
            .expect("thread");
        Self {
            orders,
            last: reception,
            settling: false,
        }
    }

    pub fn set(&mut self, reception: Reception) {
        if self.last != reception {
            self.last = reception;
            let _ = self.orders.send(Order::Reception(reception));
        }
    }

    /// Samples of the whole band. While the radio settles on another frequency they mean nothing.
    pub fn give(&mut self, samples: &[Complex32], settling: bool) {
        if settling {
            if !self.settling {
                let _ = self.orders.send(Order::Interrupt);
            }
        } else {
            // A gap does no harm here, but waiting would do harm to the sound.
            let _ = self.orders.try_send(Order::Samples(samples.to_vec()));
        }
        self.settling = settling;
    }
}

fn run(mut now: Reception, inbox: &Receiver<Order>, shared: &Mutex<Option<Report>>) {
    let start = |r: &Reception| {
        let mut watch = Watch::new(r.sample_rate, r.center, r.beacon);
        watch.listen(Some(r.heard));
        watch
    };
    let mut watch = start(&now);
    for order in inbox {
        match order {
            Order::Samples(samples) => watch.process(&samples),
            Order::Interrupt => watch.interrupt(),
            Order::Reception(new) => {
                if (new.sample_rate, new.beacon) != (now.sample_rate, now.beacon) {
                    watch = start(&new);
                } else {
                    if new.center != now.center {
                        watch.set_center(new.center);
                    }
                    watch.listen(Some(new.heard));
                }
                now = new;
            }
        }
        *lock(shared) = Some(watch.report());
    }
}

/// Why sending is not allowed at the moment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refusal {
    /// The satellite has put its siren on our signal. Stays until somebody has turned down the power and says so.
    TooStrong,
    /// The siren is on another station here at the moment.
    SirenHere,
}

/// Decides whether a transmitter may send on QO-100. Whatever sends has to ask it all the time and to stop at once
/// when it refuses.
///
/// Sending never starts again by itself after the siren.
#[derive(Debug, Default)]
pub struct SendGuard {
    /// When we sent last.
    sent: Option<Instant>,
    too_strong: bool,
    siren: bool,
}

impl SendGuard {
    /// A siren this long after we stopped can still be meant for us: the way to the satellite and back takes a
    /// quarter of a second, and the siren has to be recognized.
    const ECHO: Duration = Duration::from_secs(4);

    /// Tells what is heard and whether we are sending. True means: stop now, the siren is on our signal.
    pub fn update(&mut self, now: Instant, sending: bool, siren: bool) -> bool {
        if sending {
            self.sent = Some(now);
        }
        // One that sounded before we started belongs to somebody else, but then we would not have been allowed to.
        let ours = self
            .sent
            .is_some_and(|sent| now.saturating_duration_since(sent) < Self::ECHO);
        let new = siren && !self.siren && ours && !self.too_strong;
        self.siren = siren;
        self.too_strong |= new || (siren && sending);
        self.too_strong && (new || sending)
    }

    pub fn refusal(&self) -> Option<Refusal> {
        match (self.too_strong, self.siren) {
            (true, _) => Some(Refusal::TooStrong),
            (false, true) => Some(Refusal::SirenHere),
            (false, false) => None,
        }
    }

    /// Somebody has turned down the power and wants to try again. Refused while the siren still sounds.
    pub fn release(&mut self) -> bool {
        if self.siren {
            return false;
        }
        (self.too_strong, self.sent) = (false, None);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_siren_stops_sending_until_somebody_allows_it_again() {
        let start = Instant::now();
        let at = |tenths: u64| start + Duration::from_millis(tenths * 100);
        let mut guard = SendGuard::default();
        assert!(!guard.update(at(0), true, false));
        assert_eq!(guard.refusal(), None);
        assert!(guard.update(at(10), true, true));
        // Whoever still sends is told again.
        assert!(guard.update(at(11), true, true));
        assert!(!guard.update(at(12), false, true));
        assert!(!guard.release(), "it still sounds");
        // It stays forbidden when the siren is over.
        assert!(!guard.update(at(900), false, false));
        assert_eq!(guard.refusal(), Some(Refusal::TooStrong));
        assert!(guard.update(at(901), true, false));
        assert!(!guard.update(at(902), false, false));
        assert!(guard.release());
        assert_eq!(guard.refusal(), None);
        assert!(!guard.update(at(903), true, false));
    }

    #[test]
    fn a_siren_just_after_a_short_call_is_ours_and_a_later_one_is_not() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut guard = SendGuard::default();
        guard.update(at(0), true, false);
        assert!(guard.update(at(2), false, true));
        assert_eq!(guard.refusal(), Some(Refusal::TooStrong));

        let mut guard = SendGuard::default();
        guard.update(at(0), true, false);
        guard.update(at(1), false, false);
        assert!(!guard.update(at(60), false, true));
        assert_eq!(guard.refusal(), Some(Refusal::SirenHere));
        guard.update(at(61), false, false);
        assert_eq!(guard.refusal(), None);
    }
}
