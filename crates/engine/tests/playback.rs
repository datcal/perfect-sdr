// SPDX-License-Identifier: MPL-2.0

//! A recording of a band that is played like a radio.

use std::f64::consts::TAU;
use std::time::{Duration, Instant};

use perfect_sdr_engine::{Connection, Engine, Mode, Settings, band_in, file_address};

const CENTER: f64 = 145_000_000.0;
const STATION: f64 = 145_200_000.0;
const RATE: u32 = 960_000;

/// Two seconds with a carrier that has a tone of 1 kHz in FM.
fn recording() -> Vec<u8> {
    let count = RATE as usize * 2;
    let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 4).to_le_bytes());
    bytes.extend(b"\x04\0\x10\0data");
    bytes.extend((count as u32 * 4).to_le_bytes());
    let mut phase = 0.0f64;
    for i in 0..count {
        let tone = (TAU * 1000.0 * i as f64 / RATE as f64).sin() * 3000.0;
        phase = (phase + TAU * (STATION - CENTER + tone) / RATE as f64) % TAU;
        bytes.extend(((phase.cos() * 9000.0) as i16).to_le_bytes());
        bytes.extend(((phase.sin() * 9000.0) as i16).to_le_bytes());
    }
    bytes
}

#[test]
fn plays_a_recording_like_a_radio() {
    let folder = std::env::temp_dir().join(format!("perfect-sdr-band-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("20261224_040506Z_145000000Hz_IQ.wav");
    std::fs::write(&path, recording()).unwrap();
    let band = band_in(&path).unwrap();
    assert_eq!((band.center, band.rate, band.seconds), (CENTER, RATE, 2.0));

    let (engine, mut audio) = Engine::start(Settings {
        mode: Mode::Nfm,
        volume: 1.0,
        ..Default::default()
    });
    engine.set_sample_rate(2_400_000, true);
    engine.set_frequency(STATION);
    engine.connect(&file_address(&path));
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait("connected", &|| engine.tape().is_some());
    let settings = engine.status().settings;
    assert_eq!((settings.center, settings.sample_rate), (CENTER, RATE));
    assert_eq!(settings.frequency, STATION);
    let tape = engine.tape().unwrap();
    wait("end", &|| tape.is_paused());
    assert_eq!(tape.position(), 2.0);

    let samples: Vec<f32> = std::iter::from_fn(|| audio.pop().ok()).collect();
    let part = &samples[samples.len() - 24_000..];
    let crossings = part
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count();
    assert!((498..=502).contains(&crossings), "{crossings}");

    // It cannot be tuned away, and waiting does not count as a slow network.
    engine.set_center(100e6);
    engine.set_sample_rate(1_920_000, false);
    engine.set_frequency(145_100_000.0);
    std::thread::sleep(Duration::from_millis(1300));
    let status = engine.status();
    assert_eq!(status.settings.center, CENTER);
    assert_eq!(status.settings.sample_rate, RATE);
    assert_eq!(status.settings.frequency, 145_100_000.0);
    assert_eq!(
        (status.connection, status.delivery),
        (Connection::Connected, 1.0)
    );
    tape.go_to(0.5);
    tape.set_paused(false);
    wait("goes on", &|| tape.position() > 0.7);

    drop(engine);
    std::fs::remove_dir_all(folder).unwrap();
}
