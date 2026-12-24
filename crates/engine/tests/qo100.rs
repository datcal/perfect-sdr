// SPDX-License-Identifier: MPL-2.0

//! Beacon and siren through the whole chain, against a small `rtl_tcp` server that plays the transponder.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

use perfect_sdr_dsp::qo100::test_signal::{Station, Transponder};
use perfect_sdr_engine::{BeaconLock, Engine, Mode, Settings, TransponderReport};

const BEACON: f64 = 739_750_000.0;
const DRIFT: f64 = 17_300.0;

fn server(siren: Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(1)))
            .unwrap();
        let (mut rate, mut center) = (960_000, 0.0);
        let mut sky = Transponder::new(rate, 0.0, 45.0);
        let mut started = Instant::now();
        loop {
            let mut packet = [0u8; 5];
            match socket.read_exact(&mut packet) {
                Ok(()) => {
                    let value = u32::from_be_bytes(packet[1..].try_into().unwrap());
                    match packet[0] {
                        1 => center = value as f64,
                        2 => rate = value,
                        _ => {}
                    }
                    sky = Transponder::new(rate, BEACON + DRIFT - center, 45.0);
                    started = Instant::now();
                    continue;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
            sky.station = Some(Station {
                offset: 80_000.0,
                over_beacon_db: 3.0,
                siren: siren.load(SeqCst).then_some((900.0, 1400.0, 0.2)),
            });
            for _ in 0..8 {
                if sky.seconds() >= started.elapsed().as_secs_f64() {
                    break;
                }
                let block: Vec<u8> = sky
                    .block(8192)
                    .iter()
                    .flat_map(|x| [x.re, x.im])
                    .map(|x| (127.5 + 127.5 * x).round().clamp(0.0, 255.0) as u8)
                    .collect();
                if socket.write_all(&block).is_err() {
                    return;
                }
            }
        }
    });
    address
}

fn wait(engine: &Engine, what: &str, condition: impl Fn(&TransponderReport) -> bool) {
    let start = Instant::now();
    while !engine.transponder().is_some_and(|r| condition(&r)) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timeout: {what}: {:?}",
            engine.transponder()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn locks_to_the_beacon_and_hears_the_siren() {
    let siren = Arc::new(AtomicBool::new(false));
    let address = server(siren.clone());
    let (engine, _audio) = Engine::start(Settings::default());
    engine.set_mode(Mode::Usb);
    // The beacon is far outside at first.
    engine.set_frequency(BEACON + 2_000_000.0);
    engine.connect(&address);
    assert!(engine.transponder().is_none(), "nobody has asked for it");
    engine.watch_transponder(Some(BEACON));
    wait(&engine, "out of band", |r| r.lock == BeaconLock::OutOfBand);

    engine.set_frequency(BEACON + 80_000.0);
    let locked = |r: &TransponderReport| matches!(r.lock, BeaconLock::Locked(hz) if (hz - BEACON - DRIFT).abs() < 5.0);
    wait(&engine, "locked", locked);
    // Along with the drift, to where the station really is.
    engine.set_frequency(BEACON + 80_000.0 + DRIFT);
    wait(&engine, "level", |r| {
        r.over_beacon_db.is_some_and(|db| (db - 3.0).abs() < 3.0)
    });
    assert_eq!(engine.transponder().unwrap().siren, None);
    siren.store(true, SeqCst);
    wait(&engine, "siren", |r| r.siren.is_some());
    siren.store(false, SeqCst);
    wait(&engine, "quiet", |r| r.siren.is_none());

    // In another part of the band the drift is still the same.
    engine.set_center(BEACON - 100_000.0);
    wait(&engine, "locked again", locked);

    engine.watch_transponder(None);
    let start = Instant::now();
    while engine.transponder().is_some() {
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(20));
    }
}
