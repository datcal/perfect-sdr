// SPDX-License-Identifier: MPL-2.0

//! Runs a receiver: connection, tuning, demodulation, spectrum and audio.
//!
//! One [`Engine`] is one radio. Several can run at the same time, each with its own receiver, frequency and settings;
//! they share nothing but the [`AudioOutput`], which plays them together.
//!
//! An interface sends commands through [`Engine`] and reads [`Status`] and the spectrum whenever it draws.

mod audio;
mod examine;
mod file;
mod history;
mod pace;
mod pictures;
mod play;
mod sample;
pub mod scan;
mod transmit;
mod transponder;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{
    Receiver as MpscReceiver, RecvTimeoutError, Sender, SyncSender, TrySendError, channel,
    sync_channel,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

pub use audio::{
    AudioOutput, AudioReceiver, Delay, Device as SoundDevice, Ear, OutputState, Playback,
    Recording, Side, Sound, Wish, use_no_devices,
};
use examine::Examiner;
pub use examine::{Examination, Examined, Progress};
use file::{Early, Recorder};
pub use file::{Format, Recorded};
use history::{Block, History, Past, Replay, value};
use pace::Pace;
pub use perfect_sdr_dsp::identify::{Finding, Guess, Kind as SignalKind, LEAST_SNR};
use perfect_sdr_dsp::qo100::Heard;
pub use perfect_sdr_dsp::qo100::{Lock as BeaconLock, Report as TransponderReport};
pub use perfect_sdr_dsp::sstv::{Mode as PictureMode, Picture};
use perfect_sdr_dsp::{AUDIO_RATE, Complex32, Demodulator, OffsetFilter, Spectrum};
pub use perfect_sdr_dsp::{Agc, Mode, Notch, Processing, Window};
pub use perfect_sdr_source::file::{Tape, address as file_address};
pub use perfect_sdr_source::rtl_usb as usb;
use perfect_sdr_source::{Control, Reach, SampleStream};
pub use perfect_sdr_source::{DIRECT_BELOW, Gain, Rate, ReceiverInfo};
pub use perfect_sdr_source::{WEB_PAGE, full_address, spyserver};
pub use pictures::ReceivedPicture;
use pictures::{Order, Television};
pub use play::{Band, band_in, has_two_channels, play, seconds_of};
pub use sample::{SAMPLE_FREQUENCY, SAMPLE_NAME, sample_recording};
pub use transmit::{Message, TestPlan, TestState, TestTransmission};
use transponder::{Lookout, Reception};

/// Sample rates that both the RTL2832U can produce exactly and the filters can divide evenly.
pub const SAMPLE_RATES: [u32; 3] = [960_000, 1_920_000, 2_400_000];

/// Lowest and highest frequency in Hz of all supported receivers. One of them may reach less, see [`ReceiverInfo`].
pub const RANGE: (f64, f64) = (0.1e6, 1800e6);

/// Of a receiver that belongs to somebody else, a higher rate is only used when it was chosen by hand. The network of its
/// owner has to carry it.
const MODEST_RATE: u32 = 1_000_000;

/// Keeps the middle of a band in [`RANGE`] and its lower edge above zero, below which there is only a mirror image.
pub fn possible_center(hz: f64, sample_rate: f64) -> f64 {
    hz.round().clamp((sample_rate / 2.0).max(RANGE.0), RANGE.1)
}

/// Whether this frequency can be heard while the band around `center` is received. If not, tuning to it moves the band.
pub fn is_received(hz: f64, center: f64, sample_rate: f64, mode: Mode) -> bool {
    // Receivers have another way in for shortwave, so the band should not lie on the other side of the limit.
    let shortwave = |hz: f64| hz < DIRECT_BELOW as f64;
    (hz - center).abs() <= sample_rate * 0.46 - mode.bandwidth() / 2.0
        && shortwave(hz) == shortwave(center)
}

/// Even the cheapest sticks are not further off, in millionths.
pub const MAX_CORRECTION: f64 = 200.0;

/// Usual number of levels in a [`SpectrumFrame`].
pub const SPECTRUM_BINS: usize = 4096;
const SPECTRUM_FPS: f32 = 25.0;
/// Parts of the spectrum of the sound, half of them for tones below 0 Hz, which are thrown away.
const HEARD_BINS: usize = 2048;
/// Distance between two entries of [`Engine::heard`] in Hz.
pub const HEARD_STEP: f32 = AUDIO_RATE as f32 / HEARD_BINS as f32;

/// Spectrum frames kept for an interface that is slow to fetch them.
const SPECTRUM_QUEUE: usize = 50;
/// After tuning, this much old signal is still on its way from the receiver.
const SETTLE_TIME: Duration = Duration::from_millis(150);

/// Below this part of the expected samples a connection counts as slow.
const SLOW: f32 = 0.6;
/// Some networks carry one connection at full speed and the next one at a fraction of it, for as long as it lasts.
/// A slow connection is therefore replaced, but only this often in a row.
const FRESH_STARTS: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Connection {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    /// Lost or refused; the next attempt follows by itself.
    Retrying(String),
    /// Lost or refused, and it stays that way, see [`Engine::set_reconnect`].
    Lost(String),
}

/// Where SSTV pictures are looked for if it is not what is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureChannel {
    /// In Hz.
    pub frequency: f64,
    pub mode: Mode,
    pub processing: Processing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Received frequency in Hz.
    pub frequency: f64,
    /// Middle of the received band in Hz.
    pub center: f64,
    pub sample_rate: u32,
    /// How much of the band around the center is received well, if that is less than the sample rate.
    pub width: Option<u32>,
    pub mode: Mode,
    pub gain: Gain,
    /// How much too fast the clock of the receiver runs, in millionths, up to [`MAX_CORRECTION`] either way.
    pub correction_ppm: f64,
    pub squelch_db: Option<f32>,
    pub processing: Processing,
    /// 0 to 1.
    pub volume: f32,
    /// Levels in a [`SpectrumFrame`], a power of two. More separate close signals better, but follow slower.
    pub bins: usize,
    pub window: Window,
}

impl Default for Settings {
    fn default() -> Self {
        let mut settings = Self {
            frequency: 0.0,
            center: 0.0,
            sample_rate: SAMPLE_RATES[0],
            width: None,
            mode: Mode::Wfm,
            gain: Gain::Auto,
            correction_ppm: 0.0,
            squelch_db: None,
            processing: Processing::default(),
            volume: 0.5,
            bins: SPECTRUM_BINS,
            window: Window::default(),
        };
        settings.tune(100_000_000.0);
        settings
    }
}

