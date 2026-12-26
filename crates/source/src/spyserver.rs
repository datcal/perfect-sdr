// SPDX-License-Identifier: MPL-2.0

//! Client for SpyServer, with which people share Airspy and RTL-SDR receivers over the internet.
//!
//! The client says hello and gets a description of the receiver and what is possible at the moment. The latter comes
//! again when it changes, for example because somebody else tunes. Then the client sets what it wants and switches the
//! stream on. All numbers are little-endian and have 32 bits. The numbers of commands, settings and messages are those
//! of protocol version 2.0; how servers use them was found out by asking some.
//!
//! The server halves its sample rate as often as asked, so the rates are different for every receiver. Those that the
//! app can work with are made of them here.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use num_complex::Complex32;

use crate::address::{open, split};
use crate::resample::Resampler;
use crate::{Control, Gain, Rate, Reach, Receiver, ReceiverInfo, SampleStream};

/// What the addresses begin with, as in other programs.
pub const SCHEME: &str = "sdr://";
const OTHER_SCHEME: &str = "spyserver://";
pub const DEFAULT_PORT: u16 = 5555;

const TIMEOUT: Duration = Duration::from_secs(6);
/// Samples that the server was working on during a change arrive for so long after its answer.
const LATE: Duration = Duration::from_millis(60);
/// How long samples from before a change are waited for.
const LONGEST_CHANGE: Duration = Duration::from_millis(1500);

const VERSION: u32 = 2 << 24 | 1700;
const CLIENT: &[u8] = b"Perfect SDR";
/// No message is longer.
const LONGEST: usize = 1 << 20;

const HELLO: u32 = 0;
const SET: u32 = 2;
const PING: u32 = 3;

const STREAM_KIND: u32 = 0;
const STREAM_ON: u32 = 1;
const GAIN: u32 = 2;
const FORMAT: u32 = 100;
const FREQUENCY: u32 = 101;
const HALVINGS: u32 = 102;
const DIGITAL_GAIN: u32 = 103;

/// I and Q without the spectrum that the server could compute.
const ONLY_IQ: u32 = 1;
const EIGHT_BITS: u32 = 1;
/// The server lifts weak signals so that eight bits are enough for them, and says by how much.
const AS_NEEDED: u32 = u32::MAX;

const DEVICE: u32 = 0;
const STATE: u32 = 1;
const PONG: u32 = 2;
const IQ_8: u32 = 100;
const IQ_16: u32 = 101;
const IQ_24: u32 = 102;
const IQ_FLOAT: u32 = 103;

/// The filters of the app divide by this, and no lower rate leaves room for broadcast stations.
const STEP: u32 = 240_000;
const LOWEST_RATE: u32 = 480_000;
const HIGHEST_RATE: u32 = 2_400_000;

pub fn is_address(address: &str) -> bool {
    without_scheme(address).is_some()
}

/// What follows `sdr://`, or nothing if it is another address.
pub fn without_scheme(address: &str) -> Option<&str> {
    let address = address.trim();
    [SCHEME, OTHER_SCHEME].into_iter().find_map(|scheme| {
        let start = address.get(..scheme.len())?;
        let rest = &address[scheme.len()..];
        start
            .eq_ignore_ascii_case(scheme)
            .then(|| rest.strip_suffix('/').unwrap_or(rest))
    })
}

/// Connects to `sdr://host` or `sdr://host:port`.
pub fn connect(address: &str) -> io::Result<Receiver> {
    let (host, port) = split(without_scheme(address).unwrap_or(address), DEFAULT_PORT)?;
    let mut stream = open(&host, port).map_err(does_not_answer)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;

    let hello = [&VERSION.to_le_bytes(), CLIENT].concat();
    send(&mut stream, HELLO, &hello)?;
    let (mut device, mut state) = (None, None);
    let mut body = Vec::new();
    let (device, state) = loop {
        let kind = read_message(&mut stream, &mut body).map_err(at_the_door)?;
        match kind {
            DEVICE => device = Some(Device::read(&body)?),
            STATE => state = Some(State::read(&body)?),
            _ => {}
        }
        if let (Some(device), Some(state)) = (device, state) {
            break (device, state);
        }
    };
    let rates = device.rates();
    if rates.is_empty() {
        return Err(wrong(
            "this SpyServer sends a band that is too wide for the app",
        ));
    }
    let shared = Arc::new(Mutex::new(Shared {
        state,
        rate: rates[0],
        asked: 0,
        answered: 0,
        since: Instant::now(),
    }));
    Ok(Receiver {
        info: device.info(&state, &rates),
        stream: Box::new(SpyStream {
            stream: stream.try_clone()?,
            shared: shared.clone(),
            full_rate: device.rate,
            body,
            samples: Vec::new(),
            resampler: None,
        }),
        control: Box::new(SpyControl {
            stream,
            shared,
            device,
            rates,
            frequency: None,
            usual_gain: state.gain,
            gain_changed: false,
            is_on: false,
        }),
    })
}

