// SPDX-License-Identifier: MPL-2.0

//! The way back: sound to a signal, as a transmitter makes it.

use std::f32::consts::PI;

use num_complex::Complex32;

use crate::{AUDIO_RATE, CHANNEL_RATE, DecimatingFir, Mode, lowpass_taps};

/// What is sent of a voice, in Hz.
const VOICE: (f32, f32) = (300.0, 2_700.0);
const UP: usize = (CHANNEL_RATE / AUDIO_RATE) as usize;
/// Highest level of the signal. The rest is reserve, so that nothing is cut off.
const FULL: f32 = 0.7;

/// Makes a signal at [`CHANNEL_RATE`] around zero from sound at [`AUDIO_RATE`]. For Morse code the sound is how far the key
/// is down.
pub struct Modulator {
    mode: Mode,
    /// Only what lies in the voice, as a signal with one side.
    voice: DecimatingFir<Complex32>,
    /// Keeps the sidebands inside the channel after limiting.
    channel: DecimatingFir<Complex32>,
    smooth: DecimatingFir<Complex32>,
    turned: f32,
    phase: f32,
    last: f32,
    /// How far narrow FM moves at most, in Hz.
    deviation: f32,
}

impl Modulator {
    /// `width` is that of the channel in Hz. `None` for broadcast FM, which is not for radio amateurs.
    pub fn new(mode: Mode, width: f64) -> Option<Self> {
        if mode == Mode::Wfm {
            return None;
        }
        let rate = AUDIO_RATE as f32;
        let low = |cutoff: f32, edge: f32| lowpass_taps(rate, cutoff, edge);
        // Nothing of the sum of voice and carrier may leave the channel.
        let half = match mode {
            Mode::Am | Mode::Nfm => (width as f32 / 2.0).clamp(2_500.0, 12_000.0),
            _ => 3_000.0,
        };
        Some(Self {
            mode,
            voice: DecimatingFir::new(low((VOICE.1 - VOICE.0) / 2.0, 250.0), 1),
            channel: DecimatingFir::new(low(half, 1_000.0), 1),
            smooth: DecimatingFir::new(lowpass_taps(CHANNEL_RATE as f32, 20_000.0, 8_000.0), 1),
            turned: 0.0,
            phase: 0.0,
            last: 0.0,
            // Carson: the channel is twice the deviation and the highest tone.
            deviation: (width as f32 / 2.0 - VOICE.1).clamp(1_500.0, 5_000.0),
        })
    }

    /// Appends the signal of `sound`, whose full scale is 1. Louder sound is limited softly.
    pub fn process(&mut self, sound: &[f32], output: &mut Vec<Complex32>) {
        let base = match self.mode {
            Mode::Cw => sound
                .iter()
                .map(|k| Complex32::new(k * FULL, 0.0))
                .collect(),
            _ => self.voice(sound),
        };
        let mut raised = Vec::with_capacity(base.len() * UP);
        for x in base {
            raised.push(x * UP as f32);
            raised.resize(raised.len() + UP - 1, Complex32::default());
        }
        self.smooth.process(&raised, output);
    }

    fn voice(&mut self, sound: &[f32]) -> Vec<Complex32> {
        let middle = (VOICE.0 + VOICE.1) / 2.0;
        let step = 2.0 * PI * middle / AUDIO_RATE as f32;
        // Moved down so that the voice lies around zero, filtered, and moved up again: only the upper side is left.
        let start = self.turned;
        let moved: Vec<Complex32> = sound
            .iter()
            .enumerate()
            .map(|(i, x)| Complex32::from_polar(*x * 2.0, -(start + step * i as f32)))
            .collect();
        let mut one_side = Vec::with_capacity(sound.len());
        self.voice.process(&moved, &mut one_side);
        for (i, x) in one_side.iter_mut().enumerate() {
            *x *= Complex32::from_polar(1.0, start + step * i as f32);
        }
        self.turned = (start + step * sound.len() as f32) % (2.0 * PI);

        let soft = |x: Complex32| {
            let size = x.norm();
            if size > 1e-6 {
                x * (size.tanh() / size)
            } else {
                x
            }
        };
        let sent: Vec<Complex32> = match self.mode {
            Mode::Usb => one_side.into_iter().map(|x| soft(x) * FULL).collect(),
            Mode::Lsb => one_side
                .into_iter()
                .map(|x| soft(x).conj() * FULL)
                .collect(),
            Mode::Am => one_side
                .into_iter()
                .map(|x| Complex32::new((1.0 + 0.9 * x.re.tanh()) * FULL / 2.0, 0.0))
                .collect(),
            _ => {
                // 6 dB more per octave above 300 Hz, which the receiver takes back. A tone of 1 kHz stays as it is.
                let keep = (-2.0 * PI * 300.0 / AUDIO_RATE as f32).exp();
                let tone = Complex32::from_polar(keep, -2.0 * PI * 1_000.0 / AUDIO_RATE as f32);
                let gain = 1.0 / (Complex32::new(1.0, 0.0) - tone).norm();
                let turn = 2.0 * PI * self.deviation / AUDIO_RATE as f32;
                let fm = one_side.into_iter().map(|x| {
                    let raised = (x.re - keep * self.last) * gain;
                    self.last = x.re;
                    self.phase = (self.phase + turn * raised.tanh()) % (2.0 * PI);
                    Complex32::from_polar(FULL, self.phase)
                });
                fm.collect()
            }
        };
        let mut inside = Vec::with_capacity(sent.len());
        self.channel.process(&sent, &mut inside);
        inside
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Demodulator, Spectrum, Window, morse};

