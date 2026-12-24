// SPDX-License-Identifier: MPL-2.0

//! The scanner with a whole engine, against a small `rtl_tcp` server whose stations stay where they are when it is tuned.

use std::f32::consts::TAU;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use perfect_sdr_engine::scan::{Order, Plan, Rules, Scanner, Stop};
use perfect_sdr_engine::{Engine, Mode, Settings};

/// FM channels, 8 kHz wide.
const STATIONS: [f64; 4] = [430.1e6, 431.95e6, 433.5e6, 435.8e6];
/// So long after it was tuned the old band still arrives.
const DELAY: Duration = Duration::from_millis(80);

fn server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
        let timeout = Some(Duration::from_millis(1));
        socket.set_read_timeout(timeout).unwrap();
        let (mut rate, mut center, mut next) = (960e3, 0.0, None);
        let (started, mut sent, mut seed) = (Instant::now(), 0.0, 1u32);
        let mut phases = [0.0f32; STATIONS.len()];
        let mut tone = 0.0f32;
        loop {
            let mut packet = [0u8; 5];
            match socket.read_exact(&mut packet) {
                Ok(()) => {
                    let value = u32::from_be_bytes(packet[1..].try_into().unwrap()) as f64;
                    match packet[0] {
                        1 => next = Some((value, Instant::now() + DELAY)),
                        2 => rate = value,
                        _ => {}
                    }
                    continue;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
            if let Some((value, _)) = next.filter(|n| n.1 < Instant::now()) {
                (center, next) = (value, None);
            }
            while sent < started.elapsed().as_secs_f64() {
                let near = |f: &f64| (f - center).abs() < rate / 2.0;
                let mut block = Vec::with_capacity(8192);
                for _ in 0..4096 {
                    tone = (tone + TAU * 700.0 / rate as f32) % TAU;
                    let swing = 2_500.0 * tone.sin();
                    // The constant part makes the line in the middle that such radios have.
                    let mut sum = (2.0, -1.5);
                    for (phase, station) in phases.iter_mut().zip(STATIONS) {
                        if near(&station) {
                            let hz = (station - center) as f32 + swing;
                            *phase = (*phase + TAU * hz / rate as f32) % TAU;
                            sum = (sum.0 + 9.0 * phase.cos(), sum.1 + 9.0 * phase.sin());
                        }
                    }
                    for part in [sum.0, sum.1] {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let noise = (seed >> 16) as f32 / 65_536.0 * 8.0 - 4.0;
                        block.push((127.5 + part + noise).round() as u8);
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

/// Runs the scanner until `done` says so and returns what it noted and listened to.
fn run(
    engine: &Engine,
    scanner: &mut Scanner,
    done: impl Fn(&Scanner, &[f64]) -> bool,
) -> (Vec<f64>, Vec<f64>) {
    let (mut noted, mut heard) = (Vec::new(), Vec::new());
    let start = Instant::now();
    while !done(scanner, &heard) {
        assert!(start.elapsed() < Duration::from_secs(20), "{heard:?}");
        let progress = scanner.update(Instant::now(), &engine.take_spectra());
        noted.extend(progress.hits.iter().map(|h| h.frequency));
        match progress.order {
            Some(Order::Center(hz)) => engine.set_center(hz),
            Some(Order::Listen(hit)) => {
                engine.set_frequency(hit.frequency);
                heard.push(hit.frequency);
            }
            None => {}
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    noted.sort_by(f64::total_cmp);
    noted.dedup();
    (noted, heard)
}

#[test]
fn finds_the_stations_of_a_band_and_listens() {
    let (engine, _audio) = Engine::start(Settings {
        sample_rate: 1_920_000,
        mode: Mode::Nfm,
        ..Default::default()
    });
    engine.connect(&server());
    let plan = Plan::Range {
        from: 430e6,
        to: 436e6,
        step: 12.5e3,
        width: 15e3,
    };
    let rules = Rules {
        stop: Stop::Never,
        ..Default::default()
    };
    let mut scanner = Scanner::new(plan.clone(), rules, 1.92e6).unwrap();
    assert_eq!(scanner.moves(), 4);
    let (noted, heard) = run(&engine, &mut scanner, |s, _| s.rounds().0 == 3);
    assert_eq!(noted, STATIONS);
    assert!(heard.is_empty());
    // Four moves with a settling time each.
    let time = scanner.rounds().1.unwrap();
    assert!(time < Duration::from_secs(3), "{time:?}");

    let rules = Rules {
        stop: Stop::AtMost(Duration::from_millis(300)),
        ..Default::default()
    };
    let mut scanner = Scanner::new(plan, rules, 1.92e6).unwrap();
    let (_, heard) = run(&engine, &mut scanner, |_, heard| heard.len() == 5);
    assert_eq!(heard[..4], STATIONS);
    assert_eq!(heard[4], STATIONS[0]);
    let start = Instant::now();
    while engine.status().settings.frequency != STATIONS[0] {
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(5));
    }
}
