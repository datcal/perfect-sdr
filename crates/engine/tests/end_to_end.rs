// SPDX-License-Identifier: MPL-2.0

//! The whole chain against a small `rtl_tcp` server that makes up the signals.

use std::f64::consts::TAU;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use perfect_sdr_dsp::sstv::test_signal;
use perfect_sdr_engine::{
    Agc, AudioReceiver, Connection, Engine, Format, Gain, HEARD_STEP, Mode, Notch, PictureChannel,
    PictureMode, Processing, SPECTRUM_BINS, Settings, Status,
};

/// Connections are slow (a fifth of the samples) until number `good`. Returns the address and the connection count.
fn slow_server(good: usize) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let count = Arc::new(AtomicUsize::new(0));
    let counter = count.clone();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let number = counter.fetch_add(1, SeqCst) + 1;
            let block = vec![128; if number >= good { 96_000 } else { 19_200 }];
            let _ = socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d");
            let mut next = Instant::now();
            while socket.write_all(&block).is_ok() {
                next += Duration::from_millis(50);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        }
    });
    (address, count)
}

#[test]
fn replaces_slow_connections() {
    let (address, count) = slow_server(3);
    let (engine, _audio) = Engine::start(Settings::default());
    engine.connect(&address);
    wait(&engine, "third connection", |s| {
        count.load(SeqCst) == 3 && s.connection == Connection::Connected
    });
    std::thread::sleep(Duration::from_millis(2_300));
    // A busy computer may miss samples for a second.
    wait(&engine, "full speed", |s| s.delivery > 0.9);
    assert_eq!(count.load(SeqCst), 3, "a good connection must stay");
}

#[test]
fn gives_up_replacing_on_a_slow_network() {
    let (address, count) = slow_server(usize::MAX);
    let (engine, _audio) = Engine::start(Settings::default());
    engine.connect(&address);
    wait(&engine, "slow", |s| {
        count.load(SeqCst) == 6 && s.connection == Connection::Connected && s.delivery < 0.3
    });
    std::thread::sleep(Duration::from_millis(1_300));
    assert_eq!(count.load(SeqCst), 6);
    assert_eq!(engine.status().connection, Connection::Connected);
}

/// A network that carries 3.2 MB/s: too little for 2.4 and 1.92 MS/s, enough for 0.96.
#[test]
fn takes_a_lower_rate_when_the_network_is_too_slow() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(1)))
            .unwrap();
        let (mut rate, mut time) = (0.0f64, Instant::now());
        loop {
            let mut packet = [0u8; 5];
            match socket.read_exact(&mut packet) {
                Ok(()) if packet[0] == 2 => {
                    rate = u32::from_be_bytes(packet[1..].try_into().unwrap()) as f64;
                }
                Ok(()) => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
            let bytes = (rate * 2.0).min(3.2e6) * time.elapsed().as_secs_f64();
            time = Instant::now();
            if socket
                .write_all(&vec![127; bytes as usize / 2 * 2])
                .is_err()
            {
                return;
            }
        }
    });
    let (engine, _audio) = Engine::start(Settings {
        sample_rate: 2_400_000,
        ..Default::default()
    });
    engine.set_sample_rate(2_400_000, true);
    engine.connect(&address);
    wait(&engine, "lower rate", |s| s.settings.sample_rate == 960_000);
    // The same choice again, as an interface sends it all the time, does not raise it.
    engine.set_sample_rate(2_400_000, true);
    std::thread::sleep(Duration::from_millis(2_500));
    let status = engine.status();
    assert_eq!(status.settings.sample_rate, 960_000);
    assert!(status.delivery > 0.9, "{}", status.delivery);
}

const STATION: f64 = 100_000_000.0;

