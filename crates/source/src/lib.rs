// SPDX-License-Identifier: MPL-2.0

//! Receivers.
//!
//! A receiver has two halves, so that one thread can wait for samples while another one tunes:
//! [`SampleStream`] and [`Control`]. [`connect`] picks the kind of receiver by its address.

pub mod rtl_tcp;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub mod rtl_usb;

use std::io;

use num_complex::Complex32;

/// Connects to `usb`, `usb:SERIAL` or the address of an `rtl_tcp` server.
pub fn connect(address: &str) -> io::Result<Receiver> {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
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
}

impl ReceiverInfo {
    fn rtl_sdr(tuner: &str, gain_count: usize, gains: Vec<i32>) -> Self {
        Self {
            name: format!("RTL-SDR ({tuner})"),
            gains,
            gain_count,
            range: match tuner {
                "FC0012" => (24e6, 948e6),
                _ => (24e6, 1766e6),
            },
        }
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
    fn set_gain(&mut self, gain: Gain) -> io::Result<()>;
    /// Ends the connection, which also wakes up a waiting [`SampleStream::read`].
    fn close(&mut self);
}

pub struct Receiver {
    pub info: ReceiverInfo,
    pub stream: Box<dyn SampleStream>,
    pub control: Box<dyn Control>,
}
