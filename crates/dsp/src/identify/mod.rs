// SPDX-License-Identifier: MPL-2.0

//! Guesses what kind of signal is received, from how it behaves: how wide it is, whether its strength changes, whether
//! it jumps between frequencies or phases, and how often.
//!
//! Only the kind is found out. Nothing is decoded, so what a signal says stays unknown.

mod collector;
mod features;
#[cfg(test)]
mod test_signal;

use num_complex::Complex32;

use crate::Mode;
pub use collector::Collector;
use features::{Clock, Features, Sound};

/// Seconds of signal that are enough for a guess.
pub const SECONDS: f32 = 3.0;

/// Weaker signals in dB above the noise can be measured, but not told apart.
pub const LEAST_SNR: f32 = 7.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A steady wave that carries nothing.
    Carrier,
    Morse,
    Am,
    Usb,
    Lsb,
    /// Voice or other sound in narrow FM.
    Fm,
    /// A radio station in wide FM.
    Broadcast,
    /// Packet radio: two tones at 1200 changes per second, in FM.
    Packet,
    /// Pictures as tones between 1500 and 2300 Hz.
    Sstv,
    /// Data that switches the wave on and off.
    Keyed,
    /// Data as jumps between this many frequencies; 0 if there are too many errors to count them.
    Shifted(u8),
    /// Data as jumps between this many phases.
    Phase(u8),
    /// Many carriers side by side, or something else that looks like noise.
    Wide,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Carrier => "Bare carrier",
            Kind::Morse => "Morse code (CW)",
            Kind::Am => "AM",
            Kind::Usb => "Voice in USB",
            Kind::Lsb => "Voice in LSB",
            Kind::Fm => "Narrow FM",
            Kind::Broadcast => "FM broadcast",
            Kind::Packet => "Packet radio (AFSK)",
            Kind::Sstv => "SSTV picture",
            Kind::Keyed => "On-off keyed data",
            Kind::Shifted(0) => "Data, jumps in frequency (FSK)",
            Kind::Shifted(2) => "Data, 2 frequencies (FSK)",
            Kind::Shifted(_) => "Data, 4 frequencies (4FSK)",
            Kind::Phase(2) => "Data, 2 phases (BPSK)",
            Kind::Phase(_) => "Data, 4 phases (QPSK)",
            Kind::Wide => "Noise-like digital signal",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guess {
    pub kind: Kind,
    /// How well the signal fits, from 0 to 1. This is not a probability.
    pub fit: f32,
}

/// What is known about a signal.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// Middle of the signal in Hz, relative to the middle of the samples.
    pub offset: f32,
    /// Width in Hz that holds nearly all of its power.
    pub width: f32,
    pub snr_db: f32,
    /// The best first. Empty if nothing fits.
    pub guesses: Vec<Guess>,
    /// Changes per second, for data.
    pub symbol_rate: Option<f32>,
    /// Distance in Hz between the lowest and the highest of the frequencies, for data that jumps between them.
    pub shift: Option<f32>,
    /// Where the carrier is, in Hz, relative to the middle of the samples: for sidebands an estimate.
    pub carrier: f32,
}

impl Finding {
    /// What to listen to it with, if the app can make it audible.
    pub fn mode(&self) -> Option<Mode> {
        match self.guesses.first()?.kind {
            Kind::Carrier | Kind::Morse => Some(Mode::Cw),
            Kind::Am => Some(Mode::Am),
            Kind::Usb => Some(Mode::Usb),
            Kind::Lsb => Some(Mode::Lsb),
            Kind::Broadcast => Some(Mode::Wfm),
            Kind::Sstv if self.width < 3_500.0 => Some(Mode::Usb),
            Kind::Fm | Kind::Packet | Kind::Sstv => Some(Mode::Nfm),
            Kind::Shifted(_) if (5e3..25e3).contains(&self.width) => Some(Mode::Nfm),
            Kind::Keyed | Kind::Shifted(_) | Kind::Phase(_) | Kind::Wide => None,
        }
    }