/// Serves `clients` connections one after the other, each with a tone of `pitch` Hz on [`STATION`], and closes the
/// earlier ones after half a second. Reports every command it gets.
fn server(clients: usize, pitch: f64, commands: Sender<(u8, u32)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for client in 1..=clients {
            let (mut socket, _) = listener.accept().unwrap();
            socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
            socket
                .set_read_timeout(Some(Duration::from_millis(1)))
                .unwrap();
            let (mut rate, mut center, mut phase, mut tone) = (2_048_000.0, 0.0, 0.0f64, 0.0f64);
            let (started, mut sent) = (Instant::now(), 0.0);
            loop {
                let mut packet = [0u8; 5];
                match socket.read_exact(&mut packet) {
                    Ok(()) => {
                        let value = u32::from_be_bytes(packet[1..].try_into().unwrap());
                        match packet[0] {
                            1 => center = value as f64,
                            2 => rate = value as f64,
                            _ => {}
                        }
                        let _ = commands.send((packet[0], value));
                        continue;
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(_) => break,
                }
                if client < clients && started.elapsed() > Duration::from_millis(500) {
                    break;
                }
                while sent < started.elapsed().as_secs_f64() {
                    let block: Vec<u8> = (0..4096)
                        .flat_map(|_| {
                            tone = (tone + TAU * pitch / rate) % TAU;
                            phase = (phase
                                + TAU * (STATION - center + 50_000.0 * tone.sin()) / rate)
                                % TAU;
                            [phase.cos(), phase.sin()].map(|x| (127.5 + 60.0 * x).round() as u8)
                        })
                        .collect();
                    if socket.write_all(&block).is_err() {
                        break;
                    }
                    sent += 4096.0 / rate;
                }
            }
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

#[test]
fn receives_tunes_and_reconnects() {
    let (tx, commands) = channel();
    let address = server(2, 1000.0, tx);
    let (engine, mut audio) = Engine::start(Settings {
        volume: 1.0,
        ..Default::default()
    });
    engine.connect(&address);
    wait(&engine, "connected", |s| {
        s.connection == Connection::Connected
    });
    // The server hangs up; the engine must come back by itself.
    wait(&engine, "lost", |s| {
        matches!(s.connection, Connection::Retrying(_))
    });
    wait(&engine, "reconnected", |s| {
        s.connection == Connection::Connected
    });
    std::thread::sleep(Duration::from_millis(400));
    while audio.pop().is_ok() {}
    engine.take_spectra();
    std::thread::sleep(Duration::from_millis(700));

    assert!(
        engine.status().delivery > 0.9,
        "{}",
        engine.status().delivery
    );
    let samples: Vec<f32> = std::iter::from_fn(|| audio.pop().ok()).collect();
    assert!(samples.len() > 24_000, "{}", samples.len());
    let part = &samples[samples.len() - 24_000..];
    let crossings = part
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count();
    assert!(
        (498..=502).contains(&crossings),
        "1 kHz for half a second, got {crossings} periods"
    );
    let loudest = part.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!((0.6..0.9).contains(&loudest), "{loudest}");

    let frames = engine.take_spectra();
    assert!((12..=25).contains(&frames.len()), "{}", frames.len());
    let frame = frames.last().unwrap();
    assert_eq!(frame.levels.len(), SPECTRUM_BINS);
    // The power must be centred on the station.
    let power: Vec<f64> = frame
        .levels
        .iter()
        .map(|db| 10f64.powf(*db as f64 / 10.0))
        .collect();
    let middle = power
        .iter()
        .enumerate()
        .map(|(i, p)| i as f64 * p)
        .sum::<f64>()
        / power.iter().sum::<f64>();
    let frequency = frame.center + (middle / SPECTRUM_BINS as f64 - 0.5) * frame.sample_rate as f64;
    assert!((frequency - STATION).abs() < 5_000.0, "{frequency}");

    commands.try_iter().count();
    engine.set_mode(Mode::Nfm);
    engine.set_gain(Gain::Step(12));
    engine.set_frequency(145_500_000.0);
    wait(&engine, "tuned", |s| s.settings.frequency == 145_500_000.0);
    std::thread::sleep(Duration::from_millis(100));
    let sent: Vec<_> = commands.try_iter().collect();
    assert_eq!(sent, [(3, 1), (13, 12), (1, 145_260_000)]);
    engine.set_correction(10.0);
    wait(&engine, "corrected", |s| s.settings.correction_ppm == 10.0);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(engine.status().settings.center, 145_260_000.0);
    let sent: Vec<_> = commands.try_iter().collect();
    assert_eq!(sent, [(1, 145_258_547)]);

    engine.disconnect();
    wait(&engine, "disconnected", |s| {
        s.connection == Connection::Disconnected
    });
}

#[test]
fn stays_away_if_it_shall_not_reconnect() {
    let (tx, _commands) = channel();
    let address = server(2, 1000.0, tx);
    let (engine, _audio) = Engine::start(Settings::default());
    engine.set_reconnect(false);
    engine.connect(&address);
    wait(&engine, "lost", |s| {
        matches!(s.connection, Connection::Lost(_))
    });
    std::thread::sleep(Duration::from_millis(2_500));
    assert!(matches!(engine.status().connection, Connection::Lost(_)));
    // Until somebody asks for it.
    engine.connect(&address);
    wait(&engine, "connected", |s| {
        s.connection == Connection::Connected
    });
}

/// Periods of the tone in the last half second.
fn periods(audio: &mut AudioReceiver) -> usize {
    let samples: Vec<f32> = std::iter::from_fn(|| audio.pop().ok()).collect();
    assert!(samples.len() > 24_000, "{}", samples.len());
    samples[samples.len() - 24_000..]
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count()
}

#[test]
fn two_radios_run_independently() {
    let (tx, first_commands) = channel();
    let first_address = server(1, 1000.0, tx);
    let (tx, second_commands) = channel();
    let second_address = server(1, 600.0, tx);
    let (first, mut first_audio) = Engine::start(Settings::default());
    let (second, mut second_audio) = Engine::start(Settings {
        sample_rate: 1_920_000,
        ..Default::default()
    });
    first.connect(&first_address);
    second.connect(&second_address);
    for radio in [&first, &second] {
        wait(radio, "connected", |s| {
            s.connection == Connection::Connected
        });
    }
    std::thread::sleep(Duration::from_millis(400));
    let drain = |audio: &mut AudioReceiver| while audio.pop().is_ok() {};
    drain(&mut first_audio);
    drain(&mut second_audio);
    std::thread::sleep(Duration::from_millis(700));
    assert!((498..=502).contains(&periods(&mut first_audio)));
    assert!((298..=302).contains(&periods(&mut second_audio)));

    // Tuning one leaves the other alone, and so does removing it.
    first_commands.try_iter().count();
    second_commands.try_iter().count();
    first.set_mode(Mode::Nfm);
    first.set_frequency(145_500_000.0);
    wait(&first, "tuned", |s| s.settings.frequency == 145_500_000.0);
    std::thread::sleep(Duration::from_millis(100));
    assert!(first_commands.try_iter().count() > 0);
    assert_eq!(second_commands.try_iter().count(), 0);
    assert_eq!(
        (
            second.status().settings.frequency,
            second.status().settings.mode
        ),
        (STATION, Mode::Wfm)
    );
    drop(first);
    drain(&mut second_audio);
    std::thread::sleep(Duration::from_millis(700));
    assert!((298..=302).contains(&periods(&mut second_audio)));
    assert_eq!(second.status().connection, Connection::Connected);
}

/// Serves one connection with an AM station and a neighbour 3 kHz above it that is only a carrier.
fn am_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
        let rate = 960_000.0;
        // The band of the first setting: the station is 240 kHz above its middle. Repeats after 10 ms.
        let block: Vec<u8> = (0..9_600)
            .flat_map(|i| {
                let angle = |hz: f64| TAU * hz * i as f64 / rate;
                let strength = 0.2 * (1.0 + 0.5 * angle(1_000.0).sin());
                let (station, neighbour) = (angle(240_000.0), angle(243_000.0));
                [
                    strength * station.cos() + 0.1 * neighbour.cos(),
                    strength * station.sin() + 0.1 * neighbour.sin(),
                ]
                .map(|x| (x * 127.5 + 127.5).round() as u8)
            })
            .collect();
        let mut next = Instant::now();
        while socket.write_all(&block).is_ok() {
            next += Duration::from_millis(10);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    });
    address
}

/// A stick for shortwave with an AM station on 7.2 MHz, which it only hears in direct sampling on the second input.
/// As a real one, it adds half a step to every sample.
fn shortwave_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(1)))
            .unwrap();
        let (mut center, mut input, mut sample) = (0.0, 0, 0u64);
        let start = Instant::now();
        loop {
            let mut packet = [0u8; 5];
            match socket.read_exact(&mut packet) {
                Ok(()) => {
                    let value = u32::from_be_bytes(packet[1..].try_into().unwrap());
                    match packet[0] {
                        1 => center = value as f64,
                        9 => input = value,
                        _ => {}
                    }
                    continue;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
            while (sample as f64) < start.elapsed().as_secs_f64() * 960_000.0 {
                let block: Vec<u8> = (0..4096)
                    .flat_map(|_| {
                        sample += 1;
                        let angle = |hz: f64| TAU * (hz * sample as f64 / 960_000.0).fract();
                        let heard = if input == 2 { 0.2 } else { 0.0 };
                        let strength = heard * (1.0 + 0.5 * angle(1_000.0).sin());
                        let station = angle(7_200_000.0 - center);
                        [station.cos(), station.sin()]
                            .map(|x| (x * strength * 127.5 + 128.0).round() as u8)
                    })
                    .collect();
                if socket.write_all(&block).is_err() {
                    return;
                }
            }
        }
    });
    address
}

