// SPDX-License-Identifier: MPL-2.0

//! Recordings as receivers: a WAV file with I and Q is played at the speed it was received.
//!
//! The address is `file:` and the path. Such a receiver cannot be tuned; it always receives the band of the recording.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use num_complex::Complex32;

use crate::{Control, Gain, Receiver, ReceiverInfo, SampleStream};

const START: &str = "file:";
/// Samples of one read, 3 ms at 2.4 MS/s.
const BLOCK: usize = 8192;
/// How often a paused player looks whether it goes on.
const PAUSE: Duration = Duration::from_millis(10);
/// If the computer was busy for longer, the time is not made up for.
const LATE: Duration = Duration::from_millis(500);

pub fn is_address(address: &str) -> bool {
    address.starts_with(START)
}

pub fn address(path: &Path) -> String {
    format!("{START}{}", path.display())
}

/// The controls of a player: where it is, pause, jumping and repeating. All copies are the same player.
#[derive(Clone)]
pub struct Tape(Arc<Mutex<State>>);

struct State {
    rate: u32,
    length: u64,
    at: u64,
    jump: Option<u64>,
    paused: bool,
    repeat: bool,
    closed: bool,
    due: Instant,
}

/// What a player does next.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Go to this place first, if there is one, and read on.
    Read(Option<u64>),
    Closed,
}

