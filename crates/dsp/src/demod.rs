// SPDX-License-Identifier: MPL-2.0

use std::f32::consts::TAU;

use num_complex::Complex32;

use crate::agc::GainControl;
use crate::noise::{Blanker, Reduction};
use crate::notch::Whistles;
use crate::{AUDIO_RATE, Agc, CHANNEL_RATE, DecimatingFir, Notch, lowpass_taps, power_db};

/// Tone in Hz at which Morse code on the tuned frequency is heard.
pub const CW_PITCH: f64 = 700.0;

/// Voice on a sideband starts this far from the frequency, in Hz.
const SIDEBAND_START: f64 = 100.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Broadcast FM, mono.
    Wfm,
    /// Narrow FM as used on 2 m and 70 cm.
    Nfm,
    Am,
    /// Upper sideband.
    Usb,
    /// Lower sideband.
    Lsb,
    /// Morse code, heard at [`CW_PITCH`].
    Cw,
}

impl Mode {
    pub const ALL: [Mode; 6] = [
        Mode::Wfm,
        Mode::Nfm,
        Mode::Am,
        Mode::Usb,
        Mode::Lsb,
        Mode::Cw,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Wfm => "WFM",
            Mode::Nfm => "NFM",
            Mode::Am => "AM",
            Mode::Usb => "USB",
            Mode::Lsb => "LSB",
            Mode::Cw => "CW",
        }
    }

    /// Width of the received channel in Hz.
    pub fn bandwidth(self) -> f64 {
        match self {
            Mode::Wfm => 200_000.0,
            Mode::Nfm => 12_500.0,
            Mode::Am => 10_000.0,
            // Only one side is used, but it may be either.
            Mode::Usb | Mode::Lsb => 6_000.0,
            Mode::Cw => 2_000.0,
        }
    }

    /// Usual distance between stations in Hz.
    pub fn step(self) -> f64 {
        match self {
            Mode::Wfm => 100_000.0,
            Mode::Nfm => 12_500.0,
            Mode::Am => 5_000.0,
            Mode::Usb | Mode::Lsb => 100.0,
            Mode::Cw => 10.0,
        }
    }

    /// Usual width of the filter in Hz.
    fn width(self) -> f64 {
        match self {
            Mode::Wfm => 180_000.0,
            Mode::Nfm => 15_000.0,
            Mode::Am => 10_000.0,
            Mode::Usb | Mode::Lsb => 2_700.0,
            Mode::Cw => 500.0,
        }
    }

    fn is_fm(self) -> bool {
        matches!(self, Mode::Wfm | Mode::Nfm)
    }

    /// Rate at which the channel is filtered, and how wide the edges of the filter are, in Hz.
    fn filter(self) -> (u32, f32) {
        match self {
            Mode::Wfm => (CHANNEL_RATE, 20_000.0),
            Mode::Nfm => (AUDIO_RATE, 2_500.0),
            Mode::Am => (AUDIO_RATE, 600.0),
            Mode::Usb | Mode::Lsb => (AUDIO_RATE, 250.0),
            Mode::Cw => (AUDIO_RATE, 150.0),
        }
    }

    /// Lowest and highest frequency that passes a filter of this width, relative to the tuned one.
    fn passband(self, width: f64) -> (f64, f64) {
        match self {
            Mode::Usb => (SIDEBAND_START, width.max(2.0 * SIDEBAND_START)),
            Mode::Lsb => (-width.max(2.0 * SIDEBAND_START), -SIDEBAND_START),
            // Below, the tones would turn around at zero and be heard twice.
            Mode::Cw => ((-width / 2.0).max(50.0 - CW_PITCH), width / 2.0),
            Mode::Wfm | Mode::Nfm | Mode::Am => (-width / 2.0, width / 2.0),
        }
    }
}

