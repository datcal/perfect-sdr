// SPDX-License-Identifier: MPL-2.0

use super::test_signal::*;
use super::*;

/// A kind of signal: its name here, what it is, half of the marked width, its own width and how it is made.
type Case = (
    &'static str,
    &'static [Kind],
    f32,
    f32,
    fn(f64, usize, u64) -> Vec<Complex32>,
);

const CASES: &[Case] = &[
    ("carrier", &[Kind::Carrier], 1.5e3, 100.0, |r, n, _| {
        carrier(r, n)
    }),
    ("morse 12", &[Kind::Morse], 1.5e3, 150.0, |r, n, s| {
        morse(r, n, 12.0, s)
    }),
    ("morse 28", &[Kind::Morse], 1.5e3, 200.0, |r, n, s| {
        morse(r, n, 28.0, s)
    }),
    ("am voice", &[Kind::Am], 5e3, 6e3, |r, n, s| {
        am(&voice(r, n, s), 0.8)
    }),
    ("am quiet", &[Kind::Am], 5e3, 6e3, |r, n, s| {
        am(&voice(r, n, s), 0.4)
    }),
    ("usb", &[Kind::Usb], 2.2e3, 2.5e3, |r, n, s| {
        sideband(r, &voice(r, n, s), true)
    }),
    ("lsb", &[Kind::Lsb], 2.2e3, 2.5e3, |r, n, s| {
        sideband(r, &voice(r, n, s), false)
    }),
    ("nfm", &[Kind::Fm], 10e3, 10e3, |r, n, s| {
        fm(r, &voice(r, n, s), 4e3)
    }),
    ("nfm narrow", &[Kind::Fm], 10e3, 7e3, |r, n, s| {
        fm(r, &voice(r, n, s), 2.2e3)
    }),
    ("station", &[Kind::Broadcast], 120e3, 130e3, |r, n, s| {
        station(r, n, s)
    }),
    ("packet", &[Kind::Packet], 10e3, 11e3, |r, n, s| {
        fm(r, &packet_sound(r, n, s), 3e3)
    }),
    ("packet bursts", &[Kind::Packet], 10e3, 11e3, |r, n, s| {
        let sent = fm(r, &packet_sound(r, n, s), 3e3).into_iter().enumerate();
        let on = |i: usize| f32::from((i as f64 / r + 0.3) % 1.5 < 0.8);
        sent.map(|(i, x)| x * on(i)).collect()
    }),
    ("sstv fm", &[Kind::Sstv], 10e3, 10e3, |r, n, _| {
        fm(r, &picture_sound(r, n), 3e3)
    }),
    ("sstv usb", &[Kind::Sstv], 2.2e3, 1.6e3, |r, n, _| {
        sideband(r, &picture_sound(r, n), true)
    }),
    ("ook 2k", &[Kind::Keyed], 15e3, 6e3, |r, n, s| {
        keyed(r, n, 2e3, s)
    }),
    ("rtty", &[Kind::Shifted(2)], 1.5e3, 250.0, |r, n, s| {
        shifted(r, n, 45.45, 170.0, 2, false, s)
    }),
    ("gmsk 4800", &[Kind::Shifted(2)], 8e3, 6e3, |r, n, s| {
        shifted(r, n, 4.8e3, 2.4e3, 2, true, s)
    }),
    ("fsk 9600", &[Kind::Shifted(2)], 15e3, 15e3, |r, n, s| {
        shifted(r, n, 9.6e3, 6e3, 2, true, s)
    }),
    (
        "fsk 9600 gliding",
        &[Kind::Shifted(2)],
        15e3,
        15e3,
        |r, n, s| gliding(r, n, 9.6e3, 6e3, s),
    ),
    ("4fsk 4800", &[Kind::Shifted(4)], 10e3, 8e3, |r, n, s| {
        shifted(r, n, 4.8e3, 3.9e3, 4, true, s)
    }),
    ("4fsk 2400", &[Kind::Shifted(4)], 6e3, 4e3, |r, n, s| {
        shifted(r, n, 2.4e3, 2.1e3, 4, true, s)
    }),
    ("bpsk 31", &[Kind::Phase(2)], 1.5e3, 40.0, |r, n, s| {
        soft_phases(r, n, 31.25, s)
    }),
    ("bpsk 400", &[Kind::Phase(2)], 1.5e3, 500.0, |r, n, s| {
        phases(r, n, 400.0, 2, s)
    }),
    ("bpsk 1200", &[Kind::Phase(2)], 3e3, 1.6e3, |r, n, s| {
        phases(r, n, 1.2e3, 2, s)
    }),
    ("qpsk 72k", &[Kind::Phase(4)], 75e3, 95e3, |r, n, s| {
        phases(r, n, 72e3, 4, s)
    }),
    ("ofdm", &[Kind::Wide], 60e3, 80e3, |r, n, s| {
        carriers(r, n, 80e3, s)
    }),
];

fn listen(case: &Case, snr_db: f32, seed: u64) -> (Option<Finding>, f64) {
    let (name, _, reach, width, make) = case;
    let rate = (*reach as f64 * 5.0).max(12e3);
    let count = ((rate * SECONDS as f64) as usize).min(1_000_000);
    let signal = make(rate, count + 2_000, seed);
    let offset = *reach as f64 * 0.12 * if seed % 2 == 0 { 1.0 } else { -1.0 };
    let samples = receive(&signal, rate, offset, snr_db, *width, seed);
    let place = if *name == "lsb" { 7.1e6 } else { 145e6 };
    (identify(&samples, rate as f32, *reach, 1.0, place), offset)
}

