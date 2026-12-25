// SPDX-License-Identifier: MPL-2.0

//! Audio output.

mod device;
mod microphone;
mod tone;

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use perfect_sdr_dsp::AUDIO_RATE;
use rtrb::{Consumer, Producer, RingBuffer};

/// Demodulated mono audio at [`AUDIO_RATE`], written by the engine.
pub type AudioReceiver = rtrb::Consumer<f32>;

use device::Host;
pub use device::{Device, use_no_devices};
pub(crate) use microphone::Microphone;
pub use tone::Sound;
use tone::{Aim, Test, Tone};

/// How often it is looked whether speakers came or went.
const LOOK: Duration = Duration::from_secs(2);
/// How long the lists are kept up to date after somebody asked for them.
const WATCHED: Duration = Duration::from_secs(10);

/// How much sound is kept in reserve against gaps. All of it is heard later.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Delay {
    Low,
    #[default]
    Normal,
    Safe,
}

impl Delay {
    /// The reserve against a network that delivers unevenly.
    pub fn reserve(self) -> Duration {
        Duration::from_millis(match self {
            Delay::Low => 100,
            Delay::Normal => 300,
            Delay::Safe => 600,
        })
    }

    /// The same as a number of samples.
    fn fill(self) -> usize {
        AUDIO_RATE as usize * self.reserve().as_millis() as usize / 1000
    }

    /// What the sound card gets at once.
    fn block(self) -> Duration {
        Duration::from_millis(match self {
            Delay::Low => 10,
            Delay::Normal => 20,
            Delay::Safe => 40,
        })
    }
}

/// Where the sound is to be played.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wish {
    /// Id of a [`Device`]; `None` is the default of the system, also when that changes.
    pub speaker: Option<String>,
    pub delay: Delay,
}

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

impl Default for Side {
    fn default() -> Self {
        Self(Arc::new(AtomicU8::new(Ear::Both as u8)))
    }
}

impl Side {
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
    /// How often the reserve ran empty.
    gaps: u64,
}

impl Playback {
    pub fn new(input: AudioReceiver, output_rate: u32) -> Self {
        Self {
            input,
            side: Side::default(),
            ratio: AUDIO_RATE as f64 / output_rate as f64,
            position: 0.0,
            from: 0.0,
            to: 0.0,
            playing: false,
            gaps: 0,
        }
    }

    /// Goes on with another sound card or another reserve, without what has piled up meanwhile.
    fn move_to(&mut self, output_rate: u32, reserve: usize) {
        self.ratio = AUDIO_RATE as f64 / output_rate as f64;
        let old = self.input.slots().saturating_sub(reserve);
        if let Ok(old) = self.input.read_chunk(old) {
            old.commit_all();
        }
        // Waits until the new reserve is there.
        self.playing &= self.input.slots() >= reserve;
    }

    /// The radio is gone and everything it left has been played.
    fn finished(&self) -> bool {
        self.input.is_abandoned() && !self.playing && self.from.abs() < 1e-3
    }

