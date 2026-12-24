// SPDX-License-Identifier: MPL-2.0

use std::f32::consts::TAU;

use num_complex::Complex32;

use crate::{AUDIO_RATE, CHANNEL_RATE, DecimatingFir, lowpass_taps, power_db};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Broadcast FM, mono.
    Wfm,
    /// Narrow FM as used on 2 m and 70 cm.
    Nfm,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Wfm, Mode::Nfm];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Wfm => "WFM",
            Mode::Nfm => "NFM",
        }
    }

    /// Width of the received channel in Hz.
    pub fn bandwidth(self) -> f64 {
        match self {
            Mode::Wfm => 200_000.0,
            Mode::Nfm => 12_500.0,
        }
    }

    /// Usual distance between stations in Hz.
    pub fn step(self) -> f64 {
        match self {
            Mode::Wfm => 100_000.0,
            Mode::Nfm => 12_500.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SquelchState {
    /// Power in the channel, dB relative to full scale.
    pub level_db: f32,
    pub open: bool,
}

/// Receives one channel out of the full bandwidth of the receiver and turns it into audio.
pub struct Demodulator {
    input_rate: f64,
    mode: Mode,
    offset: f64,
    oscillator: Complex32,
    rotation: Complex32,
    channel: DecimatingFir<Complex32>,
    narrow: DecimatingFir<Complex32>,
    audio: DecimatingFir<f32>,
    previous: Complex32,
    deemphasis: f32,
    highpass: f32,
    squelch_db: Option<f32>,
    state: SquelchState,
    gate: f32,
    // Reused between blocks to avoid allocations.
    mixed: Vec<Complex32>,
    wide: Vec<Complex32>,
    slim: Vec<Complex32>,
    detected: Vec<f32>,
}

impl Demodulator {
    /// `input_rate` must be a multiple of [`CHANNEL_RATE`].
    pub fn new(input_rate: u32, mode: Mode) -> Self {
        assert!(
            input_rate > 0 && input_rate.is_multiple_of(CHANNEL_RATE),
            "unsupported sample rate {input_rate}"
        );
        let decimation = input_rate / CHANNEL_RATE;
        let channel_rate = CHANNEL_RATE as f32;
        let audio_decimation = (CHANNEL_RATE / AUDIO_RATE) as usize;
        let audio = match mode {
            // 15 kHz of audio; the stereo pilot at 19 kHz is removed.
            Mode::Wfm => DecimatingFir::new(
                lowpass_taps(channel_rate, 16_800.0, 3_600.0),
                audio_decimation,
            ),
            Mode::Nfm => DecimatingFir::new(lowpass_taps(AUDIO_RATE as f32, 3_600.0, 1_200.0), 1),
        };
        Self {
            input_rate: input_rate as f64,
            mode,
            offset: 0.0,
            oscillator: Complex32::new(1.0, 0.0),
            rotation: Complex32::new(1.0, 0.0),
            channel: DecimatingFir::new(
                lowpass_taps(input_rate as f32, 120_000.0, 40_000.0),
                decimation as usize,
            ),
            narrow: DecimatingFir::new(
                lowpass_taps(channel_rate, 7_000.0, 4_000.0),
                audio_decimation,
            ),
            audio,
            previous: Complex32::default(),
            deemphasis: 0.0,
            highpass: 0.0,
            squelch_db: None,
            state: SquelchState {
                level_db: -150.0,
                open: true,
            },
            gate: 0.0,
            mixed: Vec::new(),
            wide: Vec::new(),
            slim: Vec::new(),
            detected: Vec::new(),
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Where the channel lies relative to the receiver's centre, in Hz.
    pub fn set_offset(&mut self, offset: f64) {
        self.offset = offset;
        let step = -std::f64::consts::TAU * offset / self.input_rate;
        self.rotation = Complex32::new(step.cos() as f32, step.sin() as f32);
    }

    pub fn offset(&self) -> f64 {
        self.offset
    }

    /// Mutes the audio while the channel is weaker than this. `None` keeps it open.
    pub fn set_squelch(&mut self, level_db: Option<f32>) {
        self.squelch_db = level_db;
    }

    pub fn state(&self) -> SquelchState {
        self.state
    }

    /// Demodulates a block and appends mono audio at [`AUDIO_RATE`], roughly within -1..1.
    pub fn process(&mut self, input: &[Complex32], output: &mut Vec<f32>) {
        self.mixed.clear();
        for &x in input {
            self.mixed.push(x * self.oscillator);
            self.oscillator *= self.rotation;
        }
        // Rounding errors would slowly change the amplitude.
        self.oscillator /= self.oscillator.norm();

        self.wide.clear();
        self.channel.process(&self.mixed, &mut self.wide);
        self.slim.clear();
        let (signal, rate, deviation) = match self.mode {
            Mode::Wfm => (&self.wide, CHANNEL_RATE, 75_000.0),
            Mode::Nfm => {
                self.narrow.process(&self.wide, &mut self.slim);
                (&self.slim, AUDIO_RATE, 5_000.0)
            }
        };
        if signal.is_empty() {
            return;
        }

        let power = signal.iter().map(|x| x.norm_sqr()).sum::<f32>() / signal.len() as f32;
        self.state.level_db = power_db(power);
        self.state.open = match self.squelch_db {
            None => true,
            // 3 dB of hysteresis, so a signal at the threshold does not chatter.
            Some(limit) => self.state.level_db > if self.state.open { limit - 3.0 } else { limit },
        };

        let gain = rate as f32 / (TAU * deviation);
        self.detected.clear();
        for &x in signal {
            self.detected.push((x * self.previous.conj()).arg() * gain);
            self.previous = x;
        }

        let start = output.len();
        self.audio.process(&self.detected, output);
        let target = if self.state.open { 1.0 } else { 0.0 };
        // Broadcast FM in Europe is pre-emphasised with 50 us, narrow FM with 6 dB per octave above 300 Hz.
        let (tau, makeup) = match self.mode {
            Mode::Wfm => (50e-6, 1.2),
            Mode::Nfm => (1.0 / (TAU * 300.0), 4.0),
        };
        let smoothing = 1.0 - (-1.0 / (AUDIO_RATE as f32 * tau)).exp();
        // Removes the offset of a mistuned station and, for narrow FM, most of the CTCSS tone.
        let corner = if self.mode == Mode::Wfm { 20.0 } else { 250.0 };
        let dc_smoothing = 1.0 - (-TAU * corner / AUDIO_RATE as f32).exp();
        for sample in &mut output[start..] {
            self.deemphasis += smoothing * (*sample - self.deemphasis);
            let value = self.deemphasis * makeup;
            self.highpass += dc_smoothing * (value - self.highpass);
            // A 5 ms fade instead of a click.
            self.gate += (target - self.gate) * (1.0 / 240.0);
            *sample = (value - self.highpass) * self.gate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A carrier at `offset`, frequency modulated with a sine.
    fn fm(
        rate: u32,
        offset: f64,
        deviation: f64,
        tone: f64,
        seconds: f64,
        amplitude: f32,
    ) -> Vec<Complex32> {
        let mut phase = 0.0f64;
        (0..(rate as f64 * seconds) as usize)
            .map(|i| {
                let audio = (std::f64::consts::TAU * tone * i as f64 / rate as f64).sin();
                phase = (phase
                    + std::f64::consts::TAU * (offset + deviation * audio) / rate as f64)
                    % std::f64::consts::TAU;
                Complex32::from_polar(amplitude, phase as f32)
            })
            .collect()
    }

    /// Amplitude of `tone` in the audio, and the RMS of everything else.
    fn tone(audio: &[f32], tone: f32) -> (f32, f32) {
        let mut sum = Complex32::default();
        for (i, &x) in audio.iter().enumerate() {
            sum += Complex32::from_polar(
                x,
                -TAU * ((tone * i as f32) % AUDIO_RATE as f32) / AUDIO_RATE as f32,
            );
        }
        let amplitude = 2.0 * sum.norm() / audio.len() as f32;
        let total = audio.iter().map(|x| x * x).sum::<f32>() / audio.len() as f32;
        (
            amplitude,
            (total - amplitude * amplitude / 2.0).max(0.0).sqrt(),
        )
    }

    fn receive(demod: &mut Demodulator, input: &[Complex32]) -> Vec<f32> {
        let mut audio = Vec::new();
        for block in input.chunks(19_200) {
            demod.process(block, &mut audio);
        }
        audio
    }

    #[test]
    fn wfm_recovers_the_tone_at_every_rate() {
        for rate in [960_000, 1_920_000, 2_400_000] {
            let mut demod = Demodulator::new(rate, Mode::Wfm);
            demod.set_offset(230_000.0);
            let audio = receive(
                &mut demod,
                &fm(rate, 230_000.0, 50_000.0, 1_000.0, 0.7, 0.5),
            );
            let (amplitude, rest) = tone(&audio[audio.len() - 24_000..], 1_000.0);
            assert!((0.65..0.85).contains(&amplitude), "{rate}: {amplitude}");
            assert!(rest < amplitude * 0.01, "{rate}: distortion {rest}");
        }
    }

    #[test]
    fn nfm_ignores_a_stronger_neighbour() {
        let wanted = fm(960_000, -100_000.0, 2_500.0, 1_000.0, 0.7, 0.05);
        let neighbour = fm(960_000, -75_000.0, 2_500.0, 400.0, 0.7, 0.8);
        let input: Vec<_> = wanted.iter().zip(&neighbour).map(|(a, b)| a + b).collect();
        let mut demod = Demodulator::new(960_000, Mode::Nfm);
        demod.set_offset(-100_000.0);
        let audio = receive(&mut demod, &input);
        let (amplitude, rest) = tone(&audio[audio.len() - 24_000..], 1_000.0);
        assert!((0.3..0.8).contains(&amplitude), "{amplitude}");
        assert!(rest < amplitude * 0.05, "{rest}");
    }

    #[test]
    fn squelch_follows_the_channel_power() {
        let mut demod = Demodulator::new(960_000, Mode::Nfm);
        demod.set_squelch(Some(-40.0));
        receive(&mut demod, &fm(960_000, 0.0, 2_500.0, 1_000.0, 0.2, 0.1));
        assert!(demod.state().open);
        assert!(
            (demod.state().level_db + 20.0).abs() < 0.5,
            "{:?}",
            demod.state()
        );
        let quiet = receive(&mut demod, &fm(960_000, 0.0, 2_500.0, 1_000.0, 0.3, 0.001));
        assert!(!demod.state().open);
        assert!(quiet[quiet.len() - 4_800..].iter().all(|x| x.abs() < 1e-3));
    }
}
