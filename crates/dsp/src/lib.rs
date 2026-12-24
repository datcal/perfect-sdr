// SPDX-License-Identifier: MPL-2.0

//! Signal processing for Perfect SDR.
//!
//! Pure computation: no threads, no I/O and no interface code, so it runs the same on every platform.

mod agc;
mod demod;
mod fir;
pub mod identify;
mod modulate;
pub mod morse;
mod noise;
mod notch;
mod offset;
pub mod qo100;
mod spectrum;
pub mod sstv;

pub use agc::Agc;
pub use demod::{CW_PITCH, Demodulator, Mode, Processing, SquelchState};
pub use fir::{DecimatingFir, lowpass_taps};
pub use modulate::Modulator;
pub use notch::Notch;
pub use num_complex::Complex32;
pub use offset::OffsetFilter;
pub use spectrum::{Spectrum, Window};

/// Sample rate of the demodulated audio.
pub const AUDIO_RATE: u32 = 48_000;

/// Receiver rates must be a multiple of this, so that every filter stage decimates by a whole number.
pub const CHANNEL_RATE: u32 = 240_000;

/// Power ratio to decibels, with a floor instead of minus infinity.
pub fn power_db(power: f32) -> f32 {
    10.0 * power.max(1e-15).log10()
}
