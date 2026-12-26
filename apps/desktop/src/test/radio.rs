// SPDX-License-Identifier: MPL-2.0

//! The app with a radio on the network. It is an `rtl_tcp` server that makes up a station.

use std::f64::consts::TAU;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running};
use crate::station::{clock_at, date_at, now};

/// Here somebody whistles in narrow FM.
const STATION: f64 = 145.5e6;

/// Serves one client after the other.
fn radio() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        while let Ok((mut socket, _)) = listener.accept() {
            if socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").is_err() {
                continue;
            }
            let wait = Some(Duration::from_millis(1));
            socket.set_read_timeout(wait).unwrap();
            let (mut rate, mut center, mut time) = (2.4e6, 100e6, Instant::now());
            let (mut carrier, mut tone, mut seed) = (0.0f64, 0.0f64, 1u32);
            loop {
                let mut packet = [0; 5];
                if socket.read_exact(&mut packet).is_ok() {
                    let value = u32::from_be_bytes(packet[1..].try_into().unwrap()) as f64;
                    match packet[0] {
                        1 => center = value,
                        2 => rate = value,
                        _ => {}
                    }
                }
                let count = (time.elapsed().as_secs_f64() * rate) as usize;
                if count < 2000 {
                    continue;
                }
                time += Duration::from_secs_f64(count as f64 / rate);
                let heard = (STATION - center).abs() < rate / 2.0;
                let mut block = Vec::with_capacity(count * 2);
                for _ in 0..count {
                    tone = (tone + 1000.0 / rate).fract();
                    let shift = STATION - center + 2500.0 * (tone * TAU).sin();
                    carrier = (carrier + shift / rate).fract();
                    let (sin, cos) = (carrier * TAU).sin_cos();
                    for part in [cos, sin] {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let noise = (seed >> 24) as f64 / 32.0 - 4.0;
                        let signal = if heard { part * 40.0 } else { 0.0 };
                        block.push((127.5 + signal + noise) as u8);
                    }
                }
                if socket.write_all(&block).is_err() {
                    break;
                }
            }
        }
    });
    address
}

/// The receiver that is selected.
fn receiver(state: &Value) -> &Value {
    let mut all = state["receivers"].as_array().unwrap().iter();
    all.find(|r| r["selected"] == true).unwrap_or(&Value::Null)
}

fn connected(cx: &mut TestAppContext) -> Running {
    let mut app = Running::start(cx, Device::Computer);
    app.call("radio", json!({"action": "connect", "radio": radio()}));
    app.call("radio", json!({"center_hz": STATION}));
    app.call("receiver", json!({"frequency_hz": STATION, "mode": "NFM"}));
    app.until("the station is not received", |s| {
        receiver(s)["above_noise_db"]
            .as_f64()
            .is_some_and(|db| db > 15.0)
    });
    app
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    all.map(|f| f.path()).collect()
}

#[gpui::test]
fn receives_measures_and_records(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    let signals = app.call("signals", json!({"count": 1}));
    let strongest = signals["signals"][0]["frequency_hz"].as_f64().unwrap();
    assert!((strongest - STATION).abs() < 5e3, "{signals}");
    let measured = app.call("measure", json!({"at_hz": STATION, "identify": true}));
    let middle = measured["measured"]["signal_middle_hz"].as_f64().unwrap();
    assert!((middle - STATION).abs() < 2e3, "{measured}");

    app.call(
        "set",
        json!({"values": {"Record audio": true, "Record spectrum": true}}),
    );
    app.until("nothing is recorded", |s| {
        let all = s["recordings"].as_array().unwrap();
        all.len() == 2 && all.iter().all(|r| r["seconds"].as_f64().unwrap() >= 1.0)
    });
    app.call(
        "set",
        json!({"values": {"Record audio": false, "Record spectrum": false}}),
    );
    app.until("the recordings do not end", |s| {
        s["recordings"] == json!([])
    });
    let folder = app.look(|s| s.recordings_folder());
    assert!(folder.starts_with(&app.home));
    let made = files(&folder);
    assert_eq!(made.len(), 2, "{made:?}");
    let list = app.call("recordings", json!({}));
    assert_eq!(list["files"].as_array().unwrap().len(), 2, "{list}");

    // The band can be played like a radio of its own.
    let band = made
        .iter()
        .find(|f| f.to_string_lossy().contains("IQ"))
        .unwrap();
    app.call(
        "recordings",
        json!({"file": band.file_name().unwrap().to_str()}),
    );
    app.until("the band is not played", |s| !s["playing"].is_null());
    app.call("receiver", json!({"frequency_hz": STATION, "mode": "NFM"}));
    app.until("the station is not in the recording", |s| {
        receiver(s)["above_noise_db"]
            .as_f64()
            .is_some_and(|db| db > 15.0)
    });
    app.call("recordings", json!({"action": "close"}));
}

#[gpui::test]
fn records_at_the_chosen_time_and_goes_back(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    app.call(
        "receiver",
        json!({"frequency_hz": STATION + 200e3, "mode": "AM"}),
    );
    let before = receiver(&app.state()).clone();
    // Began a moment ago.
    let (date, time) = (date_at(now()), clock_at(now())[..5].to_string());
    app.call(
        "schedule",
        json!({"action": "add", "date": date, "time": time, "minutes": 5, "frequency_hz": STATION, "mode": "NFM"}),
    );
    let state = app.until("it does not begin", |s| {
        s["recordings"][0]["seconds"]
            .as_f64()
            .is_some_and(|t| t >= 1.0)
    });
    assert_eq!(receiver(&state)["frequency_hz"], STATION);
    assert_eq!(receiver(&state)["mode"], "NFM");
    app.call("schedule", json!({"action": "delete", "number": 0}));
    let state = app.until("it does not end", |s| s["recordings"] == json!([]));
    for part in ["frequency_hz", "mode", "width_khz"] {
        assert_eq!(receiver(&state)[part], before[part], "{part}");
    }
    let folder = app.look(|s| s.recordings_folder());
    assert_eq!(files(&folder).len(), 1);
}

