// SPDX-License-Identifier: MPL-2.0

//! A transmitter without an antenna: the signal is made as it would be sent and goes into a recording, which the
//! receivers can play. Nothing here can reach a radio.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE, Complex32, Mode, Modulator, morse};

use crate::audio::Microphone;
use crate::file::{Format, Recorder, time_stamp};

/// The signal lies so far above the middle of the recording, in Hz, because receivers have a mark of their own there.
const BESIDE: f64 = 30_000.0;
/// So often the microphone is read.
const TURN: Duration = Duration::from_millis(20);

/// What is sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// Id of a microphone; `None` is the default of the system.
    Voice(Option<String>),
    /// Text, and words per minute.
    Morse(String, f32),
}

#[derive(Clone, Debug)]
pub struct TestPlan {
    pub folder: PathBuf,
    /// In Hz.
    pub frequency: f64,
    pub mode: Mode,
    /// Of the channel in Hz.
    pub width: f64,
    pub message: Message,
    /// Ends by itself after this time.
    pub longest: Duration,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestState {
    pub seconds: f64,
    /// Highest recent level of the voice after the gain; 1 is as loud as it should be at most.
    pub level: f32,
    /// The recording, once it is complete.
    pub done: Option<Result<PathBuf, String>>,
}

/// A test transmission. It ends when it is dropped.
pub struct TestTransmission {
    stop: Arc<AtomicBool>,
    gain: Arc<AtomicU32>,
    state: Arc<Mutex<TestState>>,
    thread: Option<JoinHandle<()>>,
}

impl TestTransmission {
    pub fn start(plan: TestPlan, gain: f32) -> Result<Self, String> {
        let mode = match plan.message {
            Message::Morse(..) => Mode::Cw,
            Message::Voice(_) => plan.mode,
        };
        if mode == Mode::Cw && matches!(plan.message, Message::Voice(_)) {
            return Err("CW is for Morse code. Choose USB, LSB, AM or NFM to speak".into());
        }
        let modulator = Modulator::new(mode, plan.width)
            .ok_or("Broadcast FM is not for radio amateurs. Choose NFM, AM, USB or LSB")?;
        let key = match &plan.message {
            Message::Morse(text, speed) => {
                let key = morse::key(text, *speed);
                if key.is_empty() {
                    return Err("Type the text for the Morse code first".into());
                }
                Some(key)
            }
            Message::Voice(_) => None,
        };
        let center = (plan.frequency - BESIDE).round();
        if center <= 0.0 {
            return Err("This frequency is too low".into());
        }
        let mut test = Self {
            stop: Arc::default(),
            gain: Arc::new(AtomicU32::new(gain.to_bits())),
            state: Arc::default(),
            thread: None,
        };
        let (stop, gain, state) = (test.stop.clone(), test.gain.clone(), test.state.clone());
        let work = move || {
            let name = format!(
                "{}_{center}Hz_IQ_Test_{}",
                time_stamp(SystemTime::now()),
                mode.label()
            );
            let result = Sender {
                modulator,
                turned: 0.0,
                recorder: match Recorder::start(
                    &plan.folder,
                    &name,
                    Format::Wav,
                    2,
                    CHANNEL_RATE,
                    Box::new(std::iter::empty()),
                ) {
                    Ok(recorder) => recorder,
                    Err(e) => return finish(&state, Err(e.to_string())),
                },
            };
            let done = match (key, &plan.message) {
                (Some(key), _) => result.morse(&key, plan.longest, &stop, &state),
                (None, Message::Voice(id)) => {
                    result.voice(id.as_deref(), plan.longest, &stop, &gain, &state)
                }
                (None, Message::Morse(..)) => Err(String::new()),
            };
            finish(&state, done);
        };
        let thread = std::thread::Builder::new()
            .name("sdr-test-send".into())
            .spawn(work)
            .map_err(|e| e.to_string())?;
        test.thread = Some(thread);
        Ok(test)
    }

    pub fn set_gain(&self, gain: f32) {
        self.gain.store(gain.to_bits(), Relaxed);
    }