    fn tone(hz: f32, level: f32) -> Vec<f32> {
        (0..AUDIO_RATE as usize * 2)
            .map(|i| level * (2.0 * PI * (hz * i as f32 / AUDIO_RATE as f32).fract()).sin())
            .collect()
    }

    /// In blocks as they come from a microphone.
    fn send(mode: Mode, width: f64, sound: &[f32]) -> Vec<Complex32> {
        let mut modulator = Modulator::new(mode, width).unwrap();
        let mut signal = Vec::new();
        for block in sound.chunks(777) {
            modulator.process(block, &mut signal);
        }
        assert_eq!(signal.len(), sound.len() * UP);
        signal
    }

    /// Strength of one tone in the last second, and of everything else.
    fn heard(sound: &[f32], hz: f32) -> (f32, f32) {
        let end = &sound[sound.len() - AUDIO_RATE as usize..];
        let turn = |i: usize| -2.0 * PI * (hz * i as f32 / AUDIO_RATE as f32).fract();
        let sum: Complex32 = end
            .iter()
            .enumerate()
            .map(|(i, x)| Complex32::from_polar(*x, turn(i)))
            .sum();
        let own = 2.0 * (sum / end.len() as f32).norm_sqr();
        let all = end.iter().map(|x| x * x).sum::<f32>() / end.len() as f32;
        (own, (all - own).max(0.0))
    }

    #[test]
    fn our_own_receiver_understands_every_mode() {
        for (mode, width) in [
            (Mode::Nfm, 12_500.0),
            (Mode::Nfm, 15_000.0),
            (Mode::Am, 10_000.0),
            (Mode::Usb, 2_700.0),
            (Mode::Lsb, 2_700.0),
        ] {
            let signal = send(mode, width, &tone(1_000.0, 0.3));
            let mut sound = Vec::new();
            Demodulator::new(CHANNEL_RATE, mode).process(&signal, &mut sound);
            let (own, rest) = heard(&sound, 1_000.0);
            assert!(own > 1e-4, "{mode:?} is silent: {own}");
            assert!(rest < own / 100.0, "{mode:?}: {own} against {rest}");
        }
    }

    #[test]
    fn the_other_sideband_is_empty() {
        let signal = send(Mode::Usb, 2_700.0, &tone(1_000.0, 0.5));
        let mut sound = Vec::new();
        Demodulator::new(CHANNEL_RATE, Mode::Usb).process(&signal, &mut sound);
        let right = heard(&sound, 1_000.0).0;
        let power = |hz: f32| {
            let turn = |i: usize| -2.0 * PI * (hz * i as f32 / CHANNEL_RATE as f32).fract();
            let end = &signal[signal.len() - CHANNEL_RATE as usize..];
            let sum: Complex32 = end
                .iter()
                .enumerate()
                .map(|(i, x)| x * Complex32::from_polar(1.0, turn(i)))
                .sum();
            (sum / end.len() as f32).norm_sqr()
        };
        assert!(right > 0.0);
        assert!(power(1_000.0) > 1e4 * power(-1_000.0));
    }

    #[test]
    fn stays_in_its_channel_and_below_full_scale() {
        // Shouting: far too loud, and with many tones.
        let shout: Vec<f32> = [350.0, 900.0, 1_700.0, 2_600.0]
            .iter()
            .map(|hz| tone(*hz, 3.0))
            .reduce(|a, b| a.iter().zip(&b).map(|(x, y)| x + y).collect())
            .unwrap();
        for (mode, width, edge) in [
            (Mode::Nfm, 12_500.0, 9_000.0),
            (Mode::Am, 10_000.0, 7_000.0),
            (Mode::Usb, 2_700.0, 5_000.0),
        ] {
            let signal = send(mode, width, &shout);
            let most = signal.iter().map(|x| x.norm()).fold(0.0, f32::max);
            assert!(most < 1.0, "{mode:?} {most}");
            let size = 4096;
            let mut spectrum = Spectrum::new(CHANNEL_RATE, size, 20.0, Window::BlackmanHarris);
            let mut powers = vec![0.0f32; size];
            spectrum.process(&signal[signal.len() / 2..], |frame| {
                for (sum, db) in powers.iter_mut().zip(frame) {
                    *sum += 10.0f32.powf(db / 10.0);
                }
            });
            let (mut inside, mut outside) = (0.0, 0.0);
            for (i, power) in powers.iter().enumerate() {
                let hz = (i as f32 - size as f32 / 2.0) * CHANNEL_RATE as f32 / size as f32;
                match hz.abs() < edge {
                    true => inside += power,
                    false => outside += power,
                }
            }
            assert!(outside < inside * 1e-5, "{mode:?}: {}", outside / inside);
        }
    }

    #[test]
    fn morse_code_is_heard_at_its_pitch() {
        let mut key = morse::key("TTTTTTTTTTTTTTT", 12.0);
        key.iter_mut().for_each(|k| *k = k.max(0.9));
        let signal = send(Mode::Cw, 500.0, &key);
        let mut sound = Vec::new();
        Demodulator::new(CHANNEL_RATE, Mode::Cw).process(&signal, &mut sound);
        let (own, rest) = heard(&sound, crate::CW_PITCH as f32);
        assert!(own > 1e-4 && rest < own / 10.0, "{own} {rest}");
        assert!(Modulator::new(Mode::Wfm, 180_000.0).is_none());
    }
}