#[test]
fn hears_shortwave_and_goes_back() {
    let (engine, mut audio) = Engine::start(Settings {
        mode: Mode::Am,
        volume: 1.0,
        ..Default::default()
    });
    engine.connect(&shortwave_server());
    let mut hear = |frequency: f64| {
        engine.set_frequency(frequency);
        wait(&engine, "tuned", |s| {
            s.connection == Connection::Connected && s.settings.frequency == frequency
        });
        std::thread::sleep(Duration::from_millis(500));
        while audio.pop().is_ok() {}
        std::thread::sleep(Duration::from_millis(700));
        (periods(&mut audio), engine.status().level_db)
    };
    let (heard, strong) = hear(7_200_000.0);
    assert!((498..=502).contains(&heard), "{heard}");
    let frame = engine.take_spectra().pop().unwrap();
    let middle = &frame.levels[SPECTRUM_BINS / 2 - 3..SPECTRUM_BINS / 2 + 4];
    let line = middle.iter().fold(f32::MIN, |m, x| m.max(*x));
    assert!(
        line < strong - 60.0,
        "a line in the middle: {line} {strong}"
    );
    let (_, silence) = hear(100_000_000.0);
    assert!(silence < strong - 30.0, "{silence} {strong}");
    let (heard, _) = hear(7_200_000.0);
    assert!((498..=502).contains(&heard), "{heard}");
}