/// What is done to the signal besides demodulating it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Processing {
    /// Width of the filter in Hz; `None` is the usual one of the mode. A sideband is counted from its frequency.
    pub width: Option<f64>,
    /// Not used for FM, whose loudness does not depend on the strength of the signal.
    pub agc: Agc,
    /// By how many dB steady hiss is lowered at most.
    pub reduction_db: Option<f32>,
    /// Removes pulses that are this many times as strong as the rest.
    pub blanker: Option<f32>,
    /// [`Notch::Auto`] is not used for CW, where the whistle is the signal.
    pub notch: Option<Notch>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SquelchState {
    /// Power in the channel, dB relative to full scale.
    pub level_db: f32,
    pub open: bool,
}

/// Moves a signal to another frequency.
struct Shift {
    now: Complex32,
    step: Complex32,
}

impl Shift {
    fn new(hz: f64, rate: f64) -> Self {
        let mut shift = Self {
            now: Complex32::new(1.0, 0.0),
            step: Complex32::default(),
        };
        shift.set(hz, rate);
        shift
    }

    fn set(&mut self, hz: f64, rate: f64) {
        let step = std::f64::consts::TAU * hz / rate;
        self.step = Complex32::new(step.cos() as f32, step.sin() as f32);
    }

    fn apply(&mut self, x: Complex32) -> Complex32 {
        let y = x * self.now;
        self.now *= self.step;
        y
    }

    /// Rounding errors would slowly change the amplitude.
    fn correct(&mut self) {
        self.now /= self.now.norm();
    }
}