impl Settings {
    /// Width of the received band in Hz.
    pub fn received(&self) -> f64 {
        let whole = f64::from(self.sample_rate);
        self.width.map_or(whole, |w| f64::from(w).min(whole))
    }

    /// How far from the center this mode can be received.
    fn reach(&self) -> f64 {
        (self.received() * 0.46 - self.mode.bandwidth() / 2.0).max(0.0)
    }

    /// What the receiver is told, so that with its own idea of a hertz it ends up at the center.
    fn tuner(&self) -> u64 {
        let hz = (self.center / (1.0 + self.correction_ppm / 1e6)).round();
        let limit = DIRECT_BELOW as f64;
        // The correction must not lead to the other way in, see `DIRECT_BELOW`.
        let hz = match self.center < limit {
            true => hz.min(limit - 1.0),
            false => hz.max(limit),
        };
        hz as u64
    }

    /// Changes the frequency and moves the band only if the channel would not fit into it.
    fn tune(&mut self, frequency: f64) {
        self.frequency = frequency.round().clamp(RANGE.0, RANGE.1);
        let rate = self.received();
        if !is_received(self.frequency, self.center, rate, self.mode) {
            // Not in the middle, where the receiver has a spike of its own.
            // On the side that keeps more of the old band.
            let side = if self.frequency > self.center {
                -0.25
            } else {
                0.25
            };
            self.center = self.frequency + rate * side;
            if !is_received(self.frequency, self.center, rate, self.mode) {
                self.center = self.frequency - rate * side;
            }
            // Some receivers send no more than one station.
            if self.reach() < rate * 0.25 {
                self.center = self.frequency;
            }
        }
        // Also when the band has become wider.
        self.center = possible_center(self.center, self.sample_rate as f64);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub connection: Connection,
    pub receiver: Option<ReceiverInfo>,
    pub settings: Settings,
    /// Strength of the received channel in dB relative to full scale.
    pub level_db: f32,
    pub squelch_open: bool,
    /// Blocks of samples thrown away because this computer was too slow.
    pub dropped: u64,
    /// Part of the expected samples that arrived lately; 1 is normal. Well below 1 the network is too slow:
    /// the sound breaks up and the picture lags behind the tuning.
    pub delivery: f32,
    /// The sound that is being recorded.
    pub sound_file: Option<Recorded>,
    /// The raw signal that is being recorded.
    pub signal_file: Option<Recorded>,
    /// The oldest and the newest moment that [`Engine::rewind`] can go to.
    pub kept: Option<(Instant, Instant)>,
    /// When what is heard now was received, if it is not the present.
    pub past: Option<Instant>,
}

/// One line of the waterfall.
#[derive(Clone, Debug)]
pub struct SpectrumFrame {
    pub center: f64,
    pub sample_rate: u32,
    /// Level of each bin in dB, lowest frequency first.
    pub levels: Vec<f32>,
}

/// Compares the samples that arrive with the sample rate.
struct Delivery {
    since: Instant,
    samples: u64,
}

impl Delivery {
    const PERIOD: Duration = Duration::from_secs(1);

    fn new() -> Self {
        Self {
            since: Instant::now(),
            samples: 0,
        }
    }

    /// Returns the arrived part once per period.
    fn update(&mut self, samples: usize, rate: u32) -> Option<f32> {
        self.samples += samples as u64;
        let elapsed = self.since.elapsed();
        if elapsed < Self::PERIOD {
            return None;
        }
        let part = self.samples as f64 / (rate as f64 * elapsed.as_secs_f64());
        *self = Self::new();
        Some(part as f32)
    }
}

enum Command {
    Connect(String),
    Disconnect,
    Frequency(f64),
    Center(f64),
    SampleRate(u32, bool),
    Mode(Mode),
    Gain(Gain),
    Correction(f64),
    Reconnect(bool),
    Squelch(Option<f32>),
    Volume(f32),
    Analysis(usize, Window),
    Processing(Processing),
    RecordSound(Option<(PathBuf, Format)>),
    RecordSignal(Option<PathBuf>),
    RecordLabel(String),
    PictureMode(Option<PictureMode>),
    PictureChannel(Option<PictureChannel>),
    Examine(Option<(f64, f64)>),
    History(Duration, Duration),
    Rewind(Option<Instant>),
    Transponder(Option<f64>),
    Shutdown,
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    spectra: Mutex<VecDeque<SpectrumFrame>>,
    heard: Mutex<Vec<f32>>,
    record_error: Mutex<Option<String>>,
    pictures: Arc<pictures::Shared>,
    transponder: Arc<Mutex<Option<TransponderReport>>>,
    examination: Arc<examine::Shared>,
    tape: Mutex<Option<Tape>>,
}

/// Handle to a running engine. Dropping it closes the connection and stops the threads.
pub struct Engine {
    commands: Sender<Command>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// Starts an engine without a connection. Give the audio to an [`AudioOutput`].
    pub fn start(settings: Settings) -> (Self, AudioReceiver) {
        let (commands, inbox) = channel();
        let (audio, audio_receiver) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
        let shared = Arc::new(Shared::default());
        lock(&shared.status).settings = settings.clone();
        let worker = Worker {
            demod: demodulator(&settings),
            offset: OffsetFilter::new(settings.sample_rate),
            spectrum: spectrum(&settings),
            heard: Spectrum::new(AUDIO_RATE, HEARD_BINS, 12.0, Window::Hann),
            settings,
            shared: shared.clone(),
            audio,
            samples_audio: Vec::new(),
            unheard: Vec::new(),
            session: None,
            reconnect: Arc::new(AtomicBool::new(true)),
            fixed: None,
            rates: Vec::new(),
            is_shared: false,
            reach: None,
            settle_until: Instant::now(),
            delivery: Delivery::new(),
            has_gap: false,
            fresh_starts: FRESH_STARTS,
            wanted: (0, false),
            pace: Pace::new(),
            sound_file: None,
            signal_file: None,
            signal_folder: None,
            signal_from: None,
            label: String::new(),
            ending: Vec::new(),
            history: History::default(),
            lead: Duration::ZERO,
            replay: None,
            television: Television::start(shared.pictures.clone()),
            picture_mode: None,
            picture_channel: None,
            picture_demod: None,
            beacon: None,
            lookout: None,
            examiner: None,
        };
        let thread = std::thread::Builder::new()
            .name("sdr-dsp".into())
            .spawn(move || worker.run(inbox))
            .expect("thread");
        (
            Self {
                commands,
                shared,
                thread: Some(thread),
            },
            audio_receiver,
        )
    }