impl Tape {
    /// `length` in samples.
    pub fn new(rate: u32, length: u64) -> Self {
        Self(Arc::new(Mutex::new(State {
            rate,
            length,
            at: 0,
            jump: None,
            paused: false,
            repeat: false,
            closed: false,
            due: Instant::now(),
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// In seconds.
    pub fn position(&self) -> f64 {
        let state = self.state();
        state.jump.unwrap_or(state.at) as f64 / state.rate as f64
    }

    /// In seconds.
    pub fn length(&self) -> f64 {
        let state = self.state();
        state.length as f64 / state.rate as f64
    }

    pub fn is_paused(&self) -> bool {
        self.state().paused
    }

    /// Playing on at the end begins at the start.
    pub fn set_paused(&self, paused: bool) {
        let mut state = self.state();
        if state.paused && !paused && state.jump.unwrap_or(state.at) >= state.length {
            state.jump = Some(0);
        }
        state.paused = paused;
    }

    pub fn set_repeat(&self, repeat: bool) {
        self.state().repeat = repeat;
    }

    /// Goes to a moment, as far as there is one.
    pub fn go_to(&self, seconds: f64) {
        let mut state = self.state();
        let place = (seconds.max(0.0) * state.rate as f64) as u64;
        state.jump = Some(place.min(state.length));
    }

    pub fn close(&self) {
        self.state().closed = true;
    }

    pub fn is_closed(&self) -> bool {
        self.state().closed
    }

    /// Waits until the next part is due.
    pub fn wait(&self) -> Step {
        loop {
            let mut state = self.state();
            if state.closed {
                return Step::Closed;
            }
            if state.at >= state.length && state.jump.is_none() {
                match state.repeat && state.length > 0 {
                    true => state.jump = Some(0),
                    false => state.paused = true,
                }
            }
            let now = Instant::now();
            let mut rest = PAUSE;
            if state.paused {
                state.due = now;
            } else {
                rest = state.due.saturating_duration_since(now);
                if rest.is_zero() {
                    if now - state.due > LATE {
                        state.due = now;
                    }
                    let jump = state.jump.take();
                    state.at = jump.unwrap_or(state.at);
                    if state.at < state.length {
                        return Step::Read(jump);
                    }
                    continue;
                }
            }
            drop(state);
            std::thread::sleep(rest.min(PAUSE));
        }
    }

    /// Notes that so many samples were played, which end at this place. None are the end of the file, whatever its
    /// header says.
    pub fn played(&self, count: usize, at: u64) {
        let mut state = self.state();
        if count == 0 {
            state.length = at;
        }
        state.at = at;
        let time = Duration::from_secs_f64(count as f64 / state.rate as f64);
        state.due += time;
    }
}

/// Reads WAV files with 8, 16, 24 or 32 bits, also RF64 beyond 4 GB.
pub struct WavFile {
    file: BufReader<File>,
    start: u64,
    pub channels: u16,
    pub rate: u32,
    /// In samples of all channels.
    pub length: u64,
    bytes: u16,
    float: bool,
    buffer: Vec<u8>,
}

impl WavFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        let wrong = |text: &str| io::Error::new(io::ErrorKind::InvalidData, text.to_string());
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut file = BufReader::with_capacity(1 << 17, file);
        let mut head = [0; 12];
        file.read_exact(&mut head)
            .map_err(|_| wrong("this is not a WAV file"))?;
        if !matches!(&head[..4], b"RIFF" | b"RF64") || &head[8..] != b"WAVE" {
            return Err(wrong("this is not a WAV file"));
        }
        let (mut format, mut long) = (None, None);
        loop {
            let mut head = [0; 8];
            file.read_exact(&mut head)
                .map_err(|_| wrong("the WAV file has no sound"))?;
            let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            match &head[..4] {
                b"data" => {
                    let start = file.stream_position()?;
                    let (channels, rate, bits, kind) =
                        format.ok_or_else(|| wrong("the WAV file does not say what it has"))?;
                    let float = kind == 3 && bits == 32;
                    if channels == 0
                        || rate == 0
                        || !(float || kind == 1 && matches!(bits, 8 | 16 | 24 | 32))
                    {
                        return Err(wrong("this kind of WAV file cannot be played"));
                    }
                    let said = match length {
                        u32::MAX => long.unwrap_or(u64::MAX),
                        _ => length as u64,
                    };
                    let bytes = bits / 8;
                    // A recording that was cut off by a crash has more than its header knows, or less.
                    let there = size - start;
                    let used = if said == 0 { there } else { said.min(there) };
                    return Ok(Self {
                        file,
                        start,
                        channels,
                        rate,
                        length: used / (bytes as u64 * channels as u64),
                        bytes,
                        float,
                        buffer: Vec::new(),
                    });
                }
                b"fmt " | b"ds64" if (16..=4096).contains(&length) => {
                    let mut part = vec![0; length as usize + length as usize % 2];
                    file.read_exact(&mut part)?;
                    let two = |i: usize| u16::from_le_bytes([part[i], part[i + 1]]);
                    if &head[..4] == b"ds64" {
                        long = part[8..16].try_into().ok().map(u64::from_le_bytes);
                    } else {
                        let rate = u32::from_le_bytes([part[4], part[5], part[6], part[7]]);
                        // The long form says the kind further behind.
                        let kind = match two(0) {
                            0xfffe if part.len() >= 26 => two(24),
                            kind => kind,
                        };
                        format = Some((two(2), rate, two(14), kind));
                    }
                }
                _ => file.seek_relative(length as i64 + length as i64 % 2)?,
            }
        }
    }

    pub fn go_to(&mut self, sample: u64) -> io::Result<()> {
        let size = self.bytes as u64 * self.channels as u64;
        self.file
            .seek(SeekFrom::Start(self.start + sample.min(self.length) * size))?;
        Ok(())
    }

    /// Replaces `values`, -1 to 1 and one channel after the other, by at most `count` samples of all channels.
    pub fn read(&mut self, count: usize, values: &mut Vec<f32>) -> io::Result<()> {
        let size = self.bytes as usize * self.channels as usize;
        self.buffer.resize(count * size, 0);
        let mut filled = 0;
        while filled < self.buffer.len() {
            match self.file.read(&mut self.buffer[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        let whole = &self.buffer[..filled - filled % size];
        values.clear();
        values.extend(whole.chunks(self.bytes as usize).map(|b| match b {
            [a] => (*a as f32 - 128.0) / 128.0,
            [a, b] => i16::from_le_bytes([*a, *b]) as f32 / 32_768.0,
            [a, b, c] => (i32::from_le_bytes([0, *a, *b, *c]) >> 8) as f32 / 8_388_608.0,
            [a, b, c, d] if self.float => f32::from_le_bytes([*a, *b, *c, *d]),
            [a, b, c, d] => i32::from_le_bytes([*a, *b, *c, *d]) as f32 / 2_147_483_648.0,
            _ => 0.0,
        }));
        Ok(())
    }
}

/// The frequency in a name such as `20261224_040506Z_145800000Hz_IQ.wav`, in Hz. Other programs write `145800kHz` too.
pub fn frequency_in(name: &str) -> Option<f64> {
    [("kHz", 1e3), ("Hz", 1.0)]
        .into_iter()
        .find_map(|(unit, factor)| {
            let before = &name[..name.find(unit)?];
            let digits = before.len() - before.bytes().rev().take_while(u8::is_ascii_digit).count();
            before[digits..].parse::<f64>().ok().map(|f| f * factor)
        })
}

/// Opens a recording of a band and tells its center in Hz.
pub fn open(path: &Path) -> io::Result<(WavFile, f64)> {
    let wrong = |text: &str| io::Error::new(io::ErrorKind::InvalidData, text.to_string());
    let file = WavFile::open(path)?;
    if file.channels != 2 {
        return Err(wrong("this is a recording of sound, not of a band"));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let center = frequency_in(&name).ok_or_else(|| {
        wrong("the name of the file does not say its frequency, such as 145800000Hz")
    })?;
    Ok((file, center))
}

pub(crate) fn connect(address: &str) -> io::Result<Receiver> {
    let path = Path::new(address.strip_prefix(START).unwrap_or(address));
    let (file, center) = open(path)?;
    let tape = Tape::new(file.rate, file.length);
    let half = file.rate as f64 / 2.0;
    Ok(Receiver {
        info: ReceiverInfo {
            name: "Recording".into(),
            gains: Vec::new(),
            gain_count: 0,
            range: (center - half, center + half),
            fixed: Some((center, file.rate)),
            bypass: false,
            gain_is_fixed: false,
            rates: Vec::new(),
            is_shared: false,
        },
        stream: Box::new(FileStream {
            file,
            tape: tape.clone(),
            at: 0,
            values: Vec::new(),
        }),
        control: Box::new(FileControl(tape)),
    })
}

struct FileStream {
    file: WavFile,
    tape: Tape,
    at: u64,
    values: Vec<f32>,
}

impl SampleStream for FileStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        loop {
            match self.tape.wait() {
                Step::Closed => return Err(io::Error::other("closed")),
                Step::Read(Some(place)) => {
                    self.file.go_to(place)?;
                    self.at = place;
                }
                Step::Read(None) => {}
            }
            self.file.read(BLOCK, &mut self.values)?;
            let count = self.values.len() / 2;
            self.at += count as u64;
            self.tape.played(count, self.at);
            if count > 0 {
                samples.clear();
                samples.extend(self.values.chunks(2).map(|v| Complex32::new(v[0], v[1])));
                return Ok(());
            }
        }
    }
}

struct FileControl(Tape);

impl Control for FileControl {
    fn set_frequency(&mut self, _: u64) -> io::Result<()> {
        Ok(())
    }

    fn set_sample_rate(&mut self, _: u32) -> io::Result<()> {
        Ok(())
    }

    fn set_gain(&mut self, _: Gain) -> io::Result<()> {
        Ok(())
    }

    fn close(&mut self) {
        self.0.close();
    }

    fn tape(&self) -> Option<Tape> {
        Some(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, rate: u32, values: &[i16]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVEJUNK\x03\0\0\0abc\0fmt \x10\0\0\0\x01\0".to_vec();
        bytes.extend(channels.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * 2 * channels as u32).to_le_bytes());
        bytes.extend((channels * 2).to_le_bytes());
        bytes.extend(b"\x10\0data");
        bytes.extend((values.len() as u32 * 2).to_le_bytes());
        bytes.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        bytes
    }

    fn file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-play-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn finds_the_frequency_in_a_name() {
        let find = frequency_in;
        assert_eq!(find("20261224_040506Z_145800000Hz_IQ.wav"), Some(145.8e6));
        assert_eq!(
            find("Program_20200101_120000Z_14100kHz_RF.wav"),
            Some(14.1e6)
        );
        assert_eq!(find("20261224_040506Z.wav"), None);
        assert_eq!(find("Hz.wav"), None);
        assert_eq!(find("ä1Hz"), Some(1.0));
    }

    #[test]
    fn plays_jumps_and_stops_at_the_end() {
        // 50 ms; the first value of each sample counts.
        let values: Vec<i16> = (0..96_000).flat_map(|i| [(i / 4) as i16, -1]).collect();
        let path = file("1_100000000Hz_IQ.wav", &wav(2, 1_920_000, &values));
        let mut receiver = connect(&address(&path)).unwrap();
        assert_eq!(receiver.info.fixed, Some((1e8, 1_920_000)));
        let tape = receiver.control.tape().unwrap();
        assert!((tape.length() - 0.05).abs() < 1e-9);
        let started = Instant::now();
        let (mut samples, mut count) = (Vec::new(), 0);
        while count < 96_000 {
            receiver.stream.read(&mut samples).unwrap();
            assert_eq!(samples[0].re, (count / 4) as f32 / 32_768.0);
            count += samples.len();
        }
        let time = started.elapsed();
        assert!(time > Duration::from_millis(35), "too fast: {time:?}");
        assert!(!tape.is_paused());
        // At the end it waits, and goes on where it is told to.
        let player = tape.clone();
        std::thread::spawn(move || {
            while !player.is_paused() {
                std::thread::sleep(Duration::from_millis(1));
            }
            player.go_to(0.025);
            player.set_paused(false);
        });
        receiver.stream.read(&mut samples).unwrap();
        assert_eq!(samples[0].re, 12_000.0 / 32_768.0);
        assert!(tape.position() > 0.025);
        receiver.control.close();
        assert!(receiver.stream.read(&mut samples).is_err());
    }

    #[test]
    fn repeats_and_begins_again() {
        let tape = Tape::new(1000, 10);
        tape.played(10, 10);
        tape.set_repeat(true);
        assert_eq!(tape.wait(), Step::Read(Some(0)));
        tape.set_repeat(false);
        tape.set_paused(true);
        tape.go_to(99.0);
        assert_eq!(tape.position(), tape.length());
        tape.set_paused(false);
        assert_eq!(tape.position(), 0.0);
    }

    #[test]
    fn says_what_is_wrong_with_a_file() {
        let problem = |name: &str, bytes: &[u8]| {
            let path = file(name, bytes);
            open(&path).err().map(|e| e.to_string()).unwrap_or_default()
        };
        assert!(problem("a_1Hz.wav", b"nothing").contains("not a WAV"));
        assert!(problem("b_1Hz.wav", &wav(1, 48_000, &[1])).contains("sound"));
        assert!(problem("c.wav", &wav(2, 48_000, &[1, 2])).contains("145800000Hz"));
        assert!(problem("d_1Hz.wav", &wav(2, 0, &[1, 2])).contains("kind"));
    }
}
