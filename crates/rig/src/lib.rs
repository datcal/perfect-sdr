// SPDX-License-Identifier: MPL-2.0

//! Reads and sets the frequency and the mode of a transceiver beside the computer.
//!
//! There are two ways to it: [`rigctld`](Address::Rigctld), the server of Hamlib, which knows several hundred radios of
//! Icom, Kenwood, Yaesu and others, and the network port of newer [Icom](Address::Icom) radios. Hamlib stays a program
//! of its own that is only spoken to over TCP.
//!
//! This crate cannot make a radio transmit: [`Link`] has nothing for it, and the tests check every command that is sent.

mod icom;
mod rigctld;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub use icom::PORT as ICOM_PORT;
pub use rigctld::PORT as RIGCTLD_PORT;

/// Time between two looks at the radio.
const POLL: Duration = Duration::from_millis(200);
/// Time until a lost connection is tried again.
const PAUSE: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Lsb,
    Usb,
    Cw,
    Am,
    Fm,
    Wfm,
}

/// The mode a radio is in. Radios have more than a receiver needs, for example USB for data.
#[derive(Clone, PartialEq, Debug)]
pub struct RadioMode {
    /// As the radio or Hamlib calls it.
    pub name: String,
    /// With which mode a receiver hears the same, if there is one.
    pub like: Option<Mode>,
}

/// Where the transceiver is.
#[derive(Clone, PartialEq, Debug)]
pub enum Address {
    /// `host` or `host:port` of a rigctld.
    Rigctld(String),
    /// `host` or `host:port` of an Icom radio, and the user that is set up in its menu.
    Icom {
        host: String,
        user: String,
        password: String,
    },
}

#[derive(Clone, PartialEq, Debug, Default)]
pub enum Connection {
    #[default]
    Connecting,
    Connected,
    /// It failed for this reason and is tried again.
    Retrying(String),
    /// It makes no sense to try again before something is changed.
    Refused(String),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Status {
    pub connection: Connection,
    /// What the radio calls itself, if it does.
    pub name: Option<String>,
    /// In Hz.
    pub frequency: Option<f64>,
    pub mode: Option<RadioMode>,
    /// Strength of the signal in dB above S9.
    pub level: Option<f32>,
    /// False while something was asked for that the values above do not show yet.
    pub settled: bool,
}

/// Why something did not work.
#[derive(Clone, PartialEq, Debug)]
enum Error {
    /// The radio does not do this, but everything else goes on.
    Rejected,
    /// The connection is gone.
    Lost(String),
    /// Trying again will not help.
    Refused(String),
}

type Result<T> = std::result::Result<T, Error>;

fn lost(e: impl std::fmt::Display) -> Error {
    Error::Lost(e.to_string())
}

/// What the radio says about itself.
struct Reading {
    frequency: f64,
    mode: Option<RadioMode>,
    level: Option<f32>,
}

/// A connection to a radio. Dropping it says goodbye.
trait Link {
    fn name(&self) -> Option<String>;
    fn read(&mut self) -> Result<Reading>;
    fn set_frequency(&mut self, hz: f64) -> Result<()>;
    fn set_mode(&mut self, mode: Mode) -> Result<()>;
    /// Called often while there is nothing to do.
    fn idle(&mut self) -> Result<()>;
}

/// Tells a connection that nobody needs it any more.
#[derive(Clone, Default)]
struct Stop(Arc<AtomicBool>);

impl Stop {
    fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Ends whatever is waiting.
    fn check(&self) -> Result<()> {
        if self.is_set() {
            return Err(lost("stopped"));
        }
        Ok(())
    }
}

#[derive(Default)]
struct Shared {
    status: Status,
    frequency: Option<f64>,
    mode: Option<Mode>,
    rejected: Option<String>,
}

type State = Arc<(Mutex<Shared>, Condvar)>;

fn lock(state: &State) -> MutexGuard<'_, Shared> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A transceiver, connected in a thread of its own until this is dropped.
pub struct Rig {
    state: State,
    stop: Stop,
    ended: Receiver<()>,
}

impl Rig {
    pub fn connect(address: Address) -> Self {
        let (state, stop) = (State::default(), Stop::default());
        let (end, ended) = channel::<()>();
        let (shared, stopped) = (state.clone(), stop.clone());
        std::thread::spawn(move || {
            run(&address, &shared, &stopped);
            drop(end);
        });
        Self { state, stop, ended }
    }

    pub fn status(&self) -> Status {
        lock(&self.state).status.clone()
    }

    /// Asks for a frequency in Hz. Only the last of several quick changes reaches the radio.
    pub fn set_frequency(&self, hz: f64) {
        self.ask(|s| s.frequency = Some(hz.round()));
    }

    pub fn set_mode(&self, mode: Mode) {
        self.ask(|s| s.mode = Some(mode));
    }

    fn ask(&self, change: impl FnOnce(&mut Shared)) {
        let mut shared = lock(&self.state);
        // A radio that is not there would otherwise jump when it is switched on much later.
        if shared.status.connection == Connection::Connected {
            change(&mut shared);
            shared.status.settled = false;
            self.state.1.notify_all();
        }
    }