    /// Adds the audio to `output`, which has frames of `channels` samples each, and tries to keep a reserve of so many
    /// samples.
    pub fn mix_into(&mut self, output: &mut [f32], channels: usize, reserve: usize) {
        let fill = self.input.slots();
        if !self.playing && fill >= reserve {
            self.playing = true;
        }
        let error = (fill as f64 / reserve as f64 - 1.0).clamp(-1.0, 1.0);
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
                        Err(_) => {
                            self.gaps += u64::from(self.playing && !self.input.is_abandoned());
                            self.playing = false;
                        }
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
    radios: Vec<Playback>,
    tap: Option<Producer<f32>>,
    tone: Tone,
    test: Option<Test>,
    aim: Option<Aim>,
    rate: u32,
    /// Samples of each radio that are kept against gaps.
    reserve: usize,
    /// Highest recent level on the left and on the right, before it is limited.
    peaks: [f32; 2],
    /// Gaps of radios that are gone.
    gaps: u64,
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
    fn new(sound: Sound) -> Self {
        Self {
            radios: Vec::new(),
            tap: None,
            tone: Tone::new(sound, AUDIO_RATE),
            test: None,
            aim: None,
            rate: AUDIO_RATE,
            reserve: Delay::default().fill(),
            peaks: [0.0; 2],
            gaps: 0,
        }
    }

    /// Another sound card takes over.
    fn move_to(&mut self, rate: u32, reserve: usize) {
        if rate != self.rate {
            // One file cannot have two sample rates, so the recording ends here.
            self.tap = None;
            self.test = None;
            self.aim = None;
            self.tone = Tone::new(self.tone.sound(), rate);
        }
        (self.rate, self.reserve) = (rate, reserve);
        for radio in &mut self.radios {
            radio.move_to(rate, reserve);
        }
    }

    fn gaps(&self) -> u64 {
        self.gaps + self.radios.iter().map(|r| r.gaps).sum::<u64>()
    }

    fn fill(&mut self, output: &mut [f32], channels: usize) {
        output.fill(0.0);
        for radio in &mut self.radios {
            radio.mix_into(output, channels, self.reserve);
        }
        if let Some(aim) = &mut self.aim
            && !aim.mix_into(output, channels)
        {
            self.aim = None;
        }
        self.tone.process(output, channels);
        if let Some(test) = &mut self.test
            && !test.mix_into(output, channels)
        {
            self.test = None;
        }
        self.measure(output, channels);
        output.iter_mut().for_each(|x| *x = x.clamp(-1.0, 1.0));
        let (gone, left) = std::mem::take(&mut self.radios)
            .into_iter()
            .partition(Playback::finished);
        self.radios = left;
        let gone: Vec<Playback> = gone;
        self.gaps += gone.iter().map(|r| r.gaps).sum::<u64>();
        self.copy(output, channels);
    }

    fn measure(&mut self, output: &[f32], channels: usize) {
        let seconds = (output.len() / channels) as f32 / self.rate as f32;
        for (side, peak) in self.peaks.iter_mut().enumerate() {
            let samples = output.iter().skip(side.min(channels - 1)).step_by(channels);
            let now = samples.fold(0.0f32, |most, x| most.max(x.abs()));
            // Falls by 20 dB in a second.
            *peak = now.max(*peak * 0.1f32.powf(seconds));
        }
    }

    /// Hands the sound to whoever records it, until the recording is full.
    fn copy(&mut self, output: &[f32], channels: usize) {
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

/// How the sound output stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutputState {
    /// Name of the speaker that plays, if it is not the default of the system.
    pub playing: Option<String>,
    /// The chosen speaker is not there, so the default of the system plays until it is back.
    pub missing: bool,
    /// Why nothing plays.
    pub problem: Option<String>,
    /// Samples per second and channels of the sound card, 0 while nothing plays.
    pub rate: u32,
    pub channels: usize,
    /// How often the sound of a radio had a gap because its reserve ran empty.
    pub gaps: u64,
    /// Highest recent level on the left and on the right; 1 is full scale, more is distorted.
    pub peaks: [f32; 2],
    /// What there is to choose from, see [`AudioOutput::look`].
    pub speakers: Vec<Device>,
    pub microphones: Vec<Device>,
}

enum Order {
    Play(Wish),
    Look,
}

/// Plays until it is dropped, on the speaker that is wished for or, while that one is missing, on the default one.
///
/// One output serves all radios: [`AudioOutput::add`] each engine's audio. A radio leaves when its engine is dropped.
/// Speakers are opened in a thread of its own, because some systems take seconds for it.
pub struct AudioOutput {
    orders: Sender<Order>,
    mixer: Arc<Mutex<Mixer>>,
    state: Arc<Mutex<OutputState>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AudioOutput {
    /// Returns once it plays or cannot, which [`AudioOutput::state`] tells. It goes on trying.
    pub fn start(wish: Wish, sound: Sound) -> Self {
        let mixer = Arc::new(Mutex::new(Mixer::new(sound)));
        let state = Arc::<Mutex<OutputState>>::default();
        let (orders, inbox) = channel();
        let (ready, started) = channel();
        let keeper = (mixer.clone(), state.clone());
        std::thread::Builder::new()
            .name("sdr-sound".into())
            .spawn(move || {
                let mut keeper = Keeper::new(wish, keeper.0, keeper.1);
                keeper.open();
                let _ = ready.send(());
                // Whoever wants to choose finds the lists already there.
                keeper.watched = Some(Instant::now() + WATCHED);
                keeper.look();
                keeper.run(&inbox);
            })
            .expect("thread");
        // A system that does not answer must not keep the window away.
        let _ = started.recv_timeout(Duration::from_secs(3));
        Self {
            orders,
            mixer,
            state,
        }
    }

    /// Plays on another speaker or with another reserve. The radios go on with a short break.
    pub fn play_on(&self, wish: Wish) {
        let _ = self.orders.send(Order::Play(wish));
    }

    pub fn set_sound(&self, sound: Sound) {
        lock(&self.mixer).tone.set(sound);
    }

    /// Keeps the lists of speakers and microphones up to date for the next seconds.
    pub fn look(&self) {
        let _ = self.orders.send(Order::Look);
    }

    pub fn state(&self) -> OutputState {
        let mut state = lock(&self.state).clone();
        let mixer = lock(&self.mixer);
        state.gaps = mixer.gaps();
        if state.rate > 0 {
            state.peaks = mixer.peaks;
        }
        state
    }

    /// Plays a note on the left and then one on the right.
    pub fn test(&self) {
        let mut mixer = lock(&self.mixer);
        mixer.test = Some(Test::new(mixer.rate));
    }

    /// Plays a tone that is the higher the more dB these are, until it gets `None`.
    pub fn aim(&self, level: Option<f32>) {
        let mut mixer = lock(&self.mixer);
        let rate = mixer.rate;
        match &mut mixer.aim {
            Some(aim) => aim.set(level),
            None => mixer.aim = level.map(|l| Aim::new(rate, l)),
        }
    }

    /// Plays this radio too, in both ears until the returned [`Side`] says otherwise.
    pub fn add(&self, radio: AudioReceiver) -> Side {
        let mut mixer = lock(&self.mixer);
        let playback = Playback::new(radio, mixer.rate);
        let side = playback.side.clone();
        mixer.radios.push(playback);
        side
    }

    /// Records what the sound card gets from now on. A new recording ends the one before, and so does another sample rate.
    pub fn record(&self, seconds: f32) -> Recording {
        let mut mixer = lock(&self.mixer);
        let frames = (seconds.clamp(0.1, 120.0) * mixer.rate as f32) as usize;
        let (tap, samples) = RingBuffer::new(frames * 2);
        mixer.tap = Some(tap);
        Recording {
            samples,
            rate: mixer.rate,
        }
    }
}

/// Has the connection to the sound card.
struct Keeper {
    host: Host,
    wish: Wish,
    mixer: Arc<Mutex<Mixer>>,
    state: Arc<Mutex<OutputState>>,
    stream: Option<cpal::Stream>,
    /// Set by the sound card when it is gone.
    broken: Arc<AtomicBool>,
    /// Until when somebody wants to see the lists.
    watched: Option<Instant>,
}

impl Keeper {
    fn new(wish: Wish, mixer: Arc<Mutex<Mixer>>, state: Arc<Mutex<OutputState>>) -> Self {
        Self {
            host: Host::new(),
            wish,
            mixer,
            state,
            stream: None,
            broken: Arc::default(),
            watched: None,
        }
    }

    /// Ends when the [`AudioOutput`] is gone.
    fn run(&mut self, orders: &Receiver<Order>) {
        loop {
            match orders.recv_timeout(LOOK) {
                Ok(Order::Play(wish)) => {
                    // Only the last of several is wanted.
                    let mut wish = wish;
                    for order in orders.try_iter() {
                        match order {
                            Order::Play(newer) => wish = newer,
                            Order::Look => self.watched = Some(Instant::now() + WATCHED),
                        }
                    }
                    if wish != self.wish {
                        self.wish = wish;
                        self.open();
                    }
                }
                Ok(Order::Look) => {
                    let was_watched = self.watched.is_some();
                    self.watched = Some(Instant::now() + WATCHED);
                    if !was_watched {
                        self.look();
                    }
                }
                Err(RecvTimeoutError::Timeout) => self.look(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Reads the lists if somebody needs them, and opens the speaker again if it came or went.
    fn look(&mut self) {
        self.watched = self.watched.filter(|until| *until > Instant::now());
        let mut wrong = self.stream.is_none() || self.broken.load(Ordering::Relaxed);
        if (self.watched.is_some() || self.wish.speaker.is_some())
            && let Some((speakers, microphones)) = self.host.list()
        {
            let mut state = lock(&self.state);
            if let Some(wanted) = &self.wish.speaker {
                let there = speakers.iter().any(|s| s.id == *wanted);
                wrong |= there == state.missing;
            }
            (state.speakers, state.microphones) = (speakers, microphones);
        }
        if wrong {
            self.open();
        }
    }

    fn open(&mut self) {
        // Some sound cards serve only one at a time.
        self.stream = None;
        self.broken = Arc::default();
        let wanted = self.wish.speaker.clone();
        let chosen = wanted.as_ref().and_then(|id| self.host.find(id));
        let name = chosen.as_ref().map(cpal::Device::to_string);
        let mut missing = wanted.is_some() && chosen.is_none();
        let mut opened = match chosen {
            Some(device) => self.connect(&device).map(|o| (o, name)),
            None => Err(String::new()),
        };
        if opened.is_err() {
            // It is there but does not play, for example because another program has it. The default is better than silence.
            missing |= wanted.is_some();
            let usual = self.host.default_speaker();
            opened = usual
                .ok_or_else(|| "no audio output device".to_string())
                .and_then(|device| self.connect(&device).map(|o| (o, None)));
        }
        let mut state = lock(&self.state);
        state.missing = missing;
        match opened {
            Ok(((stream, rate, channels), name)) => {
                self.stream = Some(stream);
                (state.playing, state.problem) = (name, None);
                (state.rate, state.channels) = (rate, channels);
            }
            Err(problem) => {
                (state.playing, state.problem) = (None, Some(problem));
                (state.rate, state.channels) = (0, 0);
            }
        }
    }

    fn connect(&self, device: &cpal::Device) -> Result<(cpal::Stream, u32, usize), String> {
        let usual = device.default_output_config().map_err(|e| e.to_string())?;
        let mut config = usual.config();
        let (channels, rate) = (config.channels as usize, config.sample_rate);
        // What does not say which sizes it can do keeps its own.
        if let cpal::SupportedBufferSize::Range { min, max } = usual.buffer_size()
            && device
                .id()
                .is_ok_and(|id| id.to_string().starts_with("pulseaudio:"))
        {
            let frames = (rate as f32 * self.wish.delay.block().as_secs_f32()) as u32;
            config.buffer_size = cpal::BufferSize::Fixed(frames.clamp(*min, *max));
        }
        let (mixer, broken) = (self.mixer.clone(), self.broken.clone());
        let stream = device
            .build_output_stream(
                config,
                move |output: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    lock(&mixer).fill(output, channels)
                },
                move |e| {
                    use cpal::ErrorKind::*;
                    // It goes on by itself after these.
                    if !matches!(e.kind(), Xrun | DeviceChanged | RealtimeDenied) {
                        log::error!(target: "audio", "{e}");
                        broken.store(true, Ordering::Relaxed);
                    }
                },
                Some(Duration::from_secs(3)),
            )
            .map_err(|e| e.to_string())?;
        lock(&self.mixer).move_to(rate, self.wish.delay.fill());
        stream.play().map_err(|e| e.to_string())?;
        Ok((stream, rate, channels))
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
            playback.mix_into(&mut out, 2, Delay::Normal.fill());
            if round > 100 {
                lowest = lowest.min(AUDIO_RATE as usize - tx.slots());
                silent += out.iter().filter(|x| (**x - 0.5).abs() > 1e-3).count();
            }
        }
        assert_eq!(silent, 0);
        assert!(lowest > Delay::Normal.fill() / 3, "{lowest}");
    }

    #[test]
    fn plays_two_radios_in_different_ears() {
        let mut mixer = Mixer::new(Sound::default());
        let mut inputs = Vec::new();
        for (level, ear) in [(0.25, Ear::Left), (0.5, Ear::Right)] {
            let (mut tx, rx) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
            (0..AUDIO_RATE / 2).for_each(|_| tx.push(level).unwrap());
            let playback = Playback::new(rx, AUDIO_RATE);
            playback.side.set(ear);
            mixer.radios.push(playback);
            inputs.push(tx);
        }
        let mut out = vec![0.0; 960];
        mixer.fill(&mut out, 2);
        assert!((out[900] - 0.25).abs() < 1e-3, "{}", out[900]);
        assert!((out[901] - 0.5).abs() < 1e-3, "{}", out[901]);

        let (producer, samples) = RingBuffer::new(2 * 600);
        mixer.tap = Some(producer);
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
        let mut mixer = Mixer::new(Sound::default());
        let radio = |mixer: &mut Mixer, level: f32| {
            let (mut tx, rx) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
            (0..AUDIO_RATE / 2).for_each(|_| tx.push(level).unwrap());
            mixer.radios.push(Playback::new(rx, AUDIO_RATE));
            tx
        };
        let mut out = vec![0.0; 960];
        let _first = radio(&mut mixer, 0.25);
        mixer.fill(&mut out, 2);
        assert!((out[900] - 0.25).abs() < 1e-3, "{}", out[900]);
        let second = radio(&mut mixer, 0.5);
        mixer.fill(&mut out, 2);
        assert!((out[900] - 0.75).abs() < 1e-3, "{}", out[900]);
        let third = radio(&mut mixer, 0.9);
        mixer.fill(&mut out, 2);
        assert_eq!(out[900], 1.0, "limited");
        // Both leave, play what they had left, and are removed; the first one keeps its place.
        drop((second, third));
        for _ in 0..70 {
            mixer.fill(&mut out, 2);
        }
        assert_eq!(mixer.radios.len(), 1);
    }

    #[test]
    fn goes_on_with_another_sound_card() {
        let mut mixer = Mixer::new(Sound::default());
        let (mut tx, rx) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
        mixer.radios.push(Playback::new(rx, AUDIO_RATE));
        (0..AUDIO_RATE).for_each(|_| tx.push(0.5).unwrap());
        let (producer, samples) = RingBuffer::new(2 * AUDIO_RATE as usize);
        mixer.tap = Some(producer);
        let mut recording = Recording {
            samples,
            rate: AUDIO_RATE,
        };
        let mut out = vec![0.0; 960];
        mixer.fill(&mut out, 2);
        assert_eq!(mixer.peaks, [0.5; 2]);

        // What piled up is left out, or everything would be heard late.
        mixer.move_to(44_100, Delay::Low.fill());
        assert_eq!(mixer.radios[0].input.slots(), Delay::Low.fill());
        assert!(recording.take().is_some_and(|s| s.len() == 480));
        mixer.fill(&mut out, 2);
        assert!((out[900] - 0.5).abs() < 1e-3, "{}", out[900]);
        // Nothing comes any more: that is one gap, not one for every sample.
        for _ in 0..30 {
            mixer.fill(&mut out, 2);
        }
        assert_eq!(mixer.gaps(), 1);
        drop(tx);
        mixer.fill(&mut out, 2);
        assert!(mixer.radios.is_empty());
        assert_eq!(mixer.gaps(), 1);
    }
}
