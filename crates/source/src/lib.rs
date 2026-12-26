// SPDX-License-Identifier: MPL-2.0

//! Receivers.
//!
//! A receiver has two halves, so that one thread can wait for samples while another one tunes:
//! [`SampleStream`] and [`Control`]. [`connect`] picks the kind of receiver by its address.

mod address;
pub mod file;
mod resample;
pub mod rtl_tcp;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub mod rtl_usb;
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
#[path = "no_usb.rs"]
pub mod rtl_usb;
pub mod spyserver;

use std::io;

use num_complex::Complex32;

pub use address::{WEB_PAGE, full_address};

/// Connects to `usb`, `usb:SERIAL`, `file:PATH`, `sdr://HOST:PORT` of a SpyServer or the address of an `rtl_tcp` server.
pub fn connect(address: &str) -> io::Result<Receiver> {
    if file::is_address(address) {
        return file::connect(address);
    }
    if rtl_usb::is_address(address) {
        return rtl_usb::connect(address);
    }
    if spyserver::is_address(address) {
        return spyserver::connect(address);
    }
    rtl_tcp::connect(address)
}

/// Gains of the R820T and R828D tuners in tenths of a dB, as `rtl_tcp` counts them.
const R82XX_GAINS: [i32; 29] = [
    0, 9, 14, 27, 37, 77, 87, 125, 144, 157, 166, 197, 207, 229, 254, 280, 297, 328, 338, 364, 372,
    386, 402, 421, 434, 439, 445, 480, 496,
];

/// Below this many Hz the tuner of an RTL-SDR hears nothing. Sticks made for shortwave, such as the RTL-SDR v3, lead the
/// antenna past the tuner to the second converter of the RTL2832U ("Q branch"), which is used instead: direct sampling.
pub const DIRECT_BELOW: u64 = 24_000_000;

/// Turns a sample of the RTL2832U into -1 to 1. The middle of its 8-bit range is 127.5.
fn level(byte: u8) -> f32 {
    (byte as f32 - 127.5) / 127.5
}

/// What is known about a receiver after connecting.
#[derive(Clone, Debug, PartialEq)]
pub struct ReceiverInfo {
    pub name: String,
    /// The selectable gains in tenths of a dB, lowest first.
    /// Empty if the receiver only tells how many there are.
    pub gains: Vec<i32>,
    pub gain_count: usize,
    /// Lowest and highest frequency in Hz.
    pub range: (f64, f64),
    /// Center and sample rate of a receiver that cannot be tuned, such as a recording.
    pub fixed: Option<(f64, u32)>,
    /// Whether the tuner is bypassed below [`DIRECT_BELOW`].
    pub bypass: bool,
    /// Whether somebody else has set the gain and keeps it.
    pub gain_is_fixed: bool,
    /// The sample rates it has, lowest first. Empty if any is possible.
    pub rates: Vec<Rate>,
    /// Whether it serves several people at once, usually over the internet and at the expense of its owner.
    pub is_shared: bool,
}

/// A sample rate, and how much of the band around the middle really arrives with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub rate: u32,
    pub width: u32,
}

/// What a receiver that others use too allows at the moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Lowest and highest middle of the band in Hz.
    pub centers: (f64, f64),
    /// Lowest and highest frequency in Hz.
    pub range: (f64, f64),
    pub gain_is_fixed: bool,
}

impl ReceiverInfo {
    fn rtl_sdr(tuner: &str, gain_count: usize, gains: Vec<i32>) -> Self {
        Self {
            name: format!("RTL-SDR ({tuner})"),
            gains,
            gain_count,
            range: match tuner {
                "FC0012" => (24e6, 948e6),
                // Nothing tells whether the antenna is connected for shortwave too.
                "R820T" => (0.5e6, 1766e6),
                _ => (24e6, 1766e6),
            },
            fixed: None,
            bypass: tuner == "R820T",
            gain_is_fixed: false,
            rates: Vec::new(),
            is_shared: false,
        }
    }

    /// Whether the tuner is bypassed while the middle of the band is there. The gain steps have no effect then.
    pub fn is_direct(&self, center: f64) -> bool {
        self.bypass && center < DIRECT_BELOW as f64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gain {
    Auto,
    /// Position in the receiver's list of gains.
    Step(usize),
}

pub trait SampleStream: Send {
    /// Waits for samples and replaces the contents of `samples` with them.
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()>;
}

pub trait Control: Send {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()>;
    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()>;
    /// Without a tuner, on shortwave, [`Gain::Auto`] lets the chip amplify weak signals and steps are ignored.
    fn set_gain(&mut self, gain: Gain) -> io::Result<()>;
    /// Ends the connection, which also wakes up a waiting [`SampleStream::read`].
    fn close(&mut self);
    /// What is possible now, if that depends on others.
    fn reach(&self) -> Option<Reach> {
        None
    }
    /// The controls of a recording.
    fn tape(&self) -> Option<file::Tape> {
        None
    }
}

pub struct Receiver {
    pub info: ReceiverInfo,
    pub stream: Box<dyn SampleStream>,
    pub control: Box<dyn Control>,
}
