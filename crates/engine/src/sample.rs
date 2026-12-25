// SPDX-License-Identifier: MPL-2.0

//! A recording of a band with signals that are made here, so that the app can be tried without a radio.

use std::f64::consts::TAU;
use std::path::{Path, PathBuf};

use perfect_sdr_dsp::{AUDIO_RATE, CHANNEL_RATE, Complex32, Mode, Modulator, morse};

use crate::file::{Format, Recorder};

/// Without a time in the name, so that nobody takes it for something that was received.
pub const SAMPLE_NAME: &str = "Sample_145500000Hz_IQ";
/// The signal one hears first, in Hz.
pub const SAMPLE_FREQUENCY: f64 = 145_540_000.0;
const SECONDS: usize = 20;
/// Of the noise in one of the two channels, against full scale.
const NOISE: f32 = 0.004;

/// Mode, width of the channel, distance from the middle in Hz, and strength.
const SIGNALS: [(Mode, f64, f64, f32); 4] = [
    (Mode::Cw, 500.0, -70_000.0, 0.10),
    (Mode::Usb, 2_700.0, -35_000.0, 0.15),
    (Mode::Nfm, 12_500.0, 40_000.0, 0.35),
    (Mode::Am, 9_000.0, 80_000.0, 0.20),
];

/// Three notes of a chord one after the other, each with a soft start and end.
fn chimes(first: f64, length: f64) -> Vec<f32> {
    let rate = AUDIO_RATE as f64;
    (0..SECONDS * AUDIO_RATE as usize)
        .map(|i| {
            let time = i as f64 / rate;
            let (note, part) = ((time / length) as usize, (time / length).fract());
            let hz = first * [1.0, 1.25, 1.5, 1.25][note % 4];
            let swell = (part * std::f64::consts::PI).sin();
            ((time * hz * TAU).sin() * swell * 0.6) as f32
        })
        .collect()
}

fn sound(mode: Mode) -> Vec<f32> {
    let mut sound = match mode {
        Mode::Cw => morse::key("CQ CQ DE PERFECT SDR SAMPLE ", 20.0),
        Mode::Usb => chimes(700.0, 0.8),
        Mode::Am => chimes(500.0, 1.0),
        _ => chimes(600.0, 0.5),
    };
    sound.resize(SECONDS * AUDIO_RATE as usize, 0.0);
    sound
}

/// The path of the sample recording in this folder. It is made if it is not there yet, which takes a moment.
pub fn sample_recording(folder: &Path) -> Result<PathBuf, String> {
    let path = folder.join(format!("{SAMPLE_NAME}.wav"));
    if path.is_file() {
        return Ok(path);
    }
    // Written elsewhere first, because one that broke off would be found the next time.
    let work = folder.join(".sample");
    let failed = |e: std::io::Error| format!("The sample recording cannot be made: {e}");
    let _ = std::fs::remove_dir_all(&work);
    let made = write(&work).and_then(|file| std::fs::rename(file, &path));
    let _ = std::fs::remove_dir_all(&work);
    made.map_err(failed)?;
    Ok(path)
}

fn write(folder: &Path) -> std::io::Result<PathBuf> {
    let mut recorder = Recorder::start(
        folder,
        SAMPLE_NAME,
        Format::Wav,
        2,
        CHANNEL_RATE,
        Box::new(std::iter::empty()),
    )?;
    let mut senders: Vec<_> = SIGNALS
        .iter()
        .filter_map(|&(mode, width, beside, level)| {
            let modulator = Modulator::new(mode, width)?;
            let step = beside / CHANNEL_RATE as f64;
            Some((modulator, sound(mode), step, 0.0f64, level))
        })
        .collect();
    let mut random = 0x2545_f491u32;
    let mut noise = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        (random as f32 / u32::MAX as f32 - 0.5) * 2.0 * NOISE
    };
    let block = AUDIO_RATE as usize / 10;
    let mut signal = Vec::new();
    for start in (0..SECONDS * AUDIO_RATE as usize).step_by(block) {
        let mut sum = vec![Complex32::default(); block * (CHANNEL_RATE / AUDIO_RATE) as usize];
        for (modulator, sound, step, turned, level) in &mut senders {
            signal.clear();
            modulator.process(&sound[start..start + block], &mut signal);
            for (all, own) in sum.iter_mut().zip(&signal) {
                *all += own * Complex32::from_polar(*level, (*turned * TAU) as f32);
                *turned = (*turned + *step).fract();
            }
        }
        let values = sum.iter().flat_map(|x| [x.re + noise(), x.im + noise()]);
        recorder.push(values.map(|v| (v * 32_767.0).round() as i16).collect())?;
    }
    recorder.finish()?;
    Ok(recorder.state().path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band_in;

    #[test]
    fn makes_a_recording_that_can_be_played_and_only_once() {
        let folder = std::env::temp_dir().join(format!("psdr-sample-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let path = sample_recording(&folder).unwrap();
        let band = band_in(&path).unwrap();
        assert_eq!((band.center, band.rate), (145_500_000.0, CHANNEL_RATE));
        assert!((band.seconds - SECONDS as f64).abs() < 0.01, "{band:?}");
        let half = band.rate as f64 / 2.0;
        assert!((SAMPLE_FREQUENCY - band.center).abs() < half);
        assert!(
            SIGNALS
                .iter()
                .any(|s| band.center + s.2 == SAMPLE_FREQUENCY && s.0 == Mode::Nfm)
        );

        let made = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(sample_recording(&folder).unwrap(), path);
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), made);
        // Nothing else is left in the folder.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