/// Most of those in the public list that do not answer are switched off or their router lets nobody through.
fn does_not_answer(e: io::Error) -> io::Error {
    use io::ErrorKind::*;
    match e.kind() {
        ConnectionRefused | TimedOut | WouldBlock | HostUnreachable | NetworkUnreachable => {
            io::Error::new(
                e.kind(),
                "the SpyServer does not answer. It may be switched off, or its router lets nobody in",
            )
        }
        _ => e,
    }
}

/// A server without a free place closes the connection and does not say why.
fn at_the_door(e: io::Error) -> io::Error {
    use io::ErrorKind::*;
    match e.kind() {
        UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe => io::Error::new(
            ConnectionRefused,
            "the SpyServer lets nobody in at the moment, probably all its places are taken",
        ),
        WouldBlock | TimedOut => io::Error::new(
            TimedOut,
            "connected, but this is no SpyServer or it is too busy to answer",
        ),
        _ => e,
    }
}

fn wrong(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn send(stream: &mut TcpStream, command: u32, body: &[u8]) -> io::Result<()> {
    let length = body.len() as u32;
    stream.write_all(&[&command.to_le_bytes(), &length.to_le_bytes(), body].concat())
}

fn numbers<const N: usize>(bytes: &[u8]) -> io::Result<[u32; N]> {
    let (words, _) = bytes.as_chunks::<4>();
    let words = words
        .get(..N)
        .ok_or_else(|| wrong("the SpyServer sent half a message"))?;
    Ok(std::array::from_fn(|i| u32::from_le_bytes(words[i])))
}

/// Waits for a message, puts its contents into `body` and returns its kind, with the digital gain in the upper half.
fn read_message(stream: &mut TcpStream, body: &mut Vec<u8>) -> io::Result<u32> {
    let mut header = [0; 20];
    stream.read_exact(&mut header)?;
    let [version, kind, _, _, length] = numbers(&header)?;
    if version >> 24 != VERSION >> 24 || length as usize > LONGEST {
        return Err(wrong("this is not a SpyServer, or one of another version"));
    }
    body.resize(length as usize, 0);
    stream.read_exact(body)?;
    Ok(kind)
}

/// What never changes.
#[derive(Clone, Copy, Debug)]
struct Device {
    kind: u32,
    rate: u32,
    /// The part of the full rate that is received well.
    width: u32,
    most_halvings: u32,
    least_halvings: u32,
    highest_gain: u32,
    range: (f64, f64),
}

/// A rate of the server and what is made of it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Offer {
    halvings: u32,
    made: u32,
}

impl Device {
    fn read(body: &[u8]) -> io::Result<Self> {
        let [
            kind,
            _serial,
            rate,
            width,
            most_halvings,
            _gain_stages,
            highest_gain,
            lowest,
            highest,
            _bits,
            least_halvings,
            _format,
        ] = numbers(body)?;
        if rate == 0 || kind == 0 {
            return Err(wrong("the SpyServer has no receiver at the moment"));
        }
        Ok(Self {
            kind,
            rate,
            width: if (1..=rate).contains(&width) {
                width
            } else {
                rate
            },
            most_halvings: most_halvings.min(20),
            least_halvings: least_halvings.min(20),
            highest_gain,
            range: (f64::from(lowest), f64::from(highest)),
        })
    }

    fn halved(&self, hz: u32, halvings: u32) -> f64 {
        f64::from(hz) / f64::from(1u32 << halvings)
    }

    /// Lowest first. Of several rates of the server that lead to the same one, the highest is used.
    fn rates(&self) -> Vec<Offer> {
        let mut all: Vec<Offer> = Vec::new();
        for halvings in self.least_halvings..=self.most_halvings.max(self.least_halvings) {
            let rate = self.halved(self.rate, halvings);
            let made = (rate / f64::from(STEP)).round() * f64::from(STEP);
            if made > f64::from(HIGHEST_RATE) {
                continue;
            }
            let made = (made as u32).max(LOWEST_RATE);
            if all.iter().all(|o| o.made != made) {
                all.push(Offer { halvings, made });
            }
        }
        all.reverse();
        all
    }