#[test]
fn hears_am_and_records_sound_and_signal() {
    let folder = std::env::temp_dir().join(format!("perfect-sdr-engine-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let (engine, mut audio) = Engine::start(Settings {
        mode: Mode::Am,
        volume: 1.0,
        processing: Processing {
            width: Some(4_000.0),
            ..Default::default()
        },
        ..Default::default()
    });
    engine.connect(&am_server());
    wait(&engine, "connected", |s| {
        s.connection == Connection::Connected
    });
    std::thread::sleep(Duration::from_millis(600));
    while audio.pop().is_ok() {}
    // Recordings are not affected by the volume.
    engine.record_sound(Some((folder.clone(), Format::Wav)));
    engine.record_signal(Some(folder.clone()));
    std::thread::sleep(Duration::from_millis(900));
    let heard = periods(&mut audio);
    assert!((498..=502).contains(&heard), "{heard}");
    // The strongest tone is where it is heard.
    let tones = engine.heard();
    let strongest = (0..tones.len()).max_by(|a, b| tones[*a].total_cmp(&tones[*b]));
    let pitch = strongest.unwrap() as f32 * HEARD_STEP;
    assert!((pitch - 1000.0).abs() < 25.0, "{pitch}");
    engine.set_volume(0.0);
    let status = engine.status();
    let (sound, signal) = (status.sound_file.unwrap(), status.signal_file.unwrap());
    assert!(sound.seconds > 0.6 && signal.seconds > 0.6);
    // Another band ends the file and starts the next one.
    engine.set_center(100_100_000.0);
    std::thread::sleep(Duration::from_millis(600));
    engine.record_sound(None);
    engine.record_signal(None);
    wait(&engine, "stopped", |s| {
        s.sound_file.is_none() && s.signal_file.is_none()
    });
    assert_eq!(engine.take_record_error(), None);

    let read = |path: &std::path::Path| -> Vec<i16> {
        let bytes = std::fs::read(path).unwrap();
        let size = u32::from_le_bytes(bytes[76..80].try_into().unwrap()) as usize;
        assert_eq!(bytes.len(), 80 + size);
        let values = bytes[80..].chunks(2);
        values.map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
    };
    let recorded = read(&sound.path);
    let loudest = recorded[..24_000].iter().map(|x| x.unsigned_abs()).max();
    assert!((6_000..20_000).contains(&loudest.unwrap()), "{loudest:?}");
    let signals: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with("_IQ.wav"))
        .collect();
    assert_eq!(signals.len(), 2, "{signals:?}");
    assert!(signal.path.to_string_lossy().contains("_99760000Hz_IQ"));
    // I and Q are not mixed up: the station lies above the middle, so the phase grows.
    let values = read(&signal.path);
    let turn = values[..4_000]
        .chunks(2)
        .collect::<Vec<_>>()
        .windows(2)
        .map(|w| w[0][0] as i64 * w[1][1] as i64 - w[0][1] as i64 * w[1][0] as i64)
        .sum::<i64>();
    assert!(turn > 0);

    engine.record_sound(Some((sound.path.join("no folder"), Format::Flac)));
    let start = Instant::now();
    while engine.take_record_error().is_none() {
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(engine.status().sound_file.is_none());
    drop(engine);
    std::fs::remove_dir_all(folder).unwrap();
}

