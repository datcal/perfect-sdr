// SPDX-License-Identifier: MPL-2.0

//! Plays recordings of sound. Recordings of a band are played by an [`Engine`](crate::Engine) like a radio.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use claxon::FlacReader;
use claxon::frame::FrameReader;
use claxon::input::BufferedReader;
use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE};
use perfect_sdr_source::file::{Step, Tape, WavFile};

use crate::AudioReceiver;

/// Samples read at once from a WAV file.
const BLOCK: usize = 1024;
/// The largest frame that is expected in a FLAC file, in bytes.
const FRAME: u64 = 1 << 17;

/// A recording of a band, as far as it is known without playing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// In Hz.
    pub center: f64,
    pub rate: u32,
    pub seconds: f64,
}

/// What is in this file if it is a recording of a band, or why it cannot be played as one.
pub fn band_in(path: &Path) -> Result<Band, String> {
    let (file, center) = perfect_sdr_source::file::open(path).map_err(|e| e.to_string())?;
    if !is_possible(file.rate) {
        return Err(format!(
            "it has {} samples per second, and only multiples of {CHANNEL_RATE} can be played",
            file.rate
        ));
    }
    Ok(Band {
        center,
        rate: file.rate,
        seconds: file.length as f64 / file.rate as f64,
    })
}

/// Whether the receivers can work with this sample rate.
pub(crate) fn is_possible(rate: u32) -> bool {
    rate > 0 && rate.is_multiple_of(CHANNEL_RATE)
}

/// Whether this is a WAV file with two channels, as recordings of a band are.
pub fn has_two_channels(path: &Path) -> bool {
    WavFile::open(path).is_ok_and(|f| f.channels == 2)
}

/// Length of a recording of sound in seconds, without playing it.
pub fn seconds_of(path: &Path) -> io::Result<f64> {
    let sound = open(path)?;
    Ok(sound.length() as f64 / sound.rate() as f64)
}

/// Starts to play a recording of sound. Give the audio to an [`AudioOutput`](crate::AudioOutput). It ends when the
/// tape is closed.
pub fn play(path: &Path) -> io::Result<(Tape, AudioReceiver)> {
    let sound = open(path)?;
    let tape = Tape::new(sound.rate(), sound.length());
    let (audio, receiver) = rtrb::RingBuffer::new(AUDIO_RATE as usize);
    let player = tape.clone();
    std::thread::Builder::new()
        .name("sdr-play".into())
        .spawn(move || run(sound, &player, audio))?;
    Ok((tape, receiver))
}

fn run(mut sound: Box<dyn Sound>, tape: &Tape, mut audio: rtrb::Producer<f32>) {
    let mut values = Vec::new();
    let mut speed = Speed::new(sound.rate());
    let mut at = 0;
    while let Step::Read(jump) = tape.wait() {
        if audio.is_abandoned() {
            tape.close();
            return;
        }
        if let Some(place) = jump {
            at = match sound.go_to(place) {
                Ok(at) => at,
                // Nothing after this can be read; that is the end.
                Err(_) => place,
            };
        }
        // What cannot be read any more is the end too.
        if sound.read(&mut values).is_err() {
            values.clear();
        }
        at += values.len() as u64;
        tape.played(values.len(), at);
        speed.change(&values, |x| _ = audio.push(x));
    }
}

/// Goes from the sample rate of a file to that of the output, with straight lines between the samples.
struct Speed {
    step: f64,
    at: f64,
    last: f32,
}

impl Speed {
    fn new(rate: u32) -> Self {
        Self {
            step: rate as f64 / AUDIO_RATE as f64,
            at: 1.0,
            last: 0.0,
        }
    }

    fn change(&mut self, values: &[f32], mut put: impl FnMut(f32)) {
        // Position 0 is the last value of the block before.
        while self.at <= values.len() as f64 {
            let (i, part) = (self.at as usize, self.at.fract() as f32);
            let value = |i: usize| match i {
                0 => self.last,
                _ => values[i - 1],
            };
            put(match part > 0.0 {
                true => value(i) * (1.0 - part) + value(i + 1) * part,
                false => value(i),
            });
            self.at += self.step;
        }
        self.at -= values.len() as f64;
        self.last = values.last().copied().unwrap_or(self.last);
    }
}