    /// What the radio did not want to do since the last call.
    pub fn take_rejected(&self) -> Option<String> {
        lock(&self.state).rejected.take()
    }

    /// Ends the connection and waits until the radio knows, but not long. An Icom keeps others out for a while if
    /// nobody told it.
    pub fn close(self) {
        self.stop.0.store(true, Ordering::Relaxed);
        self.state.1.notify_all();
        let _ = self.ended.recv_timeout(Duration::from_secs(1));
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stop.0.store(true, Ordering::Relaxed);
        self.state.1.notify_all();
    }
}

fn open(address: &Address, stop: &Stop) -> Result<Box<dyn Link>> {
    Ok(match address {
        Address::Rigctld(host) => Box::new(rigctld::Rigctld::connect(host)?),
        Address::Icom {
            host,
            user,
            password,
        } => Box::new(icom::Icom::connect(host, user, password, stop)?),
    })
}

/// Connects again and again until it is stopped or there is no point in it.
fn run(address: &Address, state: &State, stop: &Stop) {
    while !stop.is_set() {
        let error = match open(address, stop) {
            Ok(mut link) => serve(link.as_mut(), state, stop),
            Err(e) => e,
        };
        let mut shared = lock(state);
        (shared.frequency, shared.mode) = (None, None);
        let (connection, again) = match error {
            Error::Refused(reason) => (Connection::Refused(reason), false),
            Error::Lost(reason) => (Connection::Retrying(reason), true),
            Error::Rejected => (
                Connection::Retrying("the radio does not tell its frequency".into()),
                true,
            ),
        };
        shared.status = Status {
            connection,
            ..Default::default()
        };
        if !again {
            return;
        }
        let end = Instant::now() + PAUSE;
        while !stop.is_set() && Instant::now() < end {
            let wait = Duration::from_millis(100);
            shared = match state.1.wait_timeout(shared, wait) {
                Ok(woken) => woken.0,
                Err(e) => e.into_inner().0,
            };
        }
    }
}

/// Keeps the state up to date and does what is asked for, until something fails.
fn serve(link: &mut dyn Link, state: &State, stop: &Stop) -> Error {
    let mut next = Instant::now();
    loop {
        if stop.is_set() {
            return lost("stopped");
        }
        let (frequency, mode) = {
            let mut shared = lock(state);
            (shared.frequency.take(), shared.mode.take())
        };
        let asked = frequency.is_some() || mode.is_some();
        // The mode first: some radios shift the frequency when it changes.
        for (what, done) in [
            mode.map(|m| (format!("the mode {m:?}").to_uppercase(), link.set_mode(m))),
            frequency.map(|hz| (format!("{} MHz", hz / 1e6), link.set_frequency(hz))),
        ]
        .into_iter()
        .flatten()
        {
            match done {
                Ok(()) => {}
                Err(Error::Rejected) => {
                    let what = what.replace("THE MODE", "the mode");
                    let text = format!("The transceiver does not accept {what}");
                    lock(state).rejected = Some(text);
                }
                Err(e) => return e,
            }
        }
        if asked || Instant::now() >= next {
            let reading = match link.read() {
                Ok(reading) => reading,
                Err(e) => return e,
            };
            next = Instant::now() + POLL;
            let mut shared = lock(state);
            shared.status = Status {
                connection: Connection::Connected,
                name: link.name(),
                frequency: Some(reading.frequency),
                mode: reading.mode,
                level: reading.level,
                // Something may have been asked for in the meantime.
                settled: shared.frequency.is_none() && shared.mode.is_none(),
            };
        }
        if let Err(e) = link.idle() {
            return e;
        }
        let shared = lock(state);
        if shared.frequency.is_none() && shared.mode.is_none() && !stop.is_set() {
            drop(state.1.wait_timeout(shared, Duration::from_millis(15)));
        }
    }
}

/// Splits an address into host and port.
fn host_and_port(address: &str, usual: u16) -> Result<(String, u16)> {
    let address = address.trim();
    let wrong = || Error::Refused(format!("\"{address}\" is no address"));
    let (host, port) = match address.rsplit_once(':') {
        // More than one colon without brackets is an IPv6 address without a port.
        Some((host, port)) if !host.contains(':') || host.ends_with(']') => {
            (host, port.parse().map_err(|_| wrong())?)
        }
        _ => (address, usual),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(char::is_whitespace) || port == 0 {
        return Err(wrong());
    }
    Ok((host.into(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let read = |text| host_and_port(text, 4532).ok();
        assert_eq!(read("shack.local"), Some(("shack.local".into(), 4532)));
        assert_eq!(read(" 10.0.0.2:4533 "), Some(("10.0.0.2".into(), 4533)));
        assert_eq!(read("[::1]:4533"), Some(("::1".into(), 4533)));
        assert_eq!(read("::1"), Some(("::1".into(), 4532)));
        assert_eq!(read("[::1]"), Some(("::1".into(), 4532)));
        for wrong in ["", ":4532", "a:b", "a b", "a:0", "a:99999"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
