// SPDX-License-Identifier: MPL-2.0

//! Listening to the past and recordings that begin in it, against a small `rtl_tcp` server.

use std::f64::consts::TAU;
use std::io::Write;
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant};

use perfect_sdr_engine::{AudioReceiver, Engine, Format, Settings, Status};

/// Seconds with the first tone.
const FIRST: f64 = 2.0;

/// An FM station on 100 MHz with a tone of 1000 Hz, and after [`FIRST`] seconds one of 600 Hz.
fn server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
        let (mut phase, mut tone, mut sample) = (0.0f64, 0.0f64, 0u64);
        let start = Instant::now();
        loop {
            let block: Vec<u8> = (0..9_600)
                .flat_map(|_| {
                    let time = sample as f64 / 960_000.0;
                    sample += 1;
                    let pitch = if time < FIRST { 1000.0 } else { 600.0 };
                    tone = (tone + TAU * pitch / 960_000.0) % TAU;
                    // The default settings have 99.76 MHz in the middle.
                    phase = (phase + TAU * (240_000.0 + 50_000.0 * tone.sin()) / 960_000.0) % TAU;
                    [phase.cos(), phase.sin()].map(|x| (127.5 + 60.0 * x).round() as u8)
                })
                .collect();
            if socket.write_all(&block).is_err() {
                return;
            }
            let due = start + Duration::from_secs_f64(sample as f64 / 960_000.0);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        }
    });
    address
}

fn wait(engine: &Engine, what: &str, condition: impl Fn(&Status) -> bool) {
    let start = Instant::now();
    while !condition(&engine.status()) {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "timeout: {what}: {:?}",
            engine.status()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn pitch(sound: &[f32]) -> f64 {
    let rises = sound.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0);
    rises.count() as f64 * 48_000.0 / sound.len() as f64
}

/// The tone that is heard from now on.
fn hear(audio: &mut AudioReceiver) -> f64 {
    while audio.pop().is_ok() {}
    let start = Instant::now();
    std::thread::sleep(Duration::from_millis(600));
    let sound: Vec<f32> = std::iter::from_fn(|| audio.pop().ok()).collect();
    // A busy computer sleeps longer than it should.
    let due = (start.elapsed().as_secs_f64() * 48_000.0) as usize;
    let fits = due - 4_800..due + 5_200;
    assert!(fits.contains(&sound.len()), "{} of {due}", sound.len());
    pitch(&sound[..24_000])
}

/// The values of a WAV file, from -1 to 1.
fn read(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    let values = bytes[80..].chunks(2);
    values
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect()
}

#[test]
fn goes_back_and_records_from_there() {
    let folder = std::env::temp_dir().join(format!("perfect-sdr-rewind-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let (engine, mut audio) = Engine::start(Settings {
        volume: 1.0,
        ..Default::default()
    });
    engine.set_history(Duration::from_secs(20), Duration::from_secs(1));
    engine.connect(&server());
    let span = |s: &Status| s.kept.map_or(0.0, |(a, b)| (b - a).as_secs_f64());
    wait(&engine, "three seconds", |s| span(s) > 3.0);
    assert!((hear(&mut audio) - 600.0).abs() < 10.0);

    // Recordings begin a second before the button, without a gap.
    engine.label_recordings("AO/7 x");
    engine.record_sound(Some((folder.clone(), Format::Wav)));
    engine.record_signal(Some(folder.clone()));
    wait(&engine, "recordings", |s| {
        let long =
            |f: &Option<perfect_sdr_engine::Recorded>| f.as_ref().is_some_and(|f| f.seconds > 1.2);
        long(&s.sound_file) && long(&s.signal_file)
    });
    let status = engine.status();
    engine.record_sound(None);
    engine.record_signal(None);
    wait(&engine, "files", |s| {
        s.sound_file.is_none() && s.signal_file.is_none()
    });
    let path = status.sound_file.unwrap().path;
    let name = path.file_stem().unwrap().to_string_lossy();
    assert!(name.ends_with("_AO7 x"), "{name}");
    let sound = read(&path);
    assert!((pitch(&sound) - 600.0).abs() < 10.0, "{}", pitch(&sound));
    let steps = sound.windows(2).map(|w| (w[1] - w[0]).abs());
    let step = steps.fold(0.0, f32::max);
    assert!(step < 0.12, "a click of {step}");
    let signal = read(&status.signal_file.unwrap().path);
    // The FM signal has the same strength all the time, and its phase never jumps.
    let samples: Vec<_> = signal.as_chunks::<2>().0.iter().collect();
    assert!(samples.len() > 1_100_000, "{}", samples.len());
    for pair in samples.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let turn = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]);
        assert!((1.1..2.0).contains(&turn), "{turn}");
    }

    // Back to the first tone, and a recording from there on.
    let oldest = engine.status().kept.unwrap().0;
    engine.rewind(Some(oldest + Duration::from_millis(200)));
    wait(&engine, "past", |s| s.past.is_some());
    assert!((hear(&mut audio) - 1000.0).abs() < 15.0);
    engine.record_sound(Some((folder.clone(), Format::Wav)));
    wait(&engine, "long file", |s| {
        s.sound_file.as_ref().is_some_and(|f| f.seconds > 3.0)
    });
    let path = engine.status().sound_file.unwrap().path;
    engine.record_sound(None);
    wait(&engine, "file", |s| s.sound_file.is_none());
    let sound = read(&path);
    assert!((pitch(&sound[..24_000]) - 1000.0).abs() < 15.0);
    let end = &sound[sound.len() - 24_000..];
    assert!((pitch(end) - 600.0).abs() < 10.0);

    // Another frequency in the band is heard in the past too, another band ends it.
    engine.set_frequency(99_700_000.0);
    std::thread::sleep(Duration::from_millis(50));
    assert!(engine.status().past.is_some());
    engine.set_frequency(145_500_000.0);
    wait(&engine, "present", |s| s.past.is_none());
    // From above, the band would lie elsewhere.
    engine.set_frequency(99_500_000.0);
    engine.set_center(99_760_000.0);
    engine.set_frequency(100_000_000.0);
    wait(&engine, "tuned", |s| s.settings.frequency == 100_000_000.0);
    std::thread::sleep(Duration::from_millis(400));
    engine.rewind(Some(oldest));
    wait(&engine, "past", |s| s.past.is_some());
    engine.rewind(None);
    wait(&engine, "present", |s| s.past.is_none());
    assert!((hear(&mut audio) - 600.0).abs() < 10.0);

    // Without memory there is no past.
    engine.set_history(Duration::ZERO, Duration::ZERO);
    wait(&engine, "nothing kept", |s| s.kept.is_none());
    assert_eq!(engine.take_record_error(), None);
    drop(engine);
    std::fs::remove_dir_all(folder).unwrap();
}