#[gpui::test]
fn corrects_the_clock_of_the_radio(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    app.call("radio", json!({"correction_ppm": 20}));
    assert_eq!(app.state()["radios"][0]["correction_ppm"], 20.0);
    assert!(
        app.try_call("radio", json!({"correction_ppm": 201}))
            .is_err()
    );
    app.call("radio", json!({"correction_ppm": 0}));
    // The station would really be 1.5 kHz higher, so the clock is 10 ppm off.
    app.wait(1.0);
    app.until("it finds no correction", |_| true);
    let mut done = Err(String::new());
    for _ in 0..40 {
        done = app.try_call("radio", json!({"calibrate_hz": STATION + 1455.0}));
        if done.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        app.wait(0.1);
    }
    done.unwrap();
    let found = app.state()["radios"][0]["correction_ppm"].as_f64().unwrap();
    assert!((found.abs() - 10.0).abs() < 2.0, "{found}");
}

#[gpui::test]
fn scans_until_it_finds_the_station(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    app.call(
        "scan",
        json!({"action": "start", "from_mhz": 145.0, "to_mhz": 146.0, "step_khz": 12.5, "mode": "NFM"}),
    );
    for _ in 0..1200 {
        std::thread::sleep(Duration::from_millis(25));
        app.wait(0.05);
        let state = app.call("scan", json!({}));
        if state.to_string().contains("145500000") {
            app.call("scan", json!({"action": "stop"}));
            return;
        }
    }
    panic!("{:#}", app.call("scan", json!({})));
}

#[gpui::test]
fn listens_to_the_past(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    std::thread::sleep(Duration::from_secs(3));
    app.wait(0.5);
    app.call("rewind", json!({"seconds_ago": 2}));
    app.until("it stays in the present", |s| {
        s["radios"][0]["heard_seconds_ago"]
            .as_f64()
            .is_some_and(|t| t >= 1.0)
    });
    app.call("rewind", json!({"seconds_ago": 0}));
    app.until("it stays in the past", |s| {
        s["radios"][0]["heard_seconds_ago"].is_null()
    });
}

/// A mistyped address is corrected in the list, and the radio keeps everything else.
#[gpui::test]
fn the_address_of_a_radio_can_be_changed(cx: &mut TestAppContext) {
    let mut app = connected(cx);
    let right = app.look(|s| s.address(s.current().unwrap().device).to_string());
    let port = right.rsplit(':').next().unwrap().to_string();
    let change =
        |old: &str, new: &str| json!({"action": "change_address", "radio": old, "address": new});

    // In use: it goes to the other address at once.
    app.call("radio", change(&right, "127.0.0.1:1"));
    app.until("it stays at the old address", |s| {
        !s["radios"][0]["status"].as_str().unwrap().contains("MS/s")
    });
    assert_eq!(app.look(|s| s.receivers.len()), 1);
    app.look(|s| s.dialog = Some(crate::station::Dialog::Radios));
    app.wait(0.1);

    // By hand, only the port is wrong.
    app.look(|s| s.begin_change("127.0.0.1:1"));
    app.wait(0.1);
    app.look(|s| {
        assert!(s.changes_radio());
        assert_eq!(s.text(crate::phone::NEW), "127.0.0.1");
        assert_eq!(s.text(crate::phone::PORT), "1");
        s.edit(crate::phone::PORT);
    });
    app.call("input", json!({"action": "key", "text": "backspace"}));
    app.call("input", json!({"action": "type", "text": port}));
    app.call("input", json!({"action": "key", "text": "enter"}));
    app.look(|s| {
        assert!(!s.changes_radio());
        assert_eq!(s.text(crate::phone::NEW), "");
        assert_eq!(s.address(s.current().unwrap().device), right);
    });
    let state = app.until("the station does not come back", |s| {
        receiver(s)["above_noise_db"]
            .as_f64()
            .is_some_and(|db| db > 15.0)
    });
    assert_eq!(receiver(&state)["frequency_hz"], STATION);
    let kept = crate::config::load();
    assert!(kept.radios.iter().any(|r| r.address == right));
    assert!(kept.radios.iter().all(|r| r.address != "127.0.0.1:1"));

    // Not connected, and what is no address or belongs to another radio.
    app.call("radio", json!({"action": "disconnect"}));
    app.call("radio", change(&right, "radio.local"));
    app.look(|s| s.offer_radio("other.local"));
    for wrong in ["other.local:1234", "", "a b", "host:99999", "usb:1"] {
        assert!(
            app.try_call("radio", change("radio.local", wrong)).is_err(),
            "{wrong}"
        );
    }
    assert!(
        app.try_call("radio", change("nowhere.local", "a.local"))
            .is_err()
    );
    app.call("radio", change("radio.local:1234", "radio.local:1235"));
    app.look(|s| {
        assert!(
            s.addresses_before()
                .iter()
                .any(|a| a.0 == "radio.local:1235")
        );
        // Leaving it changes nothing.
        s.begin_change("radio.local:1235");
        s.end_change();
        assert!(
            s.addresses_before()
                .iter()
                .any(|a| a.0 == "radio.local:1235")
        );
    });
}