    /// Well-known uses with these values. Others can have the same ones.
    pub fn used_by(&self) -> Option<&'static str> {
        let rate = self.symbol_rate?;
        let near = |wanted: f32| (rate / wanted - 1.0).abs() < 0.01;
        match self.guesses.first()?.kind {
            Kind::Shifted(2) if near(45.45) => Some("RTTY"),
            Kind::Shifted(2) if near(4800.0) => Some("D-STAR or satellite telemetry"),
            Kind::Shifted(2) if near(9600.0) => {
                Some("9600 baud packet radio or satellite telemetry")
            }
            Kind::Shifted(4) if near(4800.0) => Some("Digital voice such as DMR or System Fusion"),
            Kind::Shifted(4) if near(2400.0) => Some("Digital voice such as NXDN"),
            Kind::Phase(2) if near(31.25) => Some("PSK31"),
            Kind::Phase(2) if near(400.0) => {
                Some("Satellite telemetry, such as the beacon of QO-100")
            }
            Kind::Phase(2) if near(1200.0) => Some("Satellite telemetry"),
            Kind::Phase(4) if near(72_000.0) || near(80_000.0) => {
                Some("Pictures of Meteor weather satellites (LRPT)")
            }
            _ => None,
        }
    }
}

/// 0 up to `from`, 1 from `to` on. With `from` above `to` the other way around.
fn ramp(x: f32, from: f32, to: f32) -> f32 {
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

/// Looks at the strongest signal within `reach` Hz of the middle of the samples. It may go on a little beside that. `noise` is the power of the noise in one
/// hertz and `frequency` where the middle is in the radio spectrum. `None` if there is nothing but noise.
pub fn identify(
    samples: &[Complex32],
    rate: f32,
    reach: f32,
    noise: f32,
    frequency: f64,
) -> Option<Finding> {
    let f = Features::measure(samples, rate, reach, noise)?;
    let mut finding = Finding {
        offset: f.offset,
        width: f.width,
        snr_db: f.snr_db,
        guesses: Vec::new(),
        symbol_rate: None,
        shift: None,
        carrier: if f.line > 0.25 { f.line_at } else { f.offset },
    };
    if f.snr_db < LEAST_SNR {
        return Some(finding);
    }
    let not = |x: f32| 1.0 - x;
    let width = f.width;
    let between = |a: f32, b: f32, c: f32, d: f32| ramp(width, a, b) * ramp(width, d, c);
    let steady = ramp(f.variation, 0.35, 0.12);
    let keyed = f.keyed;
    let sure = |clock: &Option<Clock>| clock.map_or(0.0, |c| ramp(c.strength, 25.0, 60.0));

    let levels = f.levels.filter(|_| f.shifts.is_some());
    let shifted = steady * not(ramp(f.line, 0.6, 0.8)) * sure(&f.shifts);
    // The rhythm alone tells that it is data, even if noise hides the frequencies.
    let (count, clear) = levels.map_or((0, 0.0), |l| (l.count, l.fit));
    let (count, shifted) = if clear > 0.4 {
        (count, shifted * clear)
    } else {
        (0, shifted * 0.6)
    };
    // Weaker proof is enough for the rhythm, because the phases are one too.
    let rhythm = f.pulses.map_or(0.0, |c| ramp(c.strength, 8.0, 20.0));
    let phases = f.phases.map_or(0.0, |p| ramp(p.strength, 25.0, 60.0));
    let phase = phases * rhythm * ramp(f.dips, 0.02, 0.08) * not(ramp(f.coherence, 0.75, 0.9));
    let data = sure(&f.shifts).min(shifted * 2.0).max(phase);

    let mut guesses = Vec::new();
    let mut guess = |kind, fit: f32| guesses.push(Guess { kind, fit });
    guess(
        Kind::Carrier,
        ramp(f.line, 0.85, 0.97) * steady * not(keyed) * ramp(width, 1.5e3, 400.0),
    );
    let coherent = keyed * ramp(f.coherence, 0.75, 0.88);
    guess(
        Kind::Morse,
        coherent * ramp(f.pulse, 0.012, 0.025) * ramp(width, 900.0, 500.0),
    );
    guess(
        Kind::Keyed,
        keyed
            * ramp(f.pulse, 0.025, 0.012)
            * ramp(width, 200.0, 500.0)
            * ramp(f.coherence, 0.2, 0.4),
    );
    // The strength of AM changes with the sound, that of FM does not.
    let swings = ramp(f.variation / not(f.line).max(0.0005), 0.5, 1.5);
    let am = ramp(f.line, 0.3, 0.5)
        * ramp(f.line, 0.9998, 0.998)
        * swings
        * ramp(f.balance, 0.4, 0.7)
        * not(keyed)
        * between(500.0, 2e3, 20e3, 40e3);
    guess(Kind::Am, am);
    guess(Kind::Shifted(count), shifted);
    guess(Kind::Phase(f.phases.map_or(2, |p| p.count)), phase);

    let free = not(am)
        * steady
        * not(keyed)
        * not(data)
        * not(ramp(f.line, 0.85, 0.97) * ramp(width, 3e3, 1e3));
    let (packet, picture) = match f.sound {
        Some(Sound::Packet(fit)) => (fit, 0.0),
        Some(Sound::Picture(fit)) => (0.0, fit),
        None => (0.0, 0.0),
    };
    let narrow = between(2.2e3, 3.8e3, 20e3, 40e3);
    guess(Kind::Packet, free.max(steady * packet) * narrow * packet);
    guess(
        Kind::Sstv,
        steady * picture * narrow.max(between(400.0, 700.0, 1.8e3, 3e3)),
    );
    // In a weak signal, noise covers what its sound is.
    let clean = 0.6 + 0.4 * ramp(f.snr_db, 9.0, 15.0);
    guess(
        Kind::Fm,
        free * narrow * not(packet.max(picture)) * clean * 0.9,
    );
    let broadcast = steady * between(40e3, 70e3, 270e3, 400e3);
    guess(
        Kind::Broadcast,
        broadcast * if f.pilot { 1.0 } else { 0.6 } * not(data),
    );

    // Voice comes and goes in syllables; many small stations together, or data, do not.
    let rough = ramp(f.variation, 0.25, 0.5) * not(data) * not(keyed) * not(ramp(f.line, 0.3, 0.5));
    let voice =
        rough * between(700.0, 1.4e3, 3.3e3, 4.5e3) * (0.3 + 0.7 * ramp(f.syllables, 0.2, 0.45));
    // The deep tones of a voice are the strong ones. If that is not clear: below 10 MHz the lower sideband is usual.
    let habit = if frequency < 10e6 { -0.25 } else { 0.25 };
    let upper = f.lean * 2.0 + habit > 0.0;
    guess(if upper { Kind::Usb } else { Kind::Lsb }, voice);
    guess(
        Kind::Wide,
        rough * ramp(width, 1e3, 2e3) * ramp(f.syllables, 0.45, 0.25),
    );

    if f.cut {
        // Without its edges, a signal can look like another kind.
        guesses.iter_mut().for_each(|g| g.fit *= 0.5);
    }
    guesses.retain(|g| g.fit >= 0.15);
    guesses.sort_by(|a, b| b.fit.total_cmp(&a.fit));
    guesses.truncate(3);
    match guesses.first().map(|g| g.kind) {
        Some(Kind::Shifted(_)) => {
            finding.symbol_rate = f.shifts.map(|c| c.rate);
            finding.shift = levels.filter(|_| count > 0).map(|l| l.shift);
        }
        Some(Kind::Phase(_)) => finding.symbol_rate = f.pulses.map(|c| c.rate),
        // The lowest tones of a voice are about 250 Hz from the carrier that is not sent.
        Some(Kind::Usb) => finding.carrier = f.offset - width / 2.0 - 250.0,
        Some(Kind::Lsb) => finding.carrier = f.offset + width / 2.0 + 250.0,
        Some(Kind::Sstv) if width < 3.5e3 => finding.carrier = f.offset - 1_800.0,
        _ => {}
    }
    finding.guesses = guesses;
    Some(finding)
}

#[cfg(test)]
mod tests;
