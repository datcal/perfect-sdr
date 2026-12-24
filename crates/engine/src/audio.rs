// SPDX-License-Identifier: MPL-2.0

//! Audio output.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use perfect_sdr_dsp::AUDIO_RATE;
use rtrb::{Consumer, Producer, RingBuffer};

/// Demodulated mono audio at [`AUDIO_RATE`], written by the engine.
pub type AudioReceiver = rtrb::Consumer<f32>;

/// How much audio is kept in reserve against network jitter.
const TARGET_FILL: usize = AUDIO_RATE as usize * 3 / 10;

/// Where a radio is heard. With one radio in each ear, two can be followed at once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ear {
    Both,
    Left,
    Right,
}

/// Changes the [`Ear`] of a radio while it plays.
#[derive(Clone)]
pub struct Side(Arc<AtomicU8>);

impl Side {
    fn new() -> Self {
        Self(Arc::new(AtomicU8::new(Ear::Both as u8)))
    }

    pub fn set(&self, ear: Ear) {
        self.0.store(ear as u8, Ordering::Relaxed);
    }

    /// Whether the radio is heard on this channel. A single speaker plays everything.
    fn plays(ear: u8, channel: usize, channels: usize) -> bool {
        channels < 2
            || match channel {
                0 => ear != Ear::Right as u8,
                1 => ear != Ear::Left as u8,
                _ => ear == Ear::Both as u8,
            }
    }
}

/// Reads the audio of one radio at the speed of the sound card.
///
/// The receiver and the sound card have separate clocks, so one is always slightly faster. The playback speed
/// follows the fill level by up to 0.5 %, which keeps the buffer from running empty or full.
pub struct Playback {
    input: AudioReceiver,
    side: Side,
    ratio: f64,
    position: f64,
    from: f32,
    to: f32,
    playing: bool,
}

impl Playback {
    pub fn new(input: AudioReceiver, output_rate: u32) -> Self {
        Self {
            input,
            side: Side::new(),
            ratio: AUDIO_RATE as f64 / output_rate as f64,
            position: 0.0,
            from: 0.0,
            to: 0.0,
            playing: false,
        }
    }

    /// The radio is gone and everything it left has been played.
    fn finished(&self) -> bool {
        self.input.is_abandoned() && !self.playing && self.from.abs() < 1e-3
    }

    /// Adds the audio to `output`, which has frames of `channels` samples each.
    pub fn mix_into(&mut self, output: &mut [f32], channels: usize) {
        let fill = self.input.slots();
        if !self.playing && fill >= TARGET_FILL {
            self.playing = true;
        }
        let error = (fill as f64 / TARGET_FILL as f64 - 1.0).clamp(-1.0, 1.0);
        let step = self.ratio * (1.0 + 0.005 * error);
        let ear = self.side.0.load(Ordering::Relaxed);
        for frame in output.chunks_mut(channels) {
            if self.playing {
                self.position += step;
                while self.position >= 1.0 {
                    self.position -= 1.0;
                    self.from = self.to;
                    match self.input.pop() {
                        Ok(sample) => self.to = sample,
                        // Empty: fade out and wait until there is a reserve again.
                        Err(_) => self.playing = false,
                    }
                }
            }
            if !self.playing {
                self.from *= 0.99;
                self.to = self.from;
            }
            let sample = self.from + (self.to - self.from) * self.position as f32;
            for (channel, x) in frame.iter_mut().enumerate() {
                if Side::plays(ear, channel, channels) {
                    *x += sample;
                }
            }
        }
    }
}

/// Plays any number of radios together. Each keeps its own reserve and its own speed.
struct Mixer {
    joining: Receiver<Playback>,
    radios: Vec<Playback>,
    taps: Receiver<Producer<f32>>,
    tap: Option<Producer<f32>>,
}

/// What the sound card gets, with all radios, volumes and sides, as pairs of left and right.
pub struct Recording {
    samples: Consumer<f32>,
    pub rate: u32,
}

impl Recording {
    /// Everything, once it is complete, or what there is if the sound has ended.
    pub fn take(&mut self) -> Option<Vec<[f32; 2]>> {
        let ready = self.samples.slots();
        if ready < self.samples.buffer().capacity() && !self.samples.is_abandoned() {
            return None;
        }
        let chunk = self.samples.read_chunk(ready).ok()?;
        let all: Vec<f32> = chunk.into_iter().collect();
        Some(all.chunks_exact(2).map(|c| [c[0], c[1]]).collect())
    }
}

impl Mixer {
    fn fill(&mut self, output: &mut [f32], channels: usize) {
        self.radios.extend(self.joining.try_iter());
        output.fill(0.0);
        for radio in &mut self.radios {
            radio.mix_into(output, channels);
        }
        output.iter_mut().for_each(|x| *x = x.clamp(-1.0, 1.0));
        self.radios.retain(|radio| !radio.finished());
        self.copy(output, channels);
    }
}

impl Mixer {
    /// Hands the sound to whoever records it, until the recording is full.
    fn copy(&mut self, output: &[f32], channels: usize) {
        self.tap = self.taps.try_iter().last().or(self.tap.take());
        let Some(tap) = &mut self.tap else { return };
        for frame in output.chunks_exact(channels) {
            if tap.slots() < 2 {
                break;
            }
            let _ = tap.push(frame[0]);
            let _ = tap.push(frame[1.min(channels - 1)]);
        }
        if tap.slots() < 2 || tap.is_abandoned() {
            self.tap = None;
        }
    }
}