    /// How much of the band arrives.
    fn received(&self, offer: Offer) -> f64 {
        self.halved(self.width, offer.halvings)
            .min(f64::from(offer.made))
    }

    fn info(&self, state: &State, rates: &[Offer]) -> ReceiverInfo {
        let name = match self.kind {
            1 => "Airspy",
            2 => "Airspy HF+",
            3 => "RTL-SDR",
            _ => "SpyServer",
        };
        // Before the stream runs, the server names the edges of its band and not yet where the middle may be.
        let range = match state.may_control {
            true => self.range,
            false => state.centers,
        };
        ReceiverInfo {
            name: format!("{name} (SpyServer)"),
            gains: Vec::new(),
            gain_count: self.highest_gain as usize + 1,
            range,
            fixed: None,
            bypass: false,
            gain_is_fixed: !state.may_control || self.highest_gain == 0,
            rates: rates
                .iter()
                .map(|o| Rate {
                    rate: o.made,
                    width: self.received(*o) as u32,
                })
                .collect(),
            is_shared: true,
        }
    }

    fn reach(&self, state: &State, offer: Offer) -> Reach {
        let half = self.halved(self.width, offer.halvings) / 2.0;
        let (low, high) = state.centers;
        Reach {
            centers: (low, high),
            range: match state.may_control {
                true => self.range,
                false => ((low - half).max(0.0), high + half),
            },
            gain_is_fixed: !state.may_control || self.highest_gain == 0,
        }
    }
}

/// What can change at any time.
#[derive(Clone, Copy, Debug)]
struct State {
    /// Whether this client may tune the receiver itself and not only choose a part of its band.
    may_control: bool,
    gain: u32,
    /// Lowest and highest middle of the band.
    centers: (f64, f64),
}

impl State {
    fn read(body: &[u8]) -> io::Result<Self> {
        let [may_control, gain, _device, _iq, _fft, lowest, highest] = numbers(body)?;
        Ok(Self {
            may_control: may_control != 0,
            gain,
            centers: (f64::from(lowest), f64::from(highest.max(lowest))),
        })
    }
}

/// What both halves know.
struct Shared {
    state: State,
    rate: Offer,
    /// Number of the last change, and of the last one that the server has made.
    asked: u32,
    answered: u32,
    /// When the last one was asked for or answered.
    since: Instant,
}

impl Shared {
    /// Whether the samples that arrive now may still be from before the last change.
    fn is_changing(&self) -> bool {
        let longest = match self.answered == self.asked {
            true => LATE,
            false => LONGEST_CHANGE,
        };
        self.since.elapsed() < longest
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

struct SpyStream {
    stream: TcpStream,
    shared: Arc<Mutex<Shared>>,
    full_rate: u32,
    body: Vec<u8>,
    samples: Vec<Complex32>,
    resampler: Option<(Offer, Resampler)>,
}

impl SpyStream {
    fn message(&mut self) -> io::Result<u32> {
        read_message(&mut self.stream, &mut self.body).map_err(|e| match e.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => io::Error::new(
                io::ErrorKind::TimedOut,
                "the server stopped sending samples",
            ),
            io::ErrorKind::UnexpectedEof => io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the SpyServer ended the connection. Some allow only a certain time",
            ),
            _ => e,
        })
    }
}

impl SampleStream for SpyStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        samples.clear();
        while samples.is_empty() {
            let kind = self.message()?;
            match kind {
                STATE => {
                    let state = State::read(&self.body)?;
                    lock(&self.shared).state = state;
                    continue;
                }
                PONG => {
                    let [number] = numbers(&self.body)?;
                    let mut shared = lock(&self.shared);
                    shared.answered = number;
                    if number == shared.asked {
                        shared.since = Instant::now();
                    }
                    continue;
                }
                _ => {}
            }
            let shared = lock(&self.shared);
            let (offer, changing) = (shared.rate, shared.is_changing());
            drop(shared);
            self.samples.clear();
            if changing || !decode(kind, &self.body, &mut self.samples) {
                continue;
            }
            let (_, resampler) = match &mut self.resampler {
                Some(known) if known.0 == offer => known,
                other => {
                    let whole = u64::from(self.full_rate);
                    let made = u64::from(offer.made) << offer.halvings;
                    other.insert((offer, Resampler::new(whole, made)))
                }
            };
            resampler.process(&self.samples, samples);
        }
        Ok(())
    }
}

