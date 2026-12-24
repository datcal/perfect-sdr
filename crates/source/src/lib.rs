// SPDX-License-Identifier: MPL-2.0

//! Receivers.
//!
//! A receiver has two halves, so that one thread can wait for samples while another one tunes:
//! [`SampleStream`] and [`Control`]. [`connect`] picks the kind of receiver by its address.

pub mod file;
pub mod rtl_tcp;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub mod rtl_usb;
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
#[path = "no_usb.rs"]
pub mod rtl_usb;

use std::io;

use num_complex::Complex32;

/// Connects to `usb`, `usb:SERIAL`, `file:PATH` or the address of an `rtl_tcp` server.
pub fn connect(address: &str) -> io::Result<Receiver> {
    if file::is_address(address) {
        return file::connect(address);
    }
    if rtl_usb::is_address(address) {
        return rtl_usb::connect(address);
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
        }
    }

    /// Whether the tuner is bypassed while the middle of the band is there. The gain steps have no effect then.
    pub fn is_direct(&self, center: f64) -> bool {
        let limit = DIRECT_BELOW as f64;
        self.range.0 < limit && center < limit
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
