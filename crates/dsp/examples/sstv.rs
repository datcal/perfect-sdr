// SPDX-License-Identifier: MPL-2.0

//! Decodes the SSTV pictures in a WAV file with 16 bits and 48000 samples per second, such as the app records:
//!
//! `cargo run --release -p perfect-sdr-dsp --example sstv -- recording.wav`
//!
//! The pictures are written beside it as PPM files.

use std::io::Write;

use perfect_sdr_dsp::AUDIO_RATE;
use perfect_sdr_dsp::sstv::{Decoder, Picture};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("Usage: sstv recording.wav")?;
    let sound = read(&std::fs::read(&path)?)?;
    let mut decoder = Decoder::new();
    let mut pictures = Vec::new();
    for block in sound.chunks(AUDIO_RATE as usize / 20) {
        pictures.extend(decoder.process(block));
    }
    pictures.extend(decoder.stop());
    for (number, p) in pictures.iter().enumerate() {
        let name = format!("{path}.{}.ppm", number + 1);
        save(&name, p)?;
        println!(
            "{name}: {}, {} of {} rows, tones off by {:.0} Hz, slant {:.0} ppm, {:.0} dB over the noise",
            p.mode.label(),
            p.rows,
            p.height,
            p.offset,
            p.slant,
            p.quality
        );
    }
    if pictures.is_empty() {
        println!("no picture found");
    }
    Ok(())
}

fn save(name: &str, picture: &Picture) -> std::io::Result<()> {
    let mut file = std::fs::File::create(name)?;
    write!(file, "P6\n{} {}\n255\n", picture.width, picture.height)?;
    file.write_all(&picture.pixels)
}

/// The first channel of the sound.
fn read(file: &[u8]) -> Result<Vec<f32>, &'static str> {
    if file.get(8..12) != Some(b"WAVE") {
        return Err("This is no WAV file");
    }
    let number = |at: usize| u16::from_le_bytes([file[at], file[at + 1]]) as usize;
    let (mut at, mut channels) = (12, 0);
    while at + 24 <= file.len() {
        let length = number(at + 4) + (number(at + 6) << 16);
        match &file[at..at + 4] {
            b"fmt " => {
                let rate = number(at + 12) + (number(at + 14) << 16);
                if number(at + 22) != 16 || rate != AUDIO_RATE as usize {
                    return Err("Only 16 bits and 48000 samples per second are supported");
                }
                channels = number(at + 10);
            }
            b"data" if channels > 0 => {
                let end = (at + 8).saturating_add(length).min(file.len());
                let frames = file[at + 8..end].chunks_exact(2 * channels);
                let value = |f: &[u8]| i16::from_le_bytes([f[0], f[1]]) as f32 / 32768.0;
                return Ok(frames.map(value).collect());
            }
            _ => {}
        }
        at += 8 + length + length % 2;
    }
    Err("There is no sound in this file")
}