    /// Connects to `usb`, `usb:SERIAL`, an `rtl_tcp` server or the `file:PATH` of a recording and keeps trying until [`Engine::disconnect`].
    pub fn connect(&self, address: &str) {
        self.send(Command::Connect(address.to_string()));
    }

    pub fn disconnect(&self) {
        self.send(Command::Disconnect);
    }

    /// Receives this frequency (Hz) and moves the band if needed.
    pub fn set_frequency(&self, hz: f64) {
        self.send(Command::Frequency(hz));
    }

    /// Moves the band, keeping the received frequency inside it.
    pub fn set_center(&self, hz: f64) {
        self.send(Command::Center(hz));
    }

    /// One of [`SAMPLE_RATES`]; anything else is ignored. With `adapt`, a lower one is used when the network does not
    /// carry it, until the next connection or another choice.
    pub fn set_sample_rate(&self, rate: u32, adapt: bool) {
        self.send(Command::SampleRate(rate, adapt));
    }

    pub fn set_mode(&self, mode: Mode) {
        self.send(Command::Mode(mode));
    }

    pub fn set_gain(&self, gain: Gain) {
        self.send(Command::Gain(gain));
    }

    /// How much too fast the clock of the receiver runs, in millionths (ppm), as other programs count it too.
    pub fn set_correction(&self, ppm: f64) {
        self.send(Command::Correction(ppm));
    }

    /// Whether a connection that is lost or refused is tried again until it works, as it is at first.
    pub fn set_reconnect(&self, on: bool) {
        self.send(Command::Reconnect(on));
    }

    pub fn set_squelch(&self, level_db: Option<f32>) {
        self.send(Command::Squelch(level_db));
    }

    pub fn set_volume(&self, volume: f32) {
        self.send(Command::Volume(volume));
    }

    /// How the spectrum is computed: number of levels (a power of two from 256 to 65536) and window.
    pub fn set_analysis(&self, bins: usize, window: Window) {
        self.send(Command::Analysis(bins, window));
    }

    /// Filter width, gain control and what is done against noise.
    pub fn set_processing(&self, processing: Processing) {
        self.send(Command::Processing(processing));
    }

    /// Records the sound into a new file in this folder until it is called with `None`. The volume does not matter.
    pub fn record_sound(&self, file: Option<(PathBuf, Format)>) {
        self.send(Command::RecordSound(file));
    }

    /// Records everything the radio receives as I and Q into a WAV file in this folder until it is called with `None`.
    /// When the band or its width changes, the recording goes on in another file.
    pub fn record_signal(&self, folder: Option<PathBuf>) {
        self.send(Command::RecordSignal(folder));
    }

    /// Keeps this much of the raw signal in memory, up to 4.8 MB per second, and begins every recording `lead` before it
    /// is started. Both are zero at first.
    pub fn set_history(&self, keep: Duration, lead: Duration) {
        self.send(Command::History(keep, lead));
    }

    /// Plays what was received at this moment and goes on from there, with any frequency that lay in the band then.
    /// `None` goes back to the present, as does another band. The spectrum, SSTV and running recordings stay in the
    /// present; a recording started now begins with what is heard.
    pub fn rewind(&self, time: Option<Instant>) {
        self.send(Command::Rewind(time));
    }

    /// How SSTV pictures are sent whose beginning was missed; `None` finds it out. All others say it themselves.
    pub fn set_picture_mode(&self, mode: Option<PictureMode>) {
        self.send(Command::PictureMode(mode));
    }

    /// Looks for pictures on another channel than the one that is heard, `None` on that one. The radio does not move for
    /// it: pictures only come while the channel is in the band it receives.
    pub fn set_picture_channel(&self, channel: Option<PictureChannel>) {
        self.send(Command::PictureChannel(channel));
    }

    /// Follows the beacon in the middle of the narrow band transponder of QO-100 and listens for LEILA's siren on the
    /// received channel. The beacon would arrive at this frequency (Hz) if the converter did not drift.
    pub fn watch_transponder(&self, beacon: Option<f64>) {
        self.send(Command::Transponder(beacon));
    }

    /// What [`Engine::watch_transponder`] has found out, while it runs.
    pub fn transponder(&self) -> Option<TransponderReport> {
        *lock(&self.shared.transponder)
    }

    /// The SSTV picture that is being received, or the last one. They are found in the sound by themselves in
    /// NFM, AM, USB and LSB, no matter how loud it is played.
    pub fn picture(&self) -> Option<ReceivedPicture> {
        self.shared.pictures.now()
    }

    /// The pictures that were finished since the last call, oldest first.
    pub fn take_pictures(&self) -> Vec<ReceivedPicture> {
        self.shared.pictures.take_finished()
    }

    /// Finds out what kind of signal is between two frequencies in Hz. This takes a few seconds; the answer is in
    /// [`Engine::examination`]. `None` forgets it.
    pub fn examine(&self, part: Option<(f64, f64)>) {
        // At once, so that nobody takes the last answer for the new one.
        self.shared.examination.clear();
        self.send(Command::Examine(part));
    }

    pub fn examination(&self) -> Option<Examination> {
        self.shared.examination.get()
    }

    /// Why a recording could not be made or ended by itself, once.
    pub fn take_record_error(&self) -> Option<String> {
        lock(&self.shared.record_error).take()
    }

    /// A word for the names of the files that are begun from now on, such as what is recorded. Empty for none.
    pub fn label_recordings(&self, label: &str) {
        self.send(Command::RecordLabel(label.to_string()));
    }

    /// The controls of the recording this engine plays, once it does.
    pub fn tape(&self) -> Option<Tape> {
        lock(&self.shared.tape).clone()
    }

    pub fn status(&self) -> Status {
        lock(&self.shared.status).clone()
    }

    /// The spectra since the last call, oldest first.
    pub fn take_spectra(&self) -> Vec<SpectrumFrame> {
        lock(&self.shared.spectra).drain(..).collect()
    }

    /// How loud each tone is in what this receiver hears now, before the volume, in dB below the loudest sound there can
    /// be. The entries are [`HEARD_STEP`] Hz apart, beginning with 0 Hz. Empty until something was heard.
    pub fn heard(&self) -> Vec<f32> {
        lock(&self.shared.heard).clone()
    }