/// Returns whether the message has samples.
fn decode(kind: u32, body: &[u8], samples: &mut Vec<Complex32>) -> bool {
    let lifted_db = (kind >> 16) as f32;
    let scale = 10f32.powf(-lifted_db / 20.0);
    match kind & 0xffff {
        IQ_8 => {
            let level = |byte: u8| (f32::from(byte) - 128.0) / 128.0 * scale;
            let (pairs, _) = body.as_chunks::<2>();
            samples.extend(
                pairs
                    .iter()
                    .map(|p| Complex32::new(level(p[0]), level(p[1]))),
            );
        }
        IQ_16 => {
            let level = |a, b| f32::from(i16::from_le_bytes([a, b])) / 32_768.0 * scale;
            let (pairs, _) = body.as_chunks::<4>();
            let pair = |p: &[u8; 4]| Complex32::new(level(p[0], p[1]), level(p[2], p[3]));
            samples.extend(pairs.iter().map(pair));
        }
        IQ_24 => {
            let level = |a, b, c| i32::from_le_bytes([0, a, b, c]) as f32 / 2_147_483_648.0 * scale;
            let (pairs, _) = body.as_chunks::<6>();
            let pair =
                |p: &[u8; 6]| Complex32::new(level(p[0], p[1], p[2]), level(p[3], p[4], p[5]));
            samples.extend(pairs.iter().map(pair));
        }
        IQ_FLOAT => {
            let level = |x: [u8; 4]| f32::from_le_bytes(x) * scale;
            let (numbers, _) = body.as_chunks::<4>();
            let (pairs, _) = numbers.as_chunks::<2>();
            samples.extend(
                pairs
                    .iter()
                    .map(|p| Complex32::new(level(p[0]), level(p[1]))),
            );
        }
        _ => return false,
    }
    true
}

struct SpyControl {
    stream: TcpStream,
    shared: Arc<Mutex<Shared>>,
    device: Device,
    rates: Vec<Offer>,
    frequency: Option<u32>,
    /// The gain that the owner or somebody else has chosen.
    usual_gain: u32,
    gain_changed: bool,
    is_on: bool,
}

impl SpyControl {
    fn set(&mut self, setting: u32, value: u32) -> io::Result<()> {
        let body = [setting.to_le_bytes(), value.to_le_bytes()].concat();
        send(&mut self.stream, SET, &body)
    }

    /// Until the server answers this, its samples are from before the change.
    fn mark(&mut self) -> io::Result<()> {
        let mut shared = lock(&self.shared);
        shared.asked = shared.asked.wrapping_add(1);
        shared.since = Instant::now();
        let number = shared.asked;
        drop(shared);
        send(&mut self.stream, PING, &number.to_le_bytes())
    }
}