/// Plays on the default output device until dropped.
///
/// One output serves all radios: [`AudioOutput::add`] each engine's audio. A radio leaves when its engine is dropped.
pub struct AudioOutput {
    join: Sender<Playback>,
    tap: Sender<Producer<f32>>,
    rate: u32,
    _stream: cpal::Stream,
}

impl AudioOutput {
    pub fn start() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no audio output device")?;
        let config = device
            .default_output_config()
            .map_err(|e| e.to_string())?
            .config();
        let channels = config.channels as usize;
        let rate = config.sample_rate;
        let (join, joining) = channel();
        let (tap, taps) = channel();
        let mut mixer = Mixer {
            joining,
            radios: Vec::new(),
            taps,
            tap: None,
        };
        let stream = device
            .build_output_stream(
                config,
                move |output: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    mixer.fill(output, channels)
                },
                |e| eprintln!("audio: {e}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            join,
            tap,
            rate,
            _stream: stream,
        })
    }

    /// Plays this radio too, in both ears until the returned [`Side`] says otherwise.
    pub fn add(&self, radio: AudioReceiver) -> Side {
        let playback = Playback::new(radio, self.rate);
        let side = playback.side.clone();
        // Fails only if the sound card is gone, which the stream reports itself.
        let _ = self.join.send(playback);
        side
    }

    /// Records what the sound card gets from now on. A new recording ends the one before.
    pub fn record(&self, seconds: f32) -> Recording {
        let frames = (seconds.clamp(0.1, 120.0) * self.rate as f32) as usize;
        let (tap, samples) = RingBuffer::new(frames * 2);
        let _ = self.tap.send(tap);
        Recording {
            samples,
            rate: self.rate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sound card runs 0.2 % fast; the buffer must neither run empty nor overflow.
    #[test]
    fn follows_the_clock_of_the_receiver() {
        let (mut tx, rx) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
        let mut playback = Playback::new(rx, 44_100);
        let mut out = vec![0.0; 2 * 442];
        let (mut lowest, mut silent) = (usize::MAX, 0);
        for round in 0..6000 {
            for _ in 0..480 {
                tx.push(0.5).expect("overflow");
            }
            out.fill(0.0);
            playback.mix_into(&mut out, 2);
            if round > 100 {
                lowest = lowest.min(AUDIO_RATE as usize - tx.slots());
                silent += out.iter().filter(|x| (**x - 0.5).abs() > 1e-3).count();
            }
        }
        assert_eq!(silent, 0);
        assert!(lowest > TARGET_FILL / 3, "{lowest}");
    }

    #[test]
    fn plays_two_radios_in_different_ears() {
        let (join, joining) = channel();
        let (tap, taps) = channel();
        let mut mixer = Mixer {
            joining,
            radios: Vec::new(),
            taps,
            tap: None,
        };
        let mut inputs = Vec::new();
        for (level, ear) in [(0.25, Ear::Left), (0.5, Ear::Right)] {
            let (mut tx, rx) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
            (0..AUDIO_RATE / 2).for_each(|_| tx.push(level).unwrap());
            let playback = Playback::new(rx, AUDIO_RATE);
            playback.side.set(ear);
            join.send(playback).unwrap();
            inputs.push(tx);
        }
        let mut out = vec![0.0; 960];
        mixer.fill(&mut out, 2);
        assert!((out[900] - 0.25).abs() < 1e-3, "{}", out[900]);
        assert!((out[901] - 0.5).abs() < 1e-3, "{}", out[901]);

        let (producer, samples) = RingBuffer::new(2 * 600);
        tap.send(producer).unwrap();
        let mut recording = Recording {
            samples,
            rate: AUDIO_RATE,
        };
        mixer.fill(&mut out, 2);
        assert!(recording.take().is_none(), "not complete yet");
        mixer.fill(&mut out, 2);
        assert!(mixer.tap.is_none(), "stops when it is full");
        let sound = recording.take().unwrap();
        assert_eq!(sound.len(), 600);
        assert!((sound[599][0] - 0.25).abs() < 1e-3 && (sound[599][1] - 0.5).abs() < 1e-3);

        mixer.fill(&mut out, 1);
        assert!((out[900] - 0.75).abs() < 1e-3, "one speaker plays both");
    }

    #[test]
    fn mixes_radios_that_come_and_go() {
        let (join, joining) = channel();
        let (_tap, taps) = channel();
        let mut mixer = Mixer {
            joining,
            radios: Vec::new(),
            taps,
            tap: None,
        };
        let radio = |level: f32| {
            let (mut tx, rx) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
            (0..AUDIO_RATE / 2).for_each(|_| tx.push(level).unwrap());
            join.send(Playback::new(rx, AUDIO_RATE)).unwrap();
            tx
        };
        let mut out = vec![0.0; 960];
        let _first = radio(0.25);
        mixer.fill(&mut out, 2);
        assert!((out[900] - 0.25).abs() < 1e-3, "{}", out[900]);
        let second = radio(0.5);
        mixer.fill(&mut out, 2);
        assert!((out[900] - 0.75).abs() < 1e-3, "{}", out[900]);
        let third = radio(0.9);
        mixer.fill(&mut out, 2);
        assert_eq!(out[900], 1.0, "limited");
        // Both leave, play what they had left, and are removed; the first one keeps its place.
        drop((second, third));
        for _ in 0..70 {
            mixer.fill(&mut out, 2);
        }
        assert_eq!(mixer.radios.len(), 1);
    }
}