    fn send(&self, command: Command) {
        // Fails only if the worker panicked, and then there is nothing left to control.
        let _ = self.commands.send(command);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// When a recording with this past began, as it is written in the names of files.
fn started(past: Option<&Past>) -> String {
    let earlier = past.map_or(Duration::ZERO, Past::length);
    file::time_stamp(SystemTime::now() - earlier)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn show_heard(spectrum: &mut Spectrum, shared: &Shared, sound: &[f32]) {
    let sound: Vec<Complex32> = sound.iter().map(|s| Complex32::new(*s, 0.0)).collect();
    spectrum.process(&sound, |levels| {
        // A tone has half of its strength on each side of 0 Hz, a quarter of its power.
        let upper = levels[HEARD_BINS / 2..].iter().map(|level| level + 6.0);
        *lock(&shared.heard) = upper.collect();
    });
}

fn spectrum(settings: &Settings) -> Spectrum {
    Spectrum::new(
        settings.sample_rate,
        settings.bins,
        SPECTRUM_FPS,
        settings.window,
    )
}

fn demodulator(settings: &Settings) -> Demodulator {
    let mut demod = Demodulator::new(settings.sample_rate, settings.mode);
    demod.set_offset(settings.frequency - settings.center);
    demod.set_squelch(settings.squelch_db);
    demod.set_processing(settings.processing);
    demod
}

enum Event {
    Connected(ReceiverInfo, Box<dyn Control>),
    Samples(Vec<Complex32>),
    /// Why, and whether it is tried again.
    Lost(String, bool),
}

/// A connection with its own thread, which reconnects until `stop` is set.
struct Session {
    address: String,
    events: MpscReceiver<Event>,
    stop: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
    control: Option<Box<dyn Control>>,
}

impl Session {
    fn open(address: String, again: Arc<AtomicBool>) -> Self {
        let server = address.clone();
        // About a second of samples.
        let (sender, events) = sync_channel(128);
        let stop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicU64::new(0));
        let (stop2, dropped2) = (stop.clone(), dropped.clone());
        std::thread::Builder::new()
            .name("sdr-receive".into())
            .spawn(move || receive(&server, &sender, &stop2, &again, &dropped2))
            .expect("thread");
        Self {
            address,
            events,
            stop,
            dropped,
            control: None,
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(control) = &mut self.control {
            control.close();
        }
    }
}

/// After a connection that lasted so long the attempts are counted anew.
const LONG_ENOUGH: Duration = Duration::from_secs(600);

/// How long to wait before each new attempt. What stands on the own network is back soon. A SpyServer often belongs to
/// somebody else, who may have limited the time or the places so that others get their turn. Owners complain about
/// programs that never stop trying, so there it ends after a few minutes.
fn waits(address: &str) -> Box<dyn Iterator<Item = Duration>> {
    match spyserver::is_address(address) {
        true => Box::new([10, 20, 40, 60, 60].into_iter().map(Duration::from_secs)),
        false => Box::new(std::iter::repeat(Duration::from_secs(2))),
    }
}

fn receive(
    address: &str,
    events: &SyncSender<Event>,
    stop: &AtomicBool,
    again: &AtomicBool,
    dropped: &AtomicU64,
) {
    let mut waits = waits(address);
    while !stop.load(Relaxed) {
        let start = Instant::now();
        let error = match perfect_sdr_source::connect(address) {
            Ok(mut receiver) => {
                if events
                    .send(Event::Connected(receiver.info, receiver.control))
                    .is_err()
                {
                    return;
                }
                read_samples(receiver.stream.as_mut(), events, stop, dropped)
            }
            Err(e) => e.to_string(),
        };
        if start.elapsed() > LONG_ENOUGH {
            waits = self::waits(address);
        }
        let wait = waits.next().filter(|_| again.load(Relaxed));
        let again = wait.is_some();
        if stop.load(Relaxed) || events.send(Event::Lost(error, again)).is_err() || !again {
            return;
        }
        for _ in 0..wait.unwrap_or_default().as_millis() / 100 {
            std::thread::sleep(Duration::from_millis(100));
            if stop.load(Relaxed) {
                return;
            }
        }
    }
}

fn read_samples(
    stream: &mut dyn SampleStream,
    events: &SyncSender<Event>,
    stop: &AtomicBool,
    dropped: &AtomicU64,
) -> String {
    loop {
        let mut samples = Vec::new();
        if let Err(e) = stream.read(&mut samples) {
            return e.to_string();
        }
        if stop.load(Relaxed) {
            return String::new();
        }
        match events.try_send(Event::Samples(samples)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                dropped.fetch_add(1, Relaxed);
            }
            Err(TrySendError::Disconnected(_)) => return String::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Sound,
    Signal,
}

struct Worker {
    settings: Settings,
    shared: Arc<Shared>,
    demod: Demodulator,
    offset: OffsetFilter,
    spectrum: Spectrum,
    heard: Spectrum,
    audio: rtrb::Producer<f32>,
    samples_audio: Vec<f32>,
    /// Sound of the channel with pictures, which nobody hears.
    unheard: Vec<f32>,
    session: Option<Session>,
    /// Whether a lost connection is tried again.
    reconnect: Arc<AtomicBool>,
    /// Center and sample rate of a recording, which has no others.
    fixed: Option<(f64, u32)>,
    /// The sample rates of the receiver, if not all are possible.
    rates: Vec<Rate>,
    /// Whether it belongs to somebody else and serves several people.
    is_shared: bool,
    reach: Option<Reach>,
    settle_until: Instant,
    delivery: Delivery,
    /// Whether samples were left out because the band was changed. They do not count as lost.
    has_gap: bool,
    /// How often a slow connection may still be replaced.
    fresh_starts: u32,
    /// Chosen sample rate, and whether it may be lowered.
    wanted: (u32, bool),
    pace: Pace,
    sound_file: Option<Recorder>,
    signal_file: Option<Recorder>,
    /// Where the raw signal is recorded, also between two files.
    signal_folder: Option<PathBuf>,
    /// At the end of the names of new files, with a `_` before it.
    label: String,
    /// Where the next file with the raw signal begins, if it is not the present.
    signal_from: Option<Instant>,
    /// Files that take no more but are not complete yet.
    ending: Vec<(Kind, Recorder)>,
    history: History,
    /// How much earlier recordings begin.
    lead: Duration,
    /// Plays the past instead of the present.
    replay: Option<Replay>,
    television: Television,
    picture_mode: Option<PictureMode>,
    /// `None` looks for pictures in what is heard.
    picture_channel: Option<PictureChannel>,
    /// Receives this channel while the radio receives its part of the band.
    picture_demod: Option<Demodulator>,
    /// Where the beacon of QO-100 is expected, and who looks for it.
    beacon: Option<f64>,
    lookout: Option<Lookout>,
    /// Looks at a signal somebody wants to know more about.
    examiner: Option<Examiner>,
}

impl Worker {
    fn run(mut self, commands: MpscReceiver<Command>) {
        loop {
            // Without a session there is little to do but wait for a command.
            let first = if self.session.is_some() {
                None
            } else if self.replay.is_some() || !self.ending.is_empty() {
                commands.recv_timeout(Duration::from_millis(20)).ok()
            } else {
                match commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => return,
                }
            };
            let mut changed = false;
            for command in first.into_iter().chain(commands.try_iter()) {
                if matches!(command, Command::Shutdown) {
                    return;
                }
                self.command(command);
                changed = true;
            }
            if changed {
                lock(&self.shared.status).settings = self.settings.clone();
            }
            self.play_past();
            self.complete_files();
            let Some(session) = &self.session else {
                continue;
            };
            match session.events.recv_timeout(Duration::from_millis(20)) {
                Ok(event) => self.event(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.session = None,
            }
        }
    }

    fn command(&mut self, command: Command) {
        let before = self.settings.clone();
        let (frequency, mode) = self.watched();
        match command {
            Command::Connect(address) => {
                self.fresh_starts = FRESH_STARTS;
                self.pace = Pace::new();
                (self.rates, self.is_shared) = (Vec::new(), false);
                if self.wanted.0 != 0 {
                    self.use_wanted_rate();
                }
                self.open(address);
            }
            Command::Disconnect => {
                self.television.give(Order::End);
                self.examiner = None;
                self.session = None;
                self.replay = None;
                *lock(&self.shared.tape) = None;
                self.set_connection(Connection::Disconnected);
            }
            Command::Frequency(hz) => self.settings.tune(hz),
            Command::Center(hz) => {
                self.settings.center = possible_center(hz, self.settings.sample_rate as f64);
                let reach = self.settings.reach();
                let center = self.settings.center;
                self.settings.frequency = self
                    .settings
                    .frequency
                    .clamp(center - reach, center + reach);
            }
            Command::SampleRate(rate, adapt) => {
                if SAMPLE_RATES.contains(&rate) && self.wanted != (rate, adapt) {
                    self.wanted = (rate, adapt);
                    self.pace = Pace::new();
                    self.use_wanted_rate();
                }
            }
            Command::Mode(mode) => {
                self.settings.mode = mode;
                self.settings.tune(self.settings.frequency);
            }
            Command::Gain(gain) => self.settings.gain = gain,
            Command::Correction(ppm) => {
                self.settings.correction_ppm = ppm.clamp(-MAX_CORRECTION, MAX_CORRECTION);
            }
            Command::Reconnect(on) => self.reconnect.store(on, Relaxed),
            Command::Squelch(level) => self.settings.squelch_db = level,
            Command::Volume(volume) => self.settings.volume = volume.clamp(0.0, 1.0),
            Command::Analysis(bins, window)
                if bins.is_power_of_two() && (256..=65536).contains(&bins) =>
            {
                (self.settings.bins, self.settings.window) = (bins, window)
            }
            Command::Analysis(..) => {}
            Command::Processing(processing) => self.settings.processing = processing,
            Command::RecordSound(None) => {
                let file = self.sound_file.take();
                self.finish(Kind::Sound, file);
            }
            Command::RecordSound(Some((folder, format))) => {
                let file = self.sound_file.take();
                self.finish(Kind::Sound, file);
                let past = self.recording_start().map(|t| self.history.since(t));
                let name = format!(
                    "{}_{}Hz_{}{}",
                    started(past.as_ref()),
                    self.settings.frequency,
                    self.settings.mode.label(),
                    self.label
                );
                let settings = self.settings.clone();
                let past: Early = match past {
                    Some(past) => Box::new(past.sound(settings)),
                    None => Box::new(std::iter::empty()),
                };
                match Recorder::start(&folder, &name, format, 1, AUDIO_RATE, past) {
                    Ok(file) => self.sound_file = Some(file),
                    Err(e) => self.record_failed(&e),
                }
                self.show_files();
            }
            Command::RecordSignal(folder) => {
                let file = self.signal_file.take();
                self.finish(Kind::Signal, file);
                self.signal_from = folder.as_ref().and_then(|_| self.recording_start());
                self.signal_folder = folder;
            }
            Command::RecordLabel(label) => {
                let allowed = |c: char| c.is_alphanumeric() || " -.".contains(c);
                let label: String = label.chars().filter(|c| allowed(*c)).collect();
                self.label = match label.trim() {
                    "" => String::new(),
                    label => format!("_{label}"),
                };
            }
            Command::History(keep, lead) => {
                self.lead = lead;
                self.history.set_length(keep.max(lead));
                self.show_past();
            }
            Command::Rewind(time) => {
                self.replay = time.and_then(|t| Replay::start(&self.history, t));
                self.show_past();
            }
            Command::PictureMode(mode) => {
                // An interface may send it all the time.
                if self.picture_mode != mode {
                    self.picture_mode = mode;
                    self.television.give(Order::Mode(mode));
                }
            }
            Command::PictureChannel(channel) => self.picture_channel = channel,
            Command::Transponder(beacon) => self.beacon = beacon,
            Command::Examine(part) => {
                let (shared, settings) = (&self.shared.examination, &self.settings);
                self.examiner = part.and_then(|p| Examiner::start(shared.clone(), settings, p));
            }
            Command::Shutdown => {}
        }
        self.stay_in_the_recording();
        self.stay_in_reach();
        if self.settings.center != before.center && self.replay.take().is_some() {
            self.show_past();
        }
        self.apply(&before);
        self.look_out();
        // A little further is still the same station, for example a satellite that moves.
        let now = self.watched();
        if now.1 != mode || (now.0 - frequency).abs() > 3e3 {
            self.television.give(Order::End);
        }
    }

    /// Frequency and mode of the channel in which pictures are looked for.
    fn watched(&self) -> (f64, Mode) {
        self.picture_channel
            .map_or((self.settings.frequency, self.settings.mode), |c| {
                (c.frequency, c.mode)
            })
    }

    /// Brings the receiver for pictures on another channel up to date.
    fn tune_pictures(&mut self, rate_changed: bool) {
        let was_there = self.picture_demod.is_some();
        let old = self.picture_demod.take().filter(|_| !rate_changed);
        let Some(channel) = self.picture_channel else {
            return;
        };
        let settings = Settings {
            frequency: channel.frequency,
            mode: channel.mode,
            processing: channel.processing,
            squelch_db: None,
            ..self.settings.clone()
        };
        let offset = settings.frequency - settings.center;
        if offset.abs() > settings.reach() {
            if was_there {
                self.television.give(Order::End);
            }
            return;
        }
        self.picture_demod = Some(match old.filter(|d| d.mode() == settings.mode) {
            Some(mut demod) => {
                demod.set_offset(offset);
                demod.set_processing(settings.processing);
                demod
            }
            None => demodulator(&settings),
        });
    }

    /// Keeps the watch over the transponder up to date.
    fn look_out(&mut self) {
        let Some(beacon) = self.beacon else {
            self.lookout = None;
            return;
        };
        let settings = &self.settings;
        let width = settings
            .processing
            .width
            .unwrap_or(settings.mode.bandwidth()) as f32;
        // The siren may be a little beside the voice.
        const MARGIN: f32 = 500.0;
        let edges = match settings.mode {
            Mode::Usb => (-MARGIN, width.min(3000.0) + MARGIN),
            Mode::Lsb => (-width.min(3000.0) - MARGIN, MARGIN),
            _ => (
                -width.min(3000.0) / 2.0 - MARGIN,
                width.min(3000.0) / 2.0 + MARGIN,
            ),
        };
        let reception = Reception {
            sample_rate: settings.sample_rate,
            center: settings.center,
            beacon,
            heard: Heard {
                frequency: settings.frequency,
                edges,
            },
        };
        match &mut self.lookout {
            Some(lookout) => lookout.set(reception),
            None => {
                self.lookout = Some(Lookout::start(reception, self.shared.transponder.clone()));
            }
        }
    }

    /// A recording cannot be tuned, only the receiver inside of its band.
    fn stay_in_the_recording(&mut self) {
        if let Some((center, rate)) = self.fixed {
            let settings = &mut self.settings;
            (settings.center, settings.sample_rate, settings.width) = (center, rate, None);
            let reach = settings.reach();
            settings.frequency = settings.frequency.clamp(center - reach, center + reach);
        }
    }

    /// The highest rate that may be used, which depends on whose receiver it is.
    fn highest_rate(&self) -> u32 {
        match self.wanted {
            (0, _) => self.settings.sample_rate,
            (rate, true) if self.is_shared => rate.min(MODEST_RATE),
            (rate, _) => rate,
        }
    }

    fn use_wanted_rate(&mut self) {
        self.use_rate(self.highest_rate());
    }

    /// Takes this sample rate, or the next lower one that the receiver has.
    fn use_rate(&mut self, rate: u32) {
        let known = self.rates.iter().rev().find(|r| r.rate <= rate);
        let settings = &mut self.settings;
        (settings.sample_rate, settings.width) = match known.or(self.rates.first()) {
            Some(known) => (known.rate, Some(known.width)),
            None => (rate, None),
        };
        settings.tune(settings.frequency);
    }

    /// The owner of a receiver may allow only a part of the band, and others may move it.
    fn stay_in_reach(&mut self) {
        if let Some(reach) = self.reach {
            let settings = &mut self.settings;
            settings.center = settings.center.clamp(reach.centers.0, reach.centers.1);
            let half = settings.received() / 2.0;
            settings.frequency = settings
                .frequency
                .clamp(settings.center - half, settings.center + half);
        }
    }

    /// Finds out whether something else is possible now than before.
    fn follow_reach(&mut self) {
        let control = self.session.as_ref().and_then(|s| s.control.as_ref());
        let Some(reach) = control.and_then(|c| c.reach()) else {
            return;
        };
        if self.reach == Some(reach) {
            return;
        }
        self.reach = Some(reach);
        let before = self.settings.clone();
        self.stay_in_reach();
        self.apply(&before);
        self.look_out();
        let mut status = lock(&self.shared.status);
        status.settings = self.settings.clone();
        if let Some(receiver) = &mut status.receiver {
            (receiver.range, receiver.gain_is_fixed) = (reach.range, reach.gain_is_fixed);
        }
    }

    fn open(&mut self, address: String) {
        // Close the old connection first: the server accepts only one.
        self.session = None;
        self.fixed = None;
        self.reach = None;
        *lock(&self.shared.tape) = None;
        self.session = Some(Session::open(address, self.reconnect.clone()));
        self.set_connection(Connection::Connecting);
    }

    /// Replaces a slow connection by a new one, see [`FRESH_STARTS`].
    fn check_delivery(&mut self, delivery: f32) {
        if delivery >= SLOW {
            self.fresh_starts = FRESH_STARTS;
        } else if !self.is_shared
            && !self.pace.is_trying()
            && self.fresh_starts > 0
            && self.reconnect.load(Relaxed)
            && let Some(address) = self.session.as_ref().map(|s| s.address.clone())
        {
            self.fresh_starts -= 1;
            self.open(address);
            return;
        }
        if !self.wanted.1 {
            return;
        }
        let rates: Vec<u32> = match self.rates.is_empty() {
            true => SAMPLE_RATES.to_vec(),
            false => self.rates.iter().map(|r| r.rate).collect(),
        };
        let highest = self.highest_rate();
        // A change of the rate leaves a gap, which would spoil a recording or a picture.
        let hold = self.sound_file.is_some()
            || self.signal_folder.is_some()
            || self.shared.pictures.now().is_some();
        let rate = self.settings.sample_rate;
        if let Some(rate) = self.pace.second(delivery, (rate, &rates), highest, hold) {
            self.fresh_starts = FRESH_STARTS;
            let before = self.settings.clone();
            self.use_rate(rate);
            self.stay_in_reach();
            self.apply(&before);
            self.look_out();
            lock(&self.shared.status).settings = self.settings.clone();
        }
    }

    /// Passes the differences on to the receiver and the signal processing.
    fn apply(&mut self, before: &Settings) {
        let new = &self.settings;
        let rate_changed = new.sample_rate != before.sample_rate;
        let center_changed =
            new.center != before.center || new.correction_ppm != before.correction_ppm;
        if rate_changed || new.mode != before.mode {
            self.demod = demodulator(new);
        } else {
            self.demod.set_offset(new.frequency - new.center);
            self.demod.set_squelch(new.squelch_db);
            self.demod.set_processing(new.processing);
        }
        if rate_changed {
            self.offset = OffsetFilter::new(new.sample_rate);
            self.delivery = Delivery::new();
        }
        if rate_changed || (new.bins, new.window) != (before.bins, before.window) {
            self.spectrum = spectrum(new);
        }
        if rate_changed || center_changed {
            self.spectrum.reset();
            self.examiner = None;
            self.has_gap = true;
            self.settle_until = Instant::now() + SETTLE_TIME;
            let file = self.signal_file.take();
            self.finish(Kind::Signal, file);
        }
        self.tune_pictures(rate_changed);
        let new = &self.settings;
        let Some(control) = self.session.as_mut().and_then(|s| s.control.as_mut()) else {
            return;
        };
        // A failed write also ends the reading thread, which reports the reason and reconnects.
        if rate_changed {
            let _ = control.set_sample_rate(new.sample_rate);
        }
        if rate_changed || center_changed {
            let _ = control.set_frequency(new.tuner());
        }
        if new.gain != before.gain {
            let _ = control.set_gain(new.gain);
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Connected(info, mut control) => {
                if let Some((center, rate)) = info.fixed {
                    if !play::is_possible(rate) {
                        self.session = None;
                        let reason = "this sample rate cannot be played".into();
                        return self.set_connection(Connection::Lost(reason));
                    }
                    let before = self.settings.clone();
                    self.fixed = Some((center, rate));
                    self.stay_in_the_recording();
                    self.apply(&before);
                    self.look_out();
                    *lock(&self.shared.tape) = control.tape();
                    lock(&self.shared.status).settings = self.settings.clone();
                }
                if self.rates != info.rates {
                    let before = self.settings.clone();
                    self.rates = info.rates.clone();
                    self.is_shared = info.is_shared;
                    self.use_wanted_rate();
                    self.apply(&before);
                    self.look_out();
                    lock(&self.shared.status).settings = self.settings.clone();
                }
                let _ = control.set_sample_rate(self.settings.sample_rate);
                let _ = control.set_frequency(self.settings.tuner());
                let _ = control.set_gain(self.settings.gain);
                self.settle_until = Instant::now() + SETTLE_TIME;
                if let Some(session) = &mut self.session {
                    session.control = Some(control);
                }
                self.delivery = Delivery::new();
                let mut status = lock(&self.shared.status);
                status.receiver = Some(info);
                status.delivery = 1.0;
                drop(status);
                self.set_connection(Connection::Connected);
            }
            Event::Lost(reason, true) => {
                self.reach = None;
                if let Some(session) = &mut self.session {
                    session.control = None;
                }
                self.set_connection(Connection::Retrying(reason));
            }
            Event::Lost(reason, false) => {
                self.session = None;
                self.set_connection(Connection::Lost(reason));
            }
            Event::Samples(mut samples) => {
                self.samples(&mut samples);
                self.follow_reach();
            }
        }
    }

    fn samples(&mut self, samples: &mut [Complex32]) {
        let settling = Instant::now() < self.settle_until;
        if settling {
            self.offset.reset();
        }
        let block = (!settling && self.history.is_on()).then(|| {
            let (center, rate) = (self.settings.center, self.settings.sample_rate);
            Block::new(Instant::now(), center, rate, samples)
        });
        self.offset.process(samples);
        self.samples_audio.clear();
        self.demod.process(samples, &mut self.samples_audio);
        // A perceived loudness that follows the slider evenly.
        let volume = if settling {
            0.0
        } else {
            self.settings.volume * self.settings.volume
        };
        for sample in self.samples_audio.iter().filter(|_| self.replay.is_none()) {
            // Full means nobody is listening; then the audio is not needed either.
            let _ = self.audio.push((sample * volume).clamp(-1.0, 1.0));
        }
        if self.replay.is_none() && !settling {
            show_heard(&mut self.heard, &self.shared, &self.samples_audio);
        }
        self.record(samples, settling);
        if let Some(block) = block {
            self.history.push(block);
        }
        if let Some(lookout) = &mut self.lookout {
            lookout.give(samples, settling);
        }
        let (watched, _) = self.watched();
        let sound = match (&mut self.picture_demod, self.picture_channel) {
            (_, None) => self.demod.plain(),
            // Its band is not received at the moment.
            (None, Some(_)) => &[],
            (Some(demod), Some(_)) => {
                self.unheard.clear();
                demod.process(samples, &mut self.unheard);
                demod.plain()
            }
        };
        if !sound.is_empty() {
            let sound = match settling {
                true => vec![0.0; sound.len()],
                false => sound.to_vec(),
            };
            self.television.give(Order::Sound(sound, watched));
        }
        if !settling && self.examiner.as_mut().is_some_and(|e| !e.give(samples)) {
            self.examiner = None;
        }
        if !settling {
            let (center, sample_rate) = (self.settings.center, self.settings.sample_rate);
            self.spectrum.process(samples, |levels| {
                let mut queue = lock(&self.shared.spectra);
                if queue.len() == SPECTRUM_QUEUE {
                    queue.pop_front();
                }
                queue.push_back(SpectrumFrame {
                    center,
                    sample_rate,
                    levels,
                });
            });
        }
        if std::mem::take(&mut self.has_gap) {
            self.delivery = Delivery::new();
        }
        let delivery = self
            .delivery
            .update(samples.len(), self.settings.sample_rate);
        let state = self.demod.state();
        let mut status = lock(&self.shared.status);
        status.level_db = state.level_db;
        status.squelch_open = state.open;
        if self.fixed.is_none() {
            status.delivery = delivery.unwrap_or(status.delivery);
        }
        status.dropped = self.session.as_ref().map_or(0, |s| s.dropped.load(Relaxed));
        drop(status);
        self.show_past();
        self.show_files();
        // A recording that is paused is not a slow network.
        if let Some(delivery) = delivery.filter(|_| self.fixed.is_none()) {
            self.check_delivery(delivery);
        }
    }

    /// Adds the newest samples to the recordings.
    fn record(&mut self, samples: &[Complex32], settling: bool) {
        if let Some(file) = &mut self.sound_file {
            // While settling it is the sound of another frequency.
            let part = if settling { 0.0 } else { 1.0 };
            let block = self.samples_audio.iter().map(|x| value(x * part));
            if let Err(e) = file.push(block.collect()) {
                self.sound_file = None;
                self.record_failed(&e);
            }
        }
        if settling {
            return;
        }
        if let (None, Some(folder)) = (&self.signal_file, &self.signal_folder) {
            let (center, rate) = (self.settings.center, self.settings.sample_rate);
            let from = self.signal_from.take();
            let past = from.map(|t| self.history.since_on_this_band(t, center, rate));
            let name = format!("{}_{center}Hz_IQ{}", started(past.as_ref()), self.label);
            let past: Early = match past {
                Some(past) => Box::new(past.signal()),
                None => Box::new(std::iter::empty()),
            };
            match Recorder::start(folder, &name, Format::Wav, 2, rate, past) {
                Ok(file) => self.signal_file = Some(file),
                Err(e) => {
                    self.signal_folder = None;
                    self.record_failed(&e);
                }
            }
        }
        if let Some(file) = &mut self.signal_file {
            let block = samples.iter().flat_map(|x| [value(x.re), value(x.im)]);
            if let Err(e) = file.push(block.collect()) {
                self.signal_file = None;
                self.signal_folder = None;
                self.record_failed(&e);
            }
        }
    }

    /// Where a recording that is started now begins, if that is not the present.
    fn recording_start(&self) -> Option<Instant> {
        match &self.replay {
            Some(replay) => Some(replay.position()),
            None if self.lead.is_zero() || !self.history.is_on() => None,
            None => Instant::now().checked_sub(self.lead),
        }
    }

    /// Plays the part of the past that is due.
    fn play_past(&mut self) {
        let Some(replay) = &mut self.replay else {
            return;
        };
        let volume = self.settings.volume * self.settings.volume;
        let goes_on = replay.play(&self.history, &self.settings, |sound| {
            show_heard(&mut self.heard, &self.shared, sound);
            for sample in sound {
                let _ = self.audio.push((sample * volume).clamp(-1.0, 1.0));
            }
        });
        if !goes_on {
            self.replay = None;
        }
        self.show_past();
    }

    fn show_past(&self) {
        let mut status = lock(&self.shared.status);
        status.kept = self.history.range();
        status.past = self.replay.as_ref().map(Replay::position);
    }

    /// The rest of the file is written while the reception goes on.
    fn finish(&mut self, kind: Kind, file: Option<Recorder>) {
        self.ending.extend(file.map(|f| (kind, f)));
        self.complete_files();
    }

    fn complete_files(&mut self) {
        if self.ending.is_empty() {
            return;
        }
        for (kind, mut file) in std::mem::take(&mut self.ending) {
            if !file.end() {
                self.ending.push((kind, file));
            } else if let Err(e) = file.finish() {
                self.record_failed(&e);
            }
        }
        self.show_files();
    }

    fn record_failed(&mut self, error: &std::io::Error) {
        *lock(&self.shared.record_error) = Some(error.to_string());
    }

    fn show_files(&mut self) {
        let mut status = lock(&self.shared.status);
        let ending = |kind| self.ending.iter().find(|e| e.0 == kind).map(|e| &e.1);
        let sound = self.sound_file.as_ref().or(ending(Kind::Sound));
        let signal = self.signal_file.as_ref().or(ending(Kind::Signal));
        status.sound_file = sound.map(Recorder::state);
        status.signal_file = signal.map(Recorder::state);
    }

    fn set_connection(&mut self, connection: Connection) {
        lock(&self.shared.status).connection = connection;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuning_moves_the_band_only_when_needed() {
        let mut s = Settings::default();
        assert_eq!(s.center, 99_760_000.0);
        s.tune(99_500_000.0);
        assert_eq!(s.center, 99_760_000.0);
        s.tune(145_500_000.0);
        assert_eq!(s.center, 145_260_000.0);
        // Downwards the frequency is in the lower half.
        s.tune(100_000_000.0);
        assert_eq!(s.center, 100_240_000.0);
        // Up to 24 MHz the whole band is received without the tuner, from there on with it.
        s.tune(24_100_000.0);
        assert_eq!(s.center, 24_340_000.0);
        s.tune(23_990_000.0);
        assert_eq!(s.center, 23_750_000.0);
        s.tune(24_000_000.0);
        assert_eq!(s.center, 24_240_000.0);
        // There is nothing below zero.
        s.tune(5.0);
        assert_eq!((s.frequency, s.center), (100_000.0, 480_000.0));
        s.sample_rate = 2_400_000;
        s.tune(500_000.0);
        assert_eq!((s.frequency, s.center), (500_000.0, 1_200_000.0));
    }

    #[test]
    fn a_narrow_band_has_the_station_in_the_middle() {
        let mut s = Settings {
            sample_rate: 480_000,
            width: Some(300_000),
            ..Default::default()
        };
        s.tune(98_000_000.0);
        assert_eq!(s.center, 98_000_000.0);
        s.mode = Mode::Nfm;
        s.tune(98_100_000.0);
        assert_eq!(s.center, 98_000_000.0, "it is received already");
        s.tune(98_200_000.0);
        assert_eq!(s.center, 98_125_000.0);
    }

    #[test]
    fn does_not_bother_the_servers_of_others() {
        let all: Vec<u64> = waits("sdr://radio.local").map(|w| w.as_secs()).collect();
        assert_eq!(all, [10, 20, 40, 60, 60]);
        assert_eq!(waits("radio.local").take(1000).count(), 1000);
    }

    #[test]
    fn a_fast_clock_is_told_less() {
        let mut settings = Settings {
            center: 145e6,
            correction_ppm: 20.0,
            ..Default::default()
        };
        // The clock makes 145 MHz of it again.
        assert_eq!(settings.tuner(), 144_997_100);
        settings.correction_ppm = -20.0;
        assert_eq!(settings.tuner(), 145_002_900);
        settings.correction_ppm = 0.0;
        assert_eq!(settings.tuner(), 145_000_000);
        // The way in is chosen by what is received.
        (settings.center, settings.correction_ppm) = (DIRECT_BELOW as f64, 100.0);
        assert_eq!(settings.tuner(), DIRECT_BELOW);
        (settings.center, settings.correction_ppm) = (DIRECT_BELOW as f64 - 1.0, -100.0);
        assert_eq!(settings.tuner(), DIRECT_BELOW - 1);
    }

    #[test]
    fn knows_what_fits_into_the_band() {
        let fits = |hz, mode| is_received(hz, 100e6, 2.4e6, mode);
        assert!(fits(101.0e6, Mode::Wfm) && !fits(101.05e6, Mode::Wfm));
        assert!(fits(101.05e6, Mode::Nfm) && !fits(98.8e6, Mode::Nfm));
        // On the other side of the limit for shortwave.
        assert!(!is_received(23.9e6, 24.1e6, 2.4e6, Mode::Am));
    }
}