/// Sends the beginning of an SSTV picture in narrow FM on [`STATION`] - 100 kHz, 3 kHz beside it as a satellite would.
fn picture_server(mode: PictureMode, seconds: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let sound = test_signal::sound(mode, &test_signal::picture(mode), 0.0, 0.0);
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
        // The default settings: 960000 samples per second and 99.76 MHz in the middle.
        let (mut phase, mut next) = (0.0f64, Instant::now());
        // Half a second of carrier first, until the receiver has settled.
        let sound = std::iter::repeat_n(0.0, 24_000).chain(sound);
        let sound: Vec<f32> = sound.take(48_000 * seconds).collect();
        for part in sound.chunks(480) {
            let block: Vec<u8> = part
                .iter()
                .flat_map(|x| std::iter::repeat_n(*x as f64, 20))
                .flat_map(|x| {
                    phase = (phase + TAU * (143_000.0 + 5_000.0 * x) / 960_000.0) % TAU;
                    [phase.cos(), phase.sin()].map(|x| (127.5 + 60.0 * x).round() as u8)
                })
                .collect();
            if socket.write_all(&block).is_err() {
                return;
            }
            next += Duration::from_millis(10);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        std::thread::sleep(Duration::from_secs(60));
    });
    address
}

#[test]
fn receives_pictures_whatever_is_done_to_the_sound() {
    let mode = PictureMode::Robot36;
    let mut settings = Settings {
        mode: Mode::Nfm,
        // Neither the volume nor what makes a voice clearer may damage the picture.
        volume: 0.0,
        squelch_db: Some(0.0),
        processing: Processing {
            agc: Agc::Fast,
            reduction_db: Some(30.0),
            notch: Some(Notch::Auto),
            ..Default::default()
        },
        ..Default::default()
    };
    settings.frequency = STATION - 100_000.0;
    let (engine, _audio) = Engine::start(settings);
    engine.connect(&picture_server(mode, 6));
    let start = Instant::now();
    let received = loop {
        if let Some(now) = engine.picture().filter(|p| p.picture.rows >= 20) {
            break now;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "no picture");
        std::thread::sleep(Duration::from_millis(20));
    };
    let picture = &received.picture;
    assert_eq!(picture.mode, mode);
    assert!(picture.from_start && !picture.finished);
    assert_eq!(received.frequency, STATION - 100_000.0);
    let sent = test_signal::picture(mode);
    let count = 19 * picture.width * 3;
    let pairs = picture.pixels[..count].iter().zip(&sent);
    let sum: u32 = pairs.map(|(a, b)| a.abs_diff(*b) as u32).sum();
    assert!(sum / (count as u32) < 12, "{}", sum / count as u32);

    // Another station ends it.
    assert!(engine.take_pictures().is_empty());
    engine.set_frequency(STATION - 50_000.0);
    let start = Instant::now();
    let finished = loop {
        if let Some(finished) = engine.take_pictures().pop() {
            break finished;
        }
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(finished.picture.finished && finished.number == received.number);
}

#[test]
fn receives_pictures_beside_what_is_heard() {
    let mode = PictureMode::Robot36;
    let place = STATION - 100_000.0;
    let mut settings = Settings {
        mode: Mode::Am,
        ..Default::default()
    };
    settings.frequency = STATION - 300_000.0;
    let (engine, _audio) = Engine::start(settings);
    let channel = PictureChannel {
        frequency: place,
        mode: Mode::Nfm,
        processing: Processing::default(),
    };
    engine.set_picture_channel(Some(channel));
    engine.connect(&picture_server(mode, 6));
    let wait_for = |rows: usize| {
        let start = Instant::now();
        loop {
            if let Some(now) = engine.picture().filter(|p| p.picture.rows >= rows) {
                return now;
            }
            assert!(start.elapsed() < Duration::from_secs(15), "no picture");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let first = wait_for(6);
    assert_eq!((first.frequency, first.picture.mode), (place, mode));

    // What is heard may change without an end of the picture.
    engine.set_mode(Mode::Nfm);
    engine.set_frequency(STATION - 250_000.0);
    let later = wait_for(first.picture.rows + 6);
    assert_eq!(later.number, first.number);
    assert!(engine.take_pictures().is_empty());
    let settings = engine.status().settings;
    assert_eq!(settings.frequency, STATION - 250_000.0);

    // Out of the band there is nothing more to receive.
    engine.set_picture_channel(Some(PictureChannel {
        frequency: place + 50e6,
        ..channel
    }));
    let start = Instant::now();
    while engine.take_pictures().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(2), "not finished");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(engine.status().settings.center, settings.center);
}