/// Receives one channel out of the full bandwidth of the receiver and turns it into audio.
pub struct Demodulator {
    input_rate: f64,
    mode: Mode,
    processing: Processing,
    offset: f64,
    tuning: Shift,
    channel: DecimatingFir<Complex32>,
    narrow: DecimatingFir<Complex32>,
    /// Puts the middle of the passband to zero, where `select` filters it, and `back` to where it is heard.
    center: Shift,
    select: DecimatingFir<Complex32>,
    back: Shift,
    audio: DecimatingFir<f32>,
    previous: Complex32,
    carrier: f32,
    deemphasis: f32,
    highpass: f32,
    blanker: Option<Blanker>,
    whistles: Option<Whistles>,
    reduction: Option<Reduction>,
    gain: GainControl,
    squelch_db: Option<f32>,
    state: SquelchState,
    /// Samples for which the squelch still stays open.
    tail: usize,
    gate: f32,
    // Reused between blocks to avoid allocations.
    mixed: Vec<Complex32>,
    wide: Vec<Complex32>,
    slim: Vec<Complex32>,
    signal: Vec<Complex32>,
    detected: Vec<f32>,
    strength: Vec<f32>,
    plain: Vec<f32>,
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
            _ => DecimatingFir::new(lowpass_taps(AUDIO_RATE as f32, 3_600.0, 1_200.0), 1),
        };
        let mut demod = Self {
            input_rate: input_rate as f64,
            mode,
            processing: Processing::default(),
            offset: 0.0,
            tuning: Shift::new(0.0, input_rate as f64),
            channel: DecimatingFir::new(
                lowpass_taps(input_rate as f32, 120_000.0, 40_000.0),
                decimation as usize,
            ),
            // Leaves 16 kHz to each side, enough for the widest filter.
            narrow: DecimatingFir::new(
                lowpass_taps(channel_rate, 20_000.0, 8_000.0),
                audio_decimation,
            ),
            center: Shift::new(0.0, AUDIO_RATE as f64),
            select: DecimatingFir::new(Self::select_taps(mode, mode.width()), 1),
            back: Shift::new(0.0, AUDIO_RATE as f64),
            audio,
            previous: Complex32::default(),
            carrier: 0.0,
            deemphasis: 0.0,
            highpass: 0.0,
            blanker: None,
            whistles: None,
            reduction: None,
            gain: GainControl::new(),
            squelch_db: None,
            state: SquelchState {
                level_db: -150.0,
                open: true,
            },
            tail: 0,
            gate: 0.0,
            mixed: Vec::new(),
            wide: Vec::new(),
            slim: Vec::new(),
            signal: Vec::new(),
            detected: Vec::new(),
            strength: Vec::new(),
            plain: Vec::new(),
        };
        demod.set_width(mode.width());
        demod
    }

    /// The number of taps depends only on the mode, so the width can change while it plays.
    fn select_taps(mode: Mode, width: f64) -> Vec<f32> {
        let (rate, transition) = mode.filter();
        let (low, high) = mode.passband(width);
        let cutoff = ((high - low) / 2.0).clamp(25.0, rate as f64 / 2.0);
        lowpass_taps(rate as f32, cutoff as f32, transition)
    }

    fn set_width(&mut self, width: f64) {
        let (low, high) = self.mode.passband(width);
        let middle = (low + high) / 2.0;
        let heard = match self.mode {
            Mode::Cw => middle + CW_PITCH,
            _ => middle,
        };
        self.center.set(-middle, AUDIO_RATE as f64);
        self.back.set(heard, AUDIO_RATE as f64);
        self.select.set_taps(Self::select_taps(self.mode, width));
    }

    /// The sound of the last block before squelch, gain and what is done against noise and whistles: for pictures and
    /// data, which that would damage. Empty in WFM and CW.
    pub fn plain(&self) -> &[f32] {
        &self.plain
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Where the channel lies relative to the receiver's centre, in Hz.
    pub fn set_offset(&mut self, offset: f64) {
        self.offset = offset;
        self.tuning.set(-offset, self.input_rate);
    }

    pub fn offset(&self) -> f64 {
        self.offset
    }

    /// Mutes the audio while the channel is weaker than this. `None` keeps it open.
    pub fn set_squelch(&mut self, level_db: Option<f32>) {
        self.squelch_db = level_db;
    }

    pub fn set_processing(&mut self, new: Processing) {
        if new.width != self.processing.width {
            self.set_width(new.width.unwrap_or(self.mode.width()));
        }
        self.gain.set_speed(new.agc);
        self.processing = new;
    }

    pub fn state(&self) -> SquelchState {
        self.state
    }

    /// Demodulates a block and appends mono audio at [`AUDIO_RATE`], roughly within -1..1.
    pub fn process(&mut self, input: &[Complex32], output: &mut Vec<f32>) {
        self.plain.clear();
        self.mixed.clear();
        self.mixed
            .extend(input.iter().map(|x| self.tuning.apply(*x)));
        self.tuning.correct();

        self.wide.clear();
        self.channel.process(&self.mixed, &mut self.wide);
        match self.processing.blanker {
            Some(limit) => self
                .blanker
                .get_or_insert_with(Blanker::new)
                .process(&mut self.wide, limit),
            None => self.blanker = None,
        }
        self.signal.clear();
        if self.mode == Mode::Wfm {
            self.select.process(&self.wide, &mut self.signal);
        } else {
            self.slim.clear();
            self.narrow.process(&self.wide, &mut self.slim);
            for x in &mut self.slim {
                *x = self.center.apply(*x);
            }
            self.center.correct();
            self.select.process(&self.slim, &mut self.signal);
        }
        if self.signal.is_empty() {
            return;
        }
        self.update_squelch();

        let start = output.len();
        self.detect(output);
        let audio = &mut output[start..];
        if !matches!(self.mode, Mode::Wfm | Mode::Cw) {
            self.plain.extend_from_slice(audio);
        }
        match self.processing.notch {
            Some(notch) if self.mode != Mode::Cw || notch != Notch::Auto => self
                .whistles
                .get_or_insert_with(Whistles::new)
                .process(audio, notch),
            _ => self.whistles = None,
        }
        // The gain follows the signal as it is, else it would bring back the noise that the reduction removes.
        let gain = !self.mode.is_fm();
        if self.mode == Mode::Am {
            self.gain.follow(self.strength.iter().copied());
        } else if gain {
            self.gain.follow(audio.iter().map(|x| x.abs()));
        }
        match self.processing.reduction_db {
            Some(depth) => self
                .reduction
                .get_or_insert_with(Reduction::new)
                .process(audio, depth),
            None => self.reduction = None,
        }
        if gain {
            self.gain.apply(audio);
        }
        let target = if self.state.open { 1.0 } else { 0.0 };
        for sample in audio {
            // A 5 ms fade instead of a click.
            self.gate += (target - self.gate) * (1.0 / 240.0);
            *sample *= self.gate;
        }
    }

    fn update_squelch(&mut self) {
        let power = self.signal.iter().map(|x| x.norm_sqr()).sum::<f32>();
        let count = self.signal.len();
        self.state.level_db = power_db(power / count as f32);
        self.state.open = match self.squelch_db {
            None => true,
            // 3 dB of hysteresis, so a signal at the threshold does not chatter.
            Some(limit)
                if self.state.level_db > if self.state.open { limit - 3.0 } else { limit } =>
            {
                // Without a carrier nothing is sent between words and characters.
                self.tail = match self.mode {
                    Mode::Usb | Mode::Lsb | Mode::Cw => AUDIO_RATE as usize * 7 / 10,
                    _ => 0,
                };
                true
            }
            Some(_) => {
                self.tail = self.tail.saturating_sub(count);
                self.tail > 0
            }
        };
    }

    /// Turns the filtered signal into sound and appends it.
    fn detect(&mut self, output: &mut Vec<f32>) {
        let start = output.len();
        // Broadcast FM in Europe is pre-emphasised with 50 us, narrow FM with 6 dB per octave above 300 Hz.
        // The high-pass removes the offset of a mistuned station and, for narrow FM, most of the CTCSS tone.
        let (deviation, tau, makeup, corner) = match self.mode {
            Mode::Wfm => (75_000.0, 50e-6, 1.2, 20.0),
            Mode::Nfm => (5_000.0, 1.0 / (TAU * 300.0), 4.0, 250.0),
            Mode::Am => {
                self.strength.clear();
                for x in &self.signal {
                    let level = x.norm();
                    // The carrier, without the voice on it.
                    self.carrier += (level - self.carrier) * (1.0 / 144.0);
                    self.strength.push(self.carrier);
                    self.highpass += (level - self.highpass) * (TAU * 50.0 / AUDIO_RATE as f32);
                    output.push(level - self.highpass);
                }
                return;
            }
            Mode::Usb | Mode::Lsb | Mode::Cw => {
                output.extend(self.signal.iter().map(|x| self.back.apply(*x).re));
                self.back.correct();
                return;
            }
        };
        let gain = self.mode.filter().0 as f32 / (TAU * deviation);
        self.detected.clear();
        for &x in &self.signal {
            self.detected.push((x * self.previous.conj()).arg() * gain);
            self.previous = x;
        }
        self.audio.process(&self.detected, output);
        let smoothing = 1.0 - (-1.0 / (AUDIO_RATE as f32 * tau)).exp();
        let dc_smoothing = 1.0 - (-TAU * corner / AUDIO_RATE as f32).exp();
        for sample in &mut output[start..] {
            self.deemphasis += smoothing * (*sample - self.deemphasis);
            let value = self.deemphasis * makeup;
            self.highpass += dc_smoothing * (value - self.highpass);
            *sample = value - self.highpass;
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

    const RATE: u32 = 960_000;

    /// A carrier `offset` Hz beside the middle.
    fn carrier(offset: f64, seconds: f64, amplitude: f32) -> Vec<Complex32> {
        fm(RATE, offset, 0.0, 0.0, seconds, amplitude)
    }

    fn add(a: &[Complex32], b: &[Complex32]) -> Vec<Complex32> {
        a.iter().zip(b).map(|(a, b)| a + b).collect()
    }

    /// The same noise in every run, with this average power.
    fn noise(count: usize, power: f32) -> Vec<Complex32> {
        let mut state = 0x1234_5678_9abc_def1u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1u64 << 24) as f32
        };
        (0..count)
            .map(|_| {
                let length = (-(1.0 - random()).max(1e-9).ln() * power).sqrt();
                Complex32::from_polar(length, TAU * random())
            })
            .collect()
    }

    fn with(mode: Mode, processing: Processing) -> Demodulator {
        let mut demod = Demodulator::new(RATE, mode);
        demod.set_processing(processing);
        demod
    }

    fn rms(audio: &[f32]) -> f32 {
        (audio.iter().map(|x| x * x).sum::<f32>() / audio.len() as f32).sqrt()
    }

    fn db(ratio: f32) -> f32 {
        20.0 * ratio.max(1e-9).log10()
    }

    fn end(audio: &[f32]) -> &[f32] {
        &audio[audio.len() - 24_000..]
    }

    #[test]
    fn am_recovers_the_voice_at_any_strength() {
        for strength in [0.5, 0.005] {
            let input: Vec<_> = carrier(200_000.0, 1.0, strength)
                .into_iter()
                .enumerate()
                .map(|(i, x)| x * (1.0 + 0.8 * (TAU * (i % 960) as f32 / 960.0).sin()))
                .collect();
            let mut demod = Demodulator::new(RATE, Mode::Am);
            demod.set_offset(200_000.0);
            let audio = receive(&mut demod, &input);
            let (amplitude, rest) = tone(end(&audio), 1_000.0);
            assert!(
                (0.3..0.5).contains(&amplitude),
                "{strength}: {amplitude}, the gain makes both equally loud"
            );
            assert!(rest < amplitude * 0.03, "{strength}: {rest}");
        }
    }

    #[test]
    fn a_sideband_is_heard_without_the_other_one() {
        for (mode, side) in [(Mode::Usb, 1.0), (Mode::Lsb, -1.0)] {
            let mut demod = with(
                mode,
                Processing {
                    agc: Agc::Off,
                    ..Default::default()
                },
            );
            demod.set_offset(-150_000.0);
            let wanted = carrier(-150_000.0 + side * 1_000.0, 1.0, 0.005);
            let other = carrier(-150_000.0 - side * 700.0, 1.0, 0.005);
            let audio = receive(&mut demod, &add(&wanted, &other));
            let [wanted, other] = [1_000.0, 700.0].map(|hz| tone(end(&audio), hz).0);
            assert!((0.45..0.55).contains(&wanted), "{mode:?}: {wanted}");
            assert!(db(other / wanted) < -60.0, "{mode:?}: {other}");
        }
    }

    #[test]
    fn morse_code_is_heard_at_its_pitch() {
        let mut demod = Demodulator::new(RATE, Mode::Cw);
        demod.set_offset(50_000.0);
        let neighbour = carrier(50_600.0, 1.0, 0.1);
        let audio = receive(&mut demod, &add(&carrier(50_000.0, 1.0, 0.1), &neighbour));
        let [wanted, other] = [0.0, 600.0].map(|hz| tone(end(&audio), CW_PITCH as f32 + hz).0);
        assert!((0.4..0.55).contains(&wanted), "{wanted}");
        assert!(db(other / wanted) < -60.0, "{other}");
    }

    #[test]
    fn the_width_decides_what_is_heard() {
        // A neighbour outside of the narrow filter and inside of the wide one.
        for (mode, narrow, wide, at) in [
            (Mode::Am, 5_000.0, 10_000.0, 3_500.0),
            (Mode::Usb, 1_800.0, 3_000.0, 2_400.0),
            (Mode::Lsb, 1_800.0, 3_000.0, -2_400.0),
            (Mode::Cw, 200.0, 1_000.0, 350.0),
            (Mode::Nfm, 6_000.0, 25_000.0, 8_000.0),
            (Mode::Wfm, 100_000.0, 200_000.0, 80_000.0),
        ] {
            let level = |width: f64| {
                let mut demod = with(
                    mode,
                    Processing {
                        width: Some(width),
                        ..Default::default()
                    },
                );
                receive(&mut demod, &carrier(at, 0.3, 0.1));
                demod.state().level_db
            };
            assert!((level(wide) + 20.0).abs() < 0.5, "{mode:?}");
            assert!(level(narrow) < -70.0, "{mode:?}: {}", level(narrow));
        }
    }

    #[test]
    fn the_width_changes_without_a_click() {
        let mut demod = Demodulator::new(RATE, Mode::Am);
        let input: Vec<_> = carrier(0.0, 1.0, 0.1)
            .into_iter()
            .enumerate()
            .map(|(i, x)| x * (1.0 + 0.5 * (TAU * (i % 960) as f32 / 960.0).sin()))
            .collect();
        let mut audio = Vec::new();
        for (i, block) in input.chunks(19_200).enumerate() {
            demod.set_processing(Processing {
                width: Some(6_000.0 + (i % 5) as f64 * 1_000.0),
                ..Default::default()
            });
            demod.process(block, &mut audio);
        }
        let (amplitude, rest) = tone(end(&audio), 1_000.0);
        assert!(rest < amplitude * 0.02, "{amplitude} {rest}");
    }

    #[test]
    fn the_gain_falls_at_once_and_rises_as_chosen() {
        // Strong for half a second, then 40 dB weaker.
        let mut input = carrier(1_000.0, 0.5, 0.5);
        input.extend(carrier(1_000.0, 2.5, 0.005));
        let after = |agc: Agc, seconds: f32| {
            let mut demod = with(
                Mode::Usb,
                Processing {
                    agc,
                    ..Default::default()
                },
            );
            let audio = receive(&mut demod, &input);
            let loudest = audio.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(loudest < 0.75, "{agc:?}: starts with {loudest}");
            let at = ((0.5 + seconds) * AUDIO_RATE as f32) as usize;
            rms(&audio[at..at + 2_400]) * 2f32.sqrt()
        };
        assert!(after(Agc::Fast, 0.7) > 0.4);
        assert!(after(Agc::Medium, 0.7) < 0.1);
        assert!(after(Agc::Medium, 2.4) > 0.3);
        assert!(after(Agc::Slow, 2.0) < 0.05);
    }

    #[test]
    fn without_agc_weak_signals_stay_weak_and_strong_ones_do_not_hurt() {
        for (strength, expected) in [(0.0005, 0.05), (0.002, 0.2), (0.05, 0.5), (0.9, 0.5)] {
            for mode in [Mode::Usb, Mode::Cw] {
                let mut demod = with(
                    mode,
                    Processing {
                        agc: Agc::Off,
                        ..Default::default()
                    },
                );
                let at = if mode == Mode::Usb { 1_000.0 } else { 0.0 };
                // It begins in the middle of silence, where the gain is highest.
                let mut input = carrier(at, 0.5, 0.0);
                input.extend(carrier(at, 1.0, strength));
                let audio = receive(&mut demod, &input);
                let loudest = audio.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                assert!(loudest < expected * 1.3, "{mode:?} {strength}: {loudest}");
                let level = rms(end(&audio)) * 2f32.sqrt();
                assert!(
                    (level / expected - 1.0).abs() < 0.12,
                    "{mode:?} {strength}: {level}"
                );
            }
        }
    }

    #[test]
    fn the_blanker_removes_pulses() {
        let quality = |blanker: Option<f32>, pulses: bool| {
            let mut input = carrier(1_000.0, 1.0, 0.01);
            // 100 pulses a second, 40 dB stronger.
            for i in (0..input.len() - 5).step_by(9_600).filter(|_| pulses) {
                input[i..i + 3].fill(Complex32::new(1.0, 0.0));
            }
            let mut demod = with(
                Mode::Usb,
                Processing {
                    blanker,
                    ..Default::default()
                },
            );
            let audio = receive(&mut demod, &input);
            let (amplitude, rest) = tone(end(&audio), 1_000.0);
            db(amplitude / rest)
        };
        let (without, with) = (quality(None, true), quality(Some(5.0), true));
        assert!(with > without + 15.0, "{without} {with}");
        assert!(quality(Some(5.0), false) > 45.0, "leaves a clean signal");
    }

    #[test]
    fn the_reduction_lowers_noise_and_keeps_the_signal() {
        let count = RATE as usize * 4;
        let hiss = noise(count, 1e-3);
        // On for 0.2 s, off for 0.2 s, like speech.
        let words = |i: usize| (i / (RATE as usize / 5)).is_multiple_of(2);
        let input: Vec<_> = carrier(1_000.0, 4.0, 0.02)
            .into_iter()
            .zip(&hiss)
            .enumerate()
            .map(|(i, (x, n))| if words(i) { x + n } else { *n })
            .collect();
        let levels = |reduction_db: Option<f32>, delay: usize| {
            let mut demod = with(
                Mode::Usb,
                Processing {
                    agc: Agc::Off,
                    reduction_db,
                    ..Default::default()
                },
            );
            let audio = receive(&mut demod, &input);
            // The middle of a word and of a pause, in the fourth second.
            let part = |from: f32| {
                let from = (from * AUDIO_RATE as f32) as usize + delay;
                rms(&audio[from..from + 4_800])
            };
            (part(3.25), part(3.45))
        };
        let (voice, pause) = levels(None, 1_000);
        let (voice_after, pause_after) = levels(Some(15.0), 2_000);
        let (kept, removed) = (db(voice_after / voice), db(pause_after / pause));
        assert!(kept > -3.0, "voice {kept}");
        assert!((-16.0..-10.0).contains(&removed), "noise {removed}");
    }

    #[test]
    fn the_notch_removes_whistles() {
        // Something like a voice: a tone that is somewhere else every 50 ms.
        let voice: Vec<_> = (0..RATE as usize * 2)
            .scan(0.0f32, |phase, i| {
                let hz = 400.0 + 170.0 * ((i / 48_000 * 7) % 11) as f32;
                *phase = (*phase + TAU * hz / RATE as f32) % TAU;
                Some(Complex32::from_polar(0.02, *phase))
            })
            .collect();
        let whistle = carrier(1_234.0, 2.0, 0.05);
        let input = add(&add(&voice, &whistle), &carrier(2_000.0, 2.0, 0.03));
        let level = |mode: Mode, notch: Option<Notch>, input: &[Complex32]| {
            let mut demod = with(
                mode,
                Processing {
                    agc: Agc::Off,
                    notch,
                    ..Default::default()
                },
            );
            let audio = receive(&mut demod, input);
            let whistles = [1_234.0, 2_000.0].map(|hz| tone(end(&audio), hz).0);
            (whistles, rms(end(&audio)))
        };
        let (before, _) = level(Mode::Usb, None, &input);
        let (found, _) = level(Mode::Usb, Some(Notch::Auto), &input);
        for i in 0..2 {
            assert!(db(found[i] / before[i]) < -20.0, "{before:?} {found:?}");
        }
        let (chosen, _) = level(Mode::Usb, Some(Notch::At(1_234.0)), &input);
        assert!(db(chosen[0] / before[0]) < -20.0, "{chosen:?}");
        assert!(db(chosen[1] / before[1]) > -1.0, "{chosen:?}");

        // Without whistles the voice stays as it was.
        let (_, all) = level(Mode::Usb, None, &voice);
        let (_, kept) = level(Mode::Usb, Some(Notch::Auto), &voice);
        assert!(db(kept / all) > -0.5, "{}", db(kept / all));
        // Morse code is a whistle too.
        let code = carrier(0.0, 2.0, 0.05);
        let (_, all) = level(Mode::Cw, None, &code);
        let (_, kept) = level(Mode::Cw, Some(Notch::Auto), &code);
        assert!(db(kept / all) > -0.1);
    }

    #[test]
    fn the_squelch_stays_open_between_words() {
        let mut demod = Demodulator::new(RATE, Mode::Usb);
        demod.set_squelch(Some(-40.0));
        receive(&mut demod, &carrier(1_000.0, 0.3, 0.1));
        assert!(demod.state().open);
        receive(&mut demod, &carrier(1_000.0, 0.4, 0.001));
        assert!(demod.state().open);
        receive(&mut demod, &carrier(1_000.0, 0.5, 0.001));
        assert!(!demod.state().open);
    }
}
