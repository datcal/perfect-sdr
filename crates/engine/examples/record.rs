// SPDX-License-Identifier: MPL-2.0

//! Receives without an interface: writes the audio to a WAV file and prints what it sees.
//!
//! cargo run --release -p perfect-sdr-engine --example record -- radio.local:1234 100.0 wfm 10 out.wav [gain step]

use std::time::{Duration, Instant};

use perfect_sdr_engine::{Engine, Gain, Mode, SAMPLE_RATES, SPECTRUM_BINS, Settings};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [address, mhz, mode, seconds, file, rest @ ..] = args.as_slice() else {
        eprintln!(
            "usage: record <host:port> <MHz> <wfm|nfm|am|usb|lsb|cw> <seconds> <file.wav> [gain step] [sample rate]"
        );
        std::process::exit(2);
    };
    let mhz: f64 = mhz.parse().expect("frequency");
    let seconds: f32 = seconds.parse().expect("seconds");
    let settings = Settings {
        mode: Mode::ALL
            .into_iter()
            .find(|m| m.label().eq_ignore_ascii_case(mode))
            .expect("mode"),
        gain: rest
            .first()
            .map_or(Gain::Auto, |g| Gain::Step(g.parse().expect("gain step"))),
        sample_rate: rest
            .get(1)
            .map_or(SAMPLE_RATES[0], |r| r.parse().expect("sample rate")),
        volume: 1.0,
        ..Default::default()
    };
    let (engine, mut audio) = Engine::start(settings);
    engine.set_frequency(mhz * 1e6);
    engine.connect(address);

    let mut samples: Vec<f32> = Vec::new();
    let mut last = None;
    let start = Instant::now();
    let mut report = Instant::now();
    let mut frames = 0;
    while start.elapsed().as_secs_f32() < seconds {
        std::thread::sleep(Duration::from_millis(20));
        samples.extend(std::iter::from_fn(|| audio.pop().ok()));
        for frame in engine.take_spectra() {
            frames += 1;
            last = Some(frame);
        }
        if report.elapsed() > Duration::from_secs(1) {
            report = Instant::now();
            let s = engine.status();
            println!(
                "{:5.1} s  {:?}  level {:.1} dB  audio {:.2} s  spectra {frames}  dropped {}  delivery {:.0} %",
                start.elapsed().as_secs_f32(),
                s.connection,
                s.level_db,
                samples.len() as f32 / 48_000.0,
                s.dropped,
                s.delivery * 100.0
            );
        }
    }
    if let Some(frame) = last {
        let mut sorted = frame.levels.clone();
        sorted.sort_by(f32::total_cmp);
        println!(
            "noise floor (median) {:.1} dB, strongest:",
            sorted[SPECTRUM_BINS / 2]
        );
        let mut levels = frame.levels.clone();
        for _ in 0..5 {
            let (bin, level) = levels
                .iter()
                .copied()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            let hz =
                frame.center + (bin as f64 / SPECTRUM_BINS as f64 - 0.5) * frame.sample_rate as f64;
            println!("  {:.4} MHz  {level:.1} dB", hz / 1e6);
            let from = bin.saturating_sub(200);
            levels[from..(bin + 200).min(SPECTRUM_BINS)].fill(f32::MIN);
        }
    }
    write_wav(file, &samples).expect("write the WAV file");
}

fn write_wav(path: &str, samples: &[f32]) -> std::io::Result<()> {
    let bytes = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]); // PCM, mono
    out.extend(48_000u32.to_le_bytes());
    out.extend(96_000u32.to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    out.extend(
        samples
            .iter()
            .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()),
    );
    std::fs::write(path, out)
}
