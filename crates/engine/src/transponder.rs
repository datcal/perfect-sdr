// SPDX-License-Identifier: MPL-2.0

//! Follows the beacon of QO-100 and listens for its siren, in a thread of its own so that it does not disturb the
//! sound. It only runs while it is wanted.

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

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