    /// Ends it. The recording is complete when the state says so.
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    pub fn state(&self) -> TestState {
        lock(&self.state).clone()
    }
}

impl Drop for TestTransmission {
    fn drop(&mut self) {
        self.stop();
        // Otherwise the end of the file would be missing when the app closes.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn lock(state: &Mutex<TestState>) -> std::sync::MutexGuard<'_, TestState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn finish(state: &Mutex<TestState>, done: Result<PathBuf, String>) {
    let mut state = lock(state);
    state.level = 0.0;
    state.done = Some(done);
}

struct Sender {
    modulator: Modulator,
    /// Turns the signal beside the middle, as a part of a full turn.
    turned: f64,
    recorder: Recorder,
}

impl Sender {
    fn send(&mut self, sound: &[f32]) -> Result<(), String> {
        let mut signal: Vec<Complex32> = Vec::new();
        self.modulator.process(sound, &mut signal);
        let step = BESIDE / CHANNEL_RATE as f64;
        let mut values = Vec::with_capacity(signal.len() * 2);
        for x in signal {
            let x = x * Complex32::from_polar(1.0, (self.turned * std::f64::consts::TAU) as f32);
            self.turned = (self.turned + step).fract();
            values.extend([x.re, x.im].map(|v| (v * 32_767.0).round() as i16));
        }
        self.recorder.push(values).map_err(|e| e.to_string())
    }

    /// Lets the end of the sound through the filters and completes the file.
    fn end(mut self) -> Result<PathBuf, String> {
        self.send(&vec![0.0; AUDIO_RATE as usize / 10])?;
        self.recorder.finish().map_err(|e| e.to_string())?;
        Ok(self.recorder.state().path)
    }

    fn morse(
        mut self,
        key: &[f32],
        longest: Duration,
        stop: &AtomicBool,
        state: &Mutex<TestState>,
    ) -> Result<PathBuf, String> {
        let most = longest.as_secs() as usize * AUDIO_RATE as usize;
        for block in key[..key.len().min(most)].chunks(AUDIO_RATE as usize) {
            if stop.load(Relaxed) {
                break;
            }
            self.send(block)?;
            lock(state).seconds += block.len() as f64 / AUDIO_RATE as f64;
        }
        self.end()
    }

    fn voice(
        mut self,
        id: Option<&str>,
        longest: Duration,
        stop: &AtomicBool,
        gain: &AtomicU32,
        state: &Mutex<TestState>,
    ) -> Result<PathBuf, String> {
        let mut microphone = match Microphone::open(id) {
            Ok(microphone) => microphone,
            Err(e) => {
                // Nothing was said, so there is nothing to keep.
                let _ = self.recorder.finish();
                let _ = std::fs::remove_file(self.recorder.state().path);
                return Err(e);
            }
        };
        let mut seconds = 0.0;
        while !stop.load(Relaxed) && seconds < longest.as_secs_f64() {
            std::thread::sleep(TURN);
            let Some(mut sound) = microphone.take() else {
                self.end()?;
                return Err("The microphone is gone. What was said until then is kept".into());
            };
            let gain = f32::from_bits(gain.load(Relaxed));
            sound.iter_mut().for_each(|x| *x *= gain);
            self.send(&sound)?;
            seconds += sound.len() as f64 / AUDIO_RATE as f64;
            let now = sound.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            let mut state = lock(state);
            state.level = now.max(state.level * 0.9);
            state.seconds = seconds;
        }
        drop(microphone);
        self.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band_in;

    fn plan(name: &str, message: Message, mode: Mode) -> TestPlan {
        let folder = std::env::temp_dir().join(format!("psdr-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        TestPlan {
            folder,
            frequency: 145_500_000.0,
            mode,
            width: 12_500.0,
            message,
            longest: Duration::from_secs(60),
        }
    }

    #[test]
    fn morse_code_becomes_a_recording_that_can_be_played() {
        let plan = plan("morse", Message::Morse("CQ TEST".into(), 20.0), Mode::Nfm);
        let folder = plan.folder.clone();
        let test = TestTransmission::start(plan, 1.0).unwrap();
        let path = loop {
            if let Some(done) = test.state().done {
                break done.unwrap();
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let band = band_in(&path).unwrap();
        assert_eq!(band.center, 145_470_000.0);
        let seconds = morse::key("CQ TEST", 20.0).len() as f64 / AUDIO_RATE as f64;
        assert!((band.seconds - seconds - 0.1).abs() < 0.01, "{band:?}");
        assert!(path.to_string_lossy().contains("_Test_CW"), "{path:?}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn says_what_cannot_be_sent() {
        let start = |message, mode| {
            let plan = plan("refused", message, mode);
            let folder = plan.folder.clone();
            assert!(TestTransmission::start(plan, 1.0).is_err());
            assert!(!folder.exists());
        };
        start(Message::Voice(None), Mode::Cw);
        start(Message::Voice(None), Mode::Wfm);
        start(Message::Morse(" % ".into(), 20.0), Mode::Cw);
    }
}