/// A file with sound, all channels mixed into one.
trait Sound: Send {
    fn rate(&self) -> u32;
    /// In samples.
    fn length(&self) -> u64;
    /// Goes near this sample and tells where it is now.
    fn go_to(&mut self, sample: u64) -> io::Result<u64>;
    /// The next part, or none at the end.
    fn read(&mut self, values: &mut Vec<f32>) -> io::Result<()>;
}

fn open(path: &Path) -> io::Result<Box<dyn Sound>> {
    let mut start = [0; 4];
    File::open(path)?.read_exact(&mut start)?;
    Ok(match &start {
        b"fLaC" => Box::new(Flac::open(path)?),
        _ => Box::new(Wav(WavFile::open(path)?)),
    })
}

/// The mean of each `channels` values.
fn mix(values: &mut Vec<f32>, channels: usize) {
    if channels > 1 {
        let count = values.len() / channels;
        for i in 0..count {
            let all = &values[i * channels..][..channels];
            values[i] = all.iter().sum::<f32>() / channels as f32;
        }
        values.truncate(count);
    }
}

struct Wav(WavFile);

impl Sound for Wav {
    fn rate(&self) -> u32 {
        self.0.rate
    }

    fn length(&self) -> u64 {
        self.0.length
    }

    fn go_to(&mut self, sample: u64) -> io::Result<u64> {
        self.0.go_to(sample)?;
        Ok(sample.min(self.0.length))
    }

    fn read(&mut self, values: &mut Vec<f32>) -> io::Result<()> {
        self.0.read(BLOCK, values)?;
        mix(values, self.0.channels as usize);
        Ok(())
    }
}

struct Flac {
    file: File,
    frames: FrameReader<BufferedReader<BufReader<File>>>,
    /// Where the first frame is, and the size of the file, in bytes.
    start: u64,
    size: u64,
    info: claxon::metadata::StreamInfo,
    /// A frame that was read to find out where it is.
    found: Option<Vec<f32>>,
    buffer: Vec<i32>,
}

fn wrong(error: claxon::Error) -> io::Error {
    match error {
        claxon::Error::IoError(e) => e,
        e => io::Error::new(io::ErrorKind::InvalidData, e.to_string()),
    }
}

/// Reads frames from this place on.
fn frames_at(file: &File, place: u64) -> io::Result<FrameReader<BufferedReader<BufReader<File>>>> {
    let mut file = file.try_clone()?;
    file.seek(SeekFrom::Start(place))?;
    Ok(FrameReader::new(BufferedReader::new(BufReader::new(file))))
}

impl Flac {
    fn open(path: &Path) -> io::Result<Self> {
        let info = FlacReader::open(path).map_err(wrong)?.streaminfo();
        if info.sample_rate == 0 || info.channels == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the FLAC file is broken",
            ));
        }
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        // The blocks with information about the file: kind and length, the last one with the highest bit.
        let mut start = 4;
        loop {
            let mut head = [0; 4];
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut head)?;
            start += 4 + u32::from_be_bytes([0, head[1], head[2], head[3]]) as u64;
            if head[0] & 0x80 != 0 {
                break;
            }
        }
        Ok(Self {
            frames: frames_at(&file, start)?,
            file,
            start,
            size,
            info,
            found: None,
            buffer: Vec::new(),
        })
    }

    fn next(&mut self) -> io::Result<Option<(u64, Vec<f32>)>> {
        let buffer = std::mem::take(&mut self.buffer);
        let Some(block) = self.frames.read_next_or_eof(buffer).map_err(wrong)? else {
            return Ok(None);
        };
        let (time, channels) = (block.time(), block.channels() as usize);
        // The last frame is shorter, and a file with frames of one size counts frames.
        let least = self.info.min_block_size as u64;
        let time = match self.info.min_block_size == self.info.max_block_size {
            true if block.duration() > 0 => time / block.duration() as u64 * least,
            _ => time,
        };
        let full = (1u64 << (self.info.bits_per_sample - 1)) as f32;
        let mut values = vec![0.0; block.duration() as usize];
        for channel in 0..channels {
            for (sum, x) in values.iter_mut().zip(block.channel(channel as u32)) {
                *sum += *x as f32 / full / channels as f32;
            }
        }
        self.buffer = block.into_buffer();
        Ok(Some((time, values)))
    }

    /// The first whole frame from this byte on, before `end`: its place, its first sample and what is in it.
    fn frame_from(&mut self, from: u64, end: u64) -> io::Result<Option<(u64, u64, Vec<f32>)>> {
        let mut bytes = Vec::new();
        self.file.seek(SeekFrom::Start(from))?;
        (&self.file)
            .take((end - from).min(FRAME))
            .read_to_end(&mut bytes)?;
        for (i, pair) in bytes.windows(2).enumerate() {
            // How a frame begins. The same bytes are in the sound too, but then the sums are wrong.
            if pair[0] == 0xff && pair[1] & 0xfe == 0xf8 {
                self.frames = frames_at(&self.file, from + i as u64)?;
                if let Ok(Some((sample, values))) = self.next() {
                    return Ok(Some((from + i as u64, sample, values)));
                }
            }
        }
        Ok(None)
    }
}

