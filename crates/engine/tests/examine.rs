// SPDX-License-Identifier: MPL-2.0

//! Finding out what kind of signal is received, with a small `rtl_tcp` server that makes up the signal.

use std::f64::consts::TAU;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use perfect_sdr_engine::{Connection, Engine, Progress, Settings, SignalKind};

const DATA: f64 = 145_100_000.0;

/// Data at 9600 baud that jumps between two frequencies, in noise.
fn server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(1)))
            .unwrap();
        let (mut rate, mut center) = (960_000.0, 0.0);
        let (mut phase, mut clock, mut bit) = (0.0f64, 0.0, 1.0);
        let mut state = 0x1234_5678_9abc_def1u64;
        let mut random = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let (started, mut sent) = (Instant::now(), 0.0);
        loop {
            let mut packet = [0u8; 5];
            match socket.read_exact(&mut packet) {
                Ok(()) => {
                    let value = u32::from_be_bytes(packet[1..].try_into().unwrap()) as f64;
                    match packet[0] {
                        1 => center = value,
                        2 => rate = value,
                        _ => {}
                    }
                    continue;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
            while sent < started.elapsed().as_secs_f64() {
                let mut block = Vec::with_capacity(8192);
                for _ in 0..4096 {
                    clock += 9_600.0 / rate;
                    if clock >= 1.0 {
                        clock -= 1.0;
                        bit = if random() < 0.5 { -1.0 } else { 1.0 };
                    }
                    phase = (phase + TAU * (DATA - center + 3_000.0 * bit) / rate) % TAU;
                    for x in [phase.cos(), phase.sin()] {
                        let noise = (random() + random() + random() - 1.5) * 12.0;
                        block.push((127.5 + 20.0 * x + noise).round() as u8);
                    }
                }
                if socket.write_all(&block).is_err() {
                    return;
                }
                sent += 4096.0 / rate;
            }
        }
    });
    address
}

fn answer(engine: &Engine, seconds: u64) -> Progress {
    let start = Instant::now();
    loop {
        match engine.examination().map(|e| e.progress) {
            Some(Progress::Listening(_)) | None => {}
            Some(progress) => return progress,
        }
        assert!(start.elapsed() < Duration::from_secs(seconds), "no answer");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn says_what_a_signal_is() {
    let mut settings = Settings::default();
    (settings.frequency, settings.center) = (145e6, 145.2e6);
    let (engine, _audio) = Engine::start(settings);
    assert_eq!(engine.examination(), None);
    engine.connect(&server());
    let start = Instant::now();
    while engine.status().connection != Connection::Connected {
        assert!(start.elapsed() < Duration::from_secs(8));
        std::thread::sleep(Duration::from_millis(5));
    }
    // The second question counts.
    engine.examine(Some((145.3e6, 145.31e6)));
    engine.examine(Some((DATA - 14e3, DATA + 16e3)));
    let Progress::Found(found) = answer(&engine, 40) else {
        panic!("{:?}", engine.examination());
    };
    assert_eq!(
        found.finding.guesses[0].kind,
        SignalKind::Shifted(2),
        "{found:?}"
    );
    assert!((found.frequency - DATA).abs() < 1e3, "{found:?}");
    assert!((found.finding.symbol_rate.unwrap() - 9_600.0).abs() < 10.0);

    // Outside of what is received, and when the radio is tuned to something else.
    engine.examine(Some((150e6, 150.01e6)));
    assert_eq!(answer(&engine, 5), Progress::Interrupted);
    engine.examine(Some((DATA - 14e3, DATA + 16e3)));
    engine.set_center(146e6);
    assert_eq!(answer(&engine, 5), Progress::Interrupted);
    engine.examine(None);
    assert_eq!(engine.examination(), None);
}