impl Control for SpyControl {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let hz = u32::try_from(hz)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frequency too high"))?;
        self.frequency = Some(hz);
        self.set(FREQUENCY, hz)?;
        if !self.is_on {
            self.set(STREAM_ON, 1)?;
            self.is_on = true;
        }
        self.mark()
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        let offer = self.rates.iter().rev().find(|o| o.made <= rate);
        let offer = *offer.unwrap_or(&self.rates[0]);
        if self.is_on {
            self.set(STREAM_ON, 0)?;
        } else {
            self.set(STREAM_KIND, ONLY_IQ)?;
            self.set(FORMAT, EIGHT_BITS)?;
            self.set(DIGITAL_GAIN, AS_NEEDED)?;
        }
        self.set(HALVINGS, offer.halvings)?;
        lock(&self.shared).rate = offer;
        if self.is_on {
            self.set(STREAM_ON, 1)?;
        }
        self.mark()
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        if !lock(&self.shared).state.may_control {
            return Ok(());
        }
        let step = match gain {
            // The server knows no automatic gain, so this is the gain it had.
            Gain::Auto if !self.gain_changed => return Ok(()),
            Gain::Auto => self.usual_gain,
            Gain::Step(step) => (step as u32).min(self.device.highest_gain),
        };
        self.gain_changed = gain != Gain::Auto;
        self.set(GAIN, step)
    }

    fn reach(&self) -> Option<Reach> {
        let shared = lock(&self.shared);
        // What the server said before belongs to another rate.
        (self.is_on && !shared.is_changing()).then(|| self.device.reach(&shared.state, shared.rate))
    }

    fn close(&mut self) {
        if self.gain_changed {
            let _ = self.set_gain(Gain::Auto);
        }
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// As an Airspy R2 and an Airspy HF+ in the public list describe themselves.
    const AIRSPY: [u32; 12] = [
        1,
        7,
        10_000_000,
        8_000_000,
        11,
        0,
        21,
        24_000_000,
        1_800_000_000,
        12,
        0,
        0,
    ];
    const HF: [u32; 12] = [
        2,
        7,
        1_475_000,
        1_270_000,
        9,
        0,
        0,
        0,
        1_700_000_000,
        16,
        0,
        0,
    ];

    fn bytes(numbers: &[u32]) -> Vec<u8> {
        numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    fn message(kind: u32, body: &[u8]) -> Vec<u8> {
        let header = bytes(&[2 << 24 | 1922, kind, 1, 0, body.len() as u32]);
        [header, body.to_vec()].concat()
    }

    fn device(numbers: &[u32]) -> Device {
        Device::read(&bytes(numbers)).unwrap()
    }

    #[test]
    fn knows_its_addresses() {
        assert_eq!(
            without_scheme(" SDR://radio.local:1/ "),
            Some("radio.local:1")
        );
        assert_eq!(without_scheme("spyserver://a"), Some("a"));
        for other in ["radio.local:5555", "rtl_tcp://a", "usb", "", "ğğğğ"] {
            assert!(!is_address(other), "{other}");
        }
    }

    #[test]
    fn makes_rates_that_the_app_can_use() {
        let made = |rate: u32, most: u32, least: u32| {
            let numbers = [3, 0, rate, rate, most, 0, 0, 0, 0, 8, least, 0];
            let all = device(&numbers).rates();
            all.iter().map(|o| (o.halvings, o.made)).collect::<Vec<_>>()
        };
        assert_eq!(
            made(2_400_000, 8, 0),
            [(3, 480_000), (2, 720_000), (1, 1_200_000), (0, 2_400_000)]
        );
        assert_eq!(
            made(10_000_000, 11, 0),
            [(5, 480_000), (4, 720_000), (3, 1_200_000), (2, 2_400_000)]
        );
        assert_eq!(made(768_000, 9, 0), [(1, 480_000), (0, 720_000)]);
        // The owner allows only a narrow part.
        assert_eq!(made(2_400_000, 8, 4), [(4, 480_000)]);
        assert_eq!(made(10_000_000, 0, 0), []);
    }

    #[test]
    fn reads_every_kind_of_sample() {
        let read = |kind: u32, body: &[u8]| {
            let mut samples = Vec::new();
            assert!(decode(kind, body, &mut samples));
            samples
        };
        let half = Complex32::new(0.5, -0.5);
        assert_eq!(read(100, &[192, 64]), [half]);
        assert_eq!(read(101, &[0, 64, 0, 192]), [half]);
        assert_eq!(read(102, &[0, 0, 64, 0, 0, 192]), [half]);
        let floats = [0.5f32.to_le_bytes(), (-0.5f32).to_le_bytes()].concat();
        assert_eq!(read(103, &floats), [half]);
        // Lifted by 20 dB.
        assert!((read(20 << 16 | 100, &[192, 64])[0] - half / 10.0).norm() < 1e-6);
        assert!(!decode(301, &[1, 2], &mut Vec::new()), "a spectrum");
    }

    /// Reads commands until a ping, whose number is returned.
    fn commands(s: &mut TcpStream, all: &mut Vec<(u32, u32)>) -> u32 {
        loop {
            let mut head = [0; 8];
            s.read_exact(&mut head).unwrap();
            let [command, length] = numbers(&head).unwrap();
            let mut body = vec![0; length as usize];
            s.read_exact(&mut body).unwrap();
            match command {
                SET => {
                    let [setting, value] = numbers(&body).unwrap();
                    all.push((setting, value));
                }
                PING => return numbers::<1>(&body).unwrap()[0],
                HELLO => assert_eq!(body, [&[164, 6, 0, 2], CLIENT].concat()),
                _ => panic!("command {command}"),
            }
        }
    }

    #[test]
    fn talks_to_a_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("sdr://{}", listener.local_addr().unwrap());
        let state = |low: u32, high: u32| {
            message(STATE, &bytes(&[1, 5, 100e6 as u32, 0, 0, low, high, 0, 0]))
        };
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.write_all(&message(DEVICE, &bytes(&AIRSPY))).unwrap();
            s.write_all(&state(28_000_000, 1_796_000_000)).unwrap();
            let mut all = Vec::new();
            commands(&mut s, &mut all);
            let number = commands(&mut s, &mut all);
            // From before the change.
            s.write_all(&message(IQ_8, &[255; 4096])).unwrap();
            s.write_all(&state(24_250_000, 1_799_750_000)).unwrap();
            s.write_all(&message(PONG, &bytes(&[number]))).unwrap();
            std::thread::sleep(LATE * 2);
            for _ in 0..4 {
                s.write_all(&message(IQ_8, &[192; 8192])).unwrap();
            }
            while s.read_exact(&mut [0; 8]).is_ok() {
                let mut body = [0; 8];
                s.read_exact(&mut body).unwrap();
                let [setting, value] = numbers(&body).unwrap();
                all.push((setting, value));
            }
            all
        });
        let mut receiver = connect(&address).unwrap();
        let info = &receiver.info;
        assert_eq!(info.name, "Airspy (SpyServer)");
        assert_eq!((info.gain_count, info.range), (22, (24e6, 1800e6)));
        assert!(info.is_shared && !info.gain_is_fixed && !info.is_direct(10e6));
        let widths: Vec<u32> = info.rates.iter().map(|r| r.width).collect();
        assert_eq!(widths, [250_000, 500_000, 1_000_000, 2_000_000]);
        let control = &mut receiver.control;
        control.set_sample_rate(960_000).unwrap();
        control.set_frequency(145_000_000).unwrap();
        control.set_gain(Gain::Auto).unwrap();
        assert_eq!(control.reach(), None, "not known yet");
        let mut samples = Vec::new();
        for _ in 0..3 {
            receiver.stream.read(&mut samples).unwrap();
        }
        // 625 kS/s became 720 kS/s.
        assert!((samples.len() as f64 - 4096.0 * 1.152).abs() < 3.0);
        assert!((samples[2000] - Complex32::new(0.5, 0.5)).norm() < 0.01);
        let reach = receiver.control.reach().unwrap();
        assert_eq!(reach.centers, (24_250_000.0, 1_799_750_000.0));
        receiver.control.set_gain(Gain::Step(30)).unwrap();
        receiver.control.close();
        let expected = [
            (STREAM_KIND, 1),
            (FORMAT, 1),
            (DIGITAL_GAIN, u32::MAX),
            (HALVINGS, 4),
            (FREQUENCY, 145_000_000),
            (STREAM_ON, 1),
            (GAIN, 21),
            // As it was before, for the others.
            (GAIN, 5),
        ];
        assert_eq!(server.join().unwrap(), expected);
    }

    #[test]
    fn stays_in_the_band_that_the_owner_has_chosen() {
        let device = device(&HF);
        let state =
            |low, high| State::read(&bytes(&[0, 11, 1_116_000, 1_116_000, 0, low, high])).unwrap();
        let rates = device.rates();
        assert_eq!(
            rates.iter().map(|o| o.made).collect::<Vec<_>>(),
            [480_000, 720_000, 1_440_000]
        );
        let info = device.info(&state(481_000, 1_751_000), &rates);
        assert_eq!(info.range, (481e3, 1751e3));
        assert!(info.gain_is_fixed);
        let reach = device.reach(&state(798_500, 1_433_500), rates[1]);
        assert_eq!(reach.centers, (798.5e3, 1433.5e3));
        assert_eq!(reach.range, (481e3, 1751e3));
    }

    #[test]
    fn says_why_there_is_no_connection() {
        let answer = |answer: Vec<u8>| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = format!("sdr://{}", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                s.read_exact(&mut [0; 23]).unwrap();
                s.write_all(&answer).unwrap();
            });
            let error = connect(&address).err().unwrap().to_string();
            server.join().unwrap();
            error
        };
        assert!(answer(Vec::new()).contains("places are taken"));
        assert!(answer(b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec()).contains("not a SpyServer"));
        let nothing = message(DEVICE, &bytes(&[0; 12]));
        assert!(answer(nothing).contains("no receiver"));
    }
}