impl Sound for Flac {
    fn rate(&self) -> u32 {
        self.info.sample_rate
    }

    fn length(&self) -> u64 {
        // A recording that was cut off by a crash does not know it. Two bytes for a sample are more than it can be.
        self.info
            .samples
            .filter(|s| *s > 0)
            .unwrap_or(self.size / 2)
    }

    /// Halves the part of the file where the sample is until the frame is found.
    fn go_to(&mut self, sample: u64) -> io::Result<u64> {
        let (mut low, mut high) = (self.start, self.size);
        self.frames = frames_at(&self.file, low)?;
        self.found = None;
        let mut best = (low, 0);
        while high - low > 1 {
            let middle = low + (high - low) / 2;
            match self.frame_from(middle, high)? {
                Some((place, first, _)) if first <= sample => {
                    best = (place, first);
                    low = place + 1;
                }
                _ => high = middle,
            }
        }
        self.frames = frames_at(&self.file, best.0)?;
        let Some((first, mut values)) = self.next()? else {
            return Ok(sample);
        };
        let skipped = (sample.saturating_sub(first) as usize).min(values.len());
        values.drain(..skipped);
        self.found = Some(values).filter(|v| !v.is_empty());
        Ok(first + skipped as u64)
    }

    fn read(&mut self, values: &mut Vec<f32>) -> io::Result<()> {
        *values = match self.found.take() {
            Some(found) => found,
            None => self.next()?.map(|n| n.1).unwrap_or_default(),
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{Format, Recorder};
    use std::path::PathBuf;

    /// A recording of 10 seconds with a sound that says where it is.
    fn recording(format: Format) -> (PathBuf, Vec<i16>) {
        let folder = std::env::temp_dir().join(format!("perfect-sdr-sound-{}", std::process::id()));
        let mut state = 1u32;
        let sound: Vec<i16> = (0..480_100)
            .map(|i| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (i / 50) as i16 + (state >> 26) as i16
            })
            .collect();
        let past = Box::new(std::iter::empty());
        let mut file = Recorder::start(&folder, "sound", format, 1, 48_000, past).unwrap();
        file.push(sound.clone()).unwrap();
        file.finish().unwrap();
        (file.state().path, sound)
    }

    #[test]
    fn reads_and_jumps_in_what_the_app_records() {
        for format in [Format::Flac, Format::Wav] {
            let (path, sound) = recording(format);
            let mut file = open(&path).unwrap();
            assert_eq!((file.rate(), file.length()), (48_000, sound.len() as u64));
            let (mut all, mut part) = (Vec::new(), Vec::new());
            loop {
                file.read(&mut part).unwrap();
                if part.is_empty() {
                    break;
                }
                all.extend(part.iter().map(|x| (x * 32_768.0) as i16));
            }
            assert!(all == sound, "{format:?}");
            for place in [470_000, 0, 5, 4_096, 250_123, 480_050] {
                assert_eq!(file.go_to(place).unwrap(), place, "{format:?}");
                file.read(&mut part).unwrap();
                assert_eq!((part[0] * 32_768.0) as i16, sound[place as usize]);
            }
            file.go_to(480_100).unwrap();
            file.read(&mut part).unwrap();
            assert!(part.is_empty());
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn changes_the_sample_rate_across_blocks() {
        let mut speed = Speed::new(12_000);
        let values: Vec<f32> = (1..=100).map(|i| i as f32).collect();
        let mut out = Vec::new();
        for block in values.chunks(7) {
            speed.change(block, |x| out.push(x));
        }
        assert_eq!(out.len(), 397);
        for (i, x) in out.iter().enumerate() {
            assert!((x - (1.0 + i as f32 / 4.0)).abs() < 1e-3, "{i}: {x}");
        }
    }
}