/// The finding of every case, each in a thread because there are many.
fn all(snr_db: f32, seed: u64) -> Vec<(&'static Case, Option<Finding>, f64)> {
    std::thread::scope(|scope| {
        let threads: Vec<_> = CASES
            .iter()
            .map(|case| scope.spawn(move || (case, listen(case, snr_db, seed))))
            .collect();
        let found = threads.into_iter().map(|t| t.join().unwrap());
        found.map(|(case, (f, offset))| (case, f, offset)).collect()
    })
}

#[test]
fn recognizes_every_kind() {
    for (snr, seed) in [(20.0, 1), (40.0, 2)] {
        for ((name, kinds, _, width, _), found, offset) in all(snr, seed) {
            let found = found.unwrap_or_else(|| panic!("{name} at {snr} dB not found"));
            let first = found.guesses.first();
            assert!(
                first.is_some_and(|g| kinds.contains(&g.kind)),
                "{name} at {snr} dB: {found:?}"
            );
            assert!(
                (found.offset as f64 - offset).abs() < *width as f64 * 0.35 + 20.0,
                "{name}: {found:?}"
            );
        }
    }
}

/// It may not know, but it must not be sure of something wrong.
fn check_careful(what: &str, (name, kinds, ..): &Case, found: Option<Finding>) {
    let Some(found) = found else { return };
    let wrong = |g: &&Guess| {
        // What is left of weak AM is its carrier.
        let near = matches!((kinds[0], g.kind), (Kind::Am, Kind::Carrier))
            || matches!((kinds[0], g.kind), (Kind::Shifted(_), Kind::Shifted(0)));
        g.fit > 0.75 && !near && !kinds.contains(&g.kind)
    };
    let first = found.guesses.iter().take(1).find(wrong);
    assert_eq!(first, None, "{name} {what}: {found:?}");
}

#[test]
fn is_careful_with_weak_signals() {
    for (snr, seed) in [(3.0, 5), (8.0, 3), (12.0, 4)] {
        for (case, found, _) in all(snr, seed) {
            check_careful(&format!("at {snr} dB"), case, found);
        }
    }
}

#[test]
fn is_careful_with_narrow_boxes() {
    for (part, seed) in [(0.3, 1), (0.4, 2), (0.5, 3), (0.65, 4)] {
        std::thread::scope(|scope| {
            for case in CASES {
                scope.spawn(move || {
                    let narrow = (case.0, case.1, case.2 * part, case.3, case.4);
                    let found = listen(&narrow, 30.0, seed).0;
                    check_careful(&format!("in {part} of its box"), case, found);
                });
            }
        });
    }
}

/// Half of the box is enough to tell two frequencies from four.
#[test]
fn counts_frequencies_in_a_narrow_box() {
    for name in ["fsk 9600", "fsk 9600 gliding", "4fsk 2400"] {
        let case = CASES.iter().find(|c| c.0 == name).unwrap();
        let narrow = (case.0, case.1, case.2 * 0.5, case.3, case.4);
        let found = listen(&narrow, 30.0, 2).0.unwrap();
        assert_eq!(found.guesses[0].kind, case.1[0], "{name}: {found:?}");
    }
}

#[test]
fn finds_the_clock_of_data() {
    let rates = [
        ("rtty", 45.45, 170.0),
        ("fsk 9600", 9600.0, 6000.0),
        ("4fsk 4800", 4800.0, 3900.0),
        ("bpsk 1200", 1200.0, 0.0),
        ("qpsk 72k", 72e3, 0.0),
    ];
    for (name, rate, shift) in rates {
        let case = CASES.iter().find(|c| c.0 == name).unwrap();
        let found = listen(case, 25.0, 7).0.unwrap();
        let measured = found.symbol_rate.unwrap();
        assert!((measured / rate - 1.0).abs() < 0.002, "{name}: {found:?}");
        // Rounded data does not stay long at its outer frequencies.
        assert!(
            (found.shift.unwrap_or(0.0) - shift).abs() < shift * 0.3 + 1.0,
            "{name}: {found:?}"
        );
        assert!(found.used_by().is_some(), "{name}");
    }
}

#[test]
fn noise_is_no_signal() {
    for seed in 0..12 {
        assert_eq!(
            identify(&hiss(36_000, 12e3, seed), 12e3, 3e3, 1.0, 145e6),
            None,
            "{seed}"
        );
    }
}

#[test]
fn collects_a_part_of_the_band() {
    let rate = 960_000;
    let signal = morse(rate as f64, rate * 4, 20.0, 1);
    // A strong station beside the part must not matter.
    let other = carrier(rate as f64, signal.len());
    let samples: Vec<_> = receive(&signal, rate as f64, 200_300.0, 25.0, 200.0, 1)
        .iter()
        .zip(&other)
        .enumerate()
        .map(|(i, (x, o))| {
            x + o * Complex32::from_polar(3e3, (i % 5) as f32 * std::f32::consts::TAU / 5.0)
        })
        .collect();
    let mut collector = Collector::new(rate as u32, 200e3, 1.5e3);
    let full = samples
        .chunks(16_384)
        .position(|block| collector.push(block));
    assert!((170..182).contains(&full.unwrap()), "{full:?}");
    let found = collector.identify(145.2e6).unwrap();
    assert_eq!(found.guesses[0].kind, Kind::Morse, "{found:?}");
    assert!((found.carrier - 300.0).abs() < 5.0, "{found:?}");
    assert_eq!(found.mode(), Some(Mode::Cw));
}
