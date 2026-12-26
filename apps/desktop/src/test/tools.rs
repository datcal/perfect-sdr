// SPDX-License-Identifier: MPL-2.0

//! Uses the app through its tools and looks whether it did what it was asked to.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{ADIF, Device, Running};
use crate::commands;
use crate::config::Place;
use crate::mcp;
use crate::orbit::SATELLITES;
use crate::records::Ask;
use crate::station::{Mode, Screen};
use crate::tablet::quick_log;

/// Each tool answers without arguments or says what it needs, and refuses an argument that it does not know.
#[gpui::test]
fn every_tool_answers(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let mut taken = Vec::new();
    for tool in commands::tools() {
        if let Err(e) = app.run(tool.name, json!({})) {
            assert!(!e.is_empty(), "{}", tool.name);
        }
        app.wait(0.05);
        let error = app.run(tool.name, json!({"nonsense": 1})).err();
        assert!(
            error.is_some_and(|e| e.contains("no argument")),
            "{}",
            tool.name
        );
        // Values of a wrong kind must end in an answer too.
        for (name, kind, _) in tool.arguments {
            let wrong = match *kind {
                "string" => json!([1]),
                _ => json!("wrong"),
            };
            let result = app.run(tool.name, json!({ *name: wrong }));
            if result.is_ok() {
                taken.push(format!("{} {name}", tool.name));
            }
        }
    }
    // These look for the radio only if there is something to do with it.
    assert_eq!(taken, ["measure radio", "receiver radio", "scan radio"]);
    assert!(app.run("nonsense", json!({})).is_err());
}

#[gpui::test]
fn receivers_do_as_told(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let before = app.state()["receivers"].as_array().unwrap().len();
    app.call(
        "receiver",
        json!({"action": "add", "frequency_hz": 145.5e6, "mode": "NFM", "volume": 40, "squelch": 10, "muted": true}),
    );
    let state = app.state();
    let all = state["receivers"].as_array().unwrap();
    assert_eq!(all.len(), before + 1);
    let new = all.iter().find(|r| r["selected"] == true).unwrap();
    assert_eq!(new["frequency_hz"], 145.5e6);
    assert_eq!(
        (&new["mode"], &new["muted"], &new["volume"]),
        (&json!("NFM"), &json!(true), &json!(40.0))
    );
    app.call("receiver", json!({"mode": "USB", "width_khz": 2.4}));
    assert_eq!(app.state()["receivers"][before]["mode"], "USB");
    for wrong in [
        json!({"receiver": 99}),
        json!({"receiver": 0}),
        json!({"mode": "XYZ"}),
        json!({"volume": 101}),
        json!({"action": "sing"}),
    ] {
        assert!(app.try_call("receiver", wrong.clone()).is_err(), "{wrong}");
    }
    app.call("receiver", json!({"action": "close"}));
    assert_eq!(app.state()["receivers"].as_array().unwrap().len(), before);
}

/// Every switch, option and slider that the state lists can be set, and then says so.
#[gpui::test]
fn everything_in_the_state_can_be_set(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let state = app.state();
    let mut refused = Vec::new();
    for (name, on) in state["switches"].as_object().unwrap() {
        let on = on.as_bool().unwrap();
        for value in [!on, on] {
            match app.try_call("set", json!({"values": {name: value}})) {
                Ok(_) => assert_eq!(app.state()["switches"][name], value, "{name}"),
                Err(e) => refused.push(format!("{name}: {e}")),
            }
        }
    }
    for (name, option) in state["options"].as_object().unwrap() {
        for choice in option["choices"].as_array().unwrap() {
            match app.try_call("set", json!({"values": {name: choice}})) {
                Ok(_) => assert_eq!(&app.state()["options"][name]["value"], choice, "{name}"),
                Err(e) => refused.push(format!("{name}: {e}")),
            }
        }
    }
    for name in state["sliders"].as_object().unwrap().keys() {
        for value in [0.0, 100.0, 30.0] {
            app.call("set", json!({"values": {name: value}}));
            assert_eq!(app.state()["sliders"][name], value, "{name}");
        }
        assert!(
            app.try_call("set", json!({"values": {name: 101}})).is_err(),
            "{name}"
        );
    }
    refused.dedup();
    let known = ["Control through MCP", "Record audio", "Record spectrum"];
    let unknown = |r: &&String| !known.iter().any(|k| r.starts_with(k));
    let unknown: Vec<&String> = refused.iter().filter(unknown).collect();
    assert!(unknown.is_empty(), "{unknown:#?}");
}

#[gpui::test]
fn the_logbook_keeps_contacts(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Callsign": "ta0aaa"}}));
    app.call("logbook", json!({"action": "import", "adif": ADIF}));
    // A second time there is nothing new.
    let again = app.call("logbook", json!({"action": "import", "adif": ADIF}));
    assert_eq!(again["in_logbook"], 2);
    let new = app.call(
        "log_contact",
        json!({"call": "sv0aa", "mode": "CW", "frequency_hz": 14.05e6, "grid": "KM17", "comment": "first"}),
    );
    let id = new["id"].as_str().unwrap().to_string();
    let found = app.call("contacts", json!({"search": "sv0", "fields": true}));
    assert_eq!(
        (&found["found"], &found["in_logbook"]),
        (&json!(1), &json!(3))
    );
    assert_eq!(found["contacts"][0]["fields"]["CALL"], "SV0AA");
    app.call("contact", json!({"id": id, "comment": "second"}));
    let found = app.call("contacts", json!({"id": id, "fields": true}));
    assert_eq!(found["contacts"][0]["fields"]["COMMENT"], "second");
    let dates = app.call(
        "contacts",
        json!({"from": "2026-12-20", "to": "2026-12-20"}),
    );
    assert_eq!(dates["found"], 1);

    let card = app.call("contact", json!({"id": id, "action": "save_card"}));
    let picture = std::fs::read(card["file"].as_str().unwrap()).unwrap();
    assert!(picture.starts_with(b"\x89PNG"));
    let file = app.call("logbook", json!({"action": "export"}))["file"].clone();
    let text = std::fs::read_to_string(file.as_str().unwrap()).unwrap();
    assert!(text.contains("TA0ABC") && text.contains("SV0AA"));
    assert!(
        file.as_str()
            .unwrap()
            .starts_with(app.home.to_str().unwrap())
    );

    app.call("contact", json!({"id": id, "action": "delete"}));
    assert_eq!(app.call("contacts", json!({}))["found"], 2);
    assert!(app.try_call("contact", json!({"id": id})).is_err());
    assert!(app.try_call("log_contact", json!({"call": " "})).is_err());
}

#[gpui::test]
fn memories_can_be_changed_and_tuned(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let new = app.call(
        "memory",
        json!({"action": "add", "name": "Relay", "frequency_hz": 145.6e6, "mode": "NFM", "group": "Repeaters"}),
    );
    let id = new["id"].clone();
    app.call(
        "memory",
        json!({"action": "set", "id": id, "name": "Repeater"}),
    );
    let state = app.state();
    let kept = state["memories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id);
    assert_eq!(kept.unwrap()["name"], "Repeater");
    app.call("memory", json!({"action": "tune", "id": id}));
    let state = app.state();
    let mut receivers = state["receivers"].as_array().unwrap().iter();
    assert_eq!(
        receivers.find(|r| r["selected"] == true).unwrap()["frequency_hz"],
        145.6e6
    );
    app.call("memory", json!({"action": "delete", "id": id}));
    assert!(
        app.try_call("memory", json!({"action": "tune", "id": id}))
            .is_err()
    );
}

#[gpui::test]
fn recordings_can_be_planned(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let plan = json!({"action": "add", "date": "2090-01-02", "time": "10:00", "minutes": 5, "frequency_hz": 145.5e6,
        "mode": "NFM", "repeat": "Weekly"});
    app.call("schedule", plan.clone());
    assert!(app.try_call("schedule", plan).is_err(), "the same twice");
    let plans = app.call("schedule", json!({}));
    assert_eq!(plans["schedule"].as_array().unwrap().len(), 1, "{plans}");
    for wrong in [
        json!({"action": "add"}),
        json!({"action": "add", "date": "2090-02-30", "time": "10:00"}),
        json!({"action": "add", "date": "2090-02-01", "time": "10:00", "minutes": 0}),
        json!({"action": "delete", "number": 7}),
    ] {
        assert!(app.try_call("schedule", wrong.clone()).is_err(), "{wrong}");
    }
    app.call("schedule", json!({"action": "delete", "number": 0}));
    let plans = app.call("schedule", json!({}));
    assert_eq!(plans["schedule"].as_array().unwrap().len(), 0);
}

/// Closing the app and opening it again must not lose anything.
#[gpui::test]
fn a_restart_keeps_everything(cx: &mut TestAppContext) {
    let mut first = TestAppContext::single();
    let mut app = Running::start(&mut first, Device::Computer);
    app.call(
        "set",
        json!({"values": {"Callsign": "TA0AAA", "Grid locator": "KN41", "3D view": true, "Colors": "Plasma",
            "Main volume": 35, "Theme": "Night station", "Step, kHz": 25}}),
    );
    app.call("log_contact", json!({"call": "DL0ABC"}));
    app.call(
        "memory",
        json!({"action": "add", "name": "Kept", "frequency_hz": 7.1e6, "mode": "LSB"}),
    );
    app.call("show", json!({"save_layout": "Mine"}));
    app.call(
        "schedule",
        json!({"action": "add", "date": "2090-01-02", "time": "10:00"}),
    );
    let (mut old, home) = (app.state(), app.home.clone());
    // At once, before what was changed is saved by itself.
    first.quit();
    let mut again = Running::open(cx, Device::Computer, home);
    let mut new = again.state();
    for state in [&mut old, &mut new] {
        // Only the form for the selected memory.
        state["texts"]
            .as_object_mut()
            .unwrap()
            .remove("Memory name");
    }
    for part in [
        "memories",
        "latest_contacts",
        "schedule",
        "saved_layouts",
        "switches",
        "sliders",
        "texts",
    ] {
        assert!(!old[part].is_null(), "{part}");
        assert_eq!(old[part], new[part], "{part}");
    }
    for name in ["Colors", "Theme"] {
        assert_eq!(old["options"][name], new["options"][name], "{name}");
    }
    assert_eq!(new["texts"]["Callsign"], "TA0AAA");
    assert_eq!(new["latest_contacts"].as_array().unwrap().len(), 1);
}

#[gpui::test]
fn parts_get_windows_of_their_own(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let all = app.look(|s| s.modules());
    assert!(all.len() > 8);
    for module in &all {
        app.call("window", json!({"window": module.key(), "action": "out"}));
        app.wait(0.2);
        assert!(app.look(|s| s.config.windows.contains_key(&module.key())));
        let drag = json!({"window": module.key(), "action": "drag", "x": 60, "y": 90, "to_x": 90, "to_y": 110});
        app.call("input", drag);
    }
    assert_eq!(app.cx.windows().len(), all.len() + 1);
    let place = |p: &Place| (p.width, p.height);
    assert!(app.look(|s| s.config.windows.values().all(|p| place(p).0 >= 240.0)));
    for module in all {
        app.call("window", json!({"window": module.key(), "action": "back"}));
        app.wait(0.1);
    }
    assert_eq!(app.cx.windows().len(), 1);
}

#[gpui::test]
fn keys_and_mouse_work_through_the_tool(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let search = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    app.call("input", json!({"action": "key", "text": search}));
    assert!(app.look(|s| s.search.is_open()));
    app.call("input", json!({"action": "type", "text": "waterfall"}));
    app.call("input", json!({"action": "key", "text": "escape"}));
    app.call("input", json!({"action": "key", "text": "escape"}));
    assert!(!app.look(|s| s.search.is_open()));
    for action in ["click", "double_click", "right_click", "move"] {
        app.call("input", json!({"action": action, "x": 500, "y": 400}));
    }
    app.call(
        "input",
        json!({"action": "scroll", "x": 500, "y": 400, "steps": -3}),
    );
    for wrong in [
        json!({"action": "click", "x": 5000, "y": 1}),
        json!({"action": "click", "x": 5}),
        json!({"action": "jump"}),
    ] {
        assert!(app.try_call("input", wrong.clone()).is_err(), "{wrong}");
    }
}

/// Plays the recording that the app makes itself: real samples go through the real receiver.
#[gpui::test]
fn plays_and_records_a_band(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("recordings", json!({"action": "sample"}));
    let playing = |s: &Value| {
        if s["playing"].is_null() {
            return false;
        }
        let mut all = s["receivers"].as_array().unwrap().iter();
        all.any(|r| {
            r["selected"] == true && r["above_noise_db"].as_f64().is_some_and(|db| db > 6.0)
        })
    };
    let state = app.until("nothing is received", playing);
    assert!(!state["playing"].is_null());
    let signals = app.call("signals", json!({"count": 3}));
    assert!(
        !signals["signals"].as_array().unwrap().is_empty(),
        "{signals}"
    );
    app.call("recordings", json!({"action": "pause"}));
    app.call("recordings", json!({"action": "close"}));
    assert!(app.call("state", json!({}))["playing"].is_null());
}

/// The server answers programs on this computer, but no web page.
#[test]
fn the_server_lets_no_web_page_in() {
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let (requests, mut asked) = mcp::requests();
    let server = mcp::Server::start(port, requests).unwrap();
    let answering = std::thread::spawn(move || {
        let request = asked.blocking_recv().unwrap();
        assert_eq!(request.tool, "state");
        let _ = request
            .reply
            .send(Ok(commands::Outcome::Done(json!({"fine": true}))));
    });
    let post = |headers: &[(&str, &str)], body: Value| {
        let mut request = crate::orbit_data::agent()
            .post(format!("http://127.0.0.1:{port}/"))
            .config()
            .http_status_as_error(false)
            .build()
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut answer = request.send(body.to_string()).unwrap();
        (
            answer.status().as_u16(),
            answer.body_mut().read_to_string().unwrap(),
        )
    };
    let ask = |method: &str, params: Value| json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let list = ask("tools/list", json!({}));
    let (status, text) = post(&[], list.clone());
    assert_eq!(status, 200, "{text}");
    for tool in commands::tools() {
        assert!(
            text.contains(&format!("\"{}\"", tool.name)),
            "{}",
            tool.name
        );
    }
    let (_, text) = post(
        &[],
        ask("tools/call", json!({"name": "state", "arguments": {}})),
    );
    assert!(text.contains("fine"), "{text}");
    answering.join().unwrap();
    for header in [("Origin", "https://example.com"), ("Host", "example.com")] {
        let (status, text) = post(&[header], list.clone());
        assert!((400..500).contains(&status), "{header:?}: {status} {text}");
    }
    drop(server);
}

#[gpui::test]
fn satellites_rise_and_the_way_back_from_qo_100_works(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.0);
    let state = app.state();
    let passes = state["passes"].as_array().unwrap();
    assert!(passes.iter().any(|p| p["satellite"] == "ISS"), "{passes:?}");
    let pass = passes[0]["pass"].clone();
    app.call("satellite", json!({"pass": pass, "record": true}));
    assert!(app.try_call("satellite", json!({"pass": 100_000})).is_err());
    assert!(
        app.try_call("satellite", json!({"satellite": "Moon"}))
            .is_err()
    );

    app.call(
        "receiver",
        json!({"screen": "Satellites", "frequency_hz": 145.5e6, "mode": "NFM"}),
    );
    let receiver = |app: &mut Running| {
        let state = app.state();
        let mut all = state["receivers"].as_array().unwrap().iter();
        let used = |r: &&Value| {
            r["screens"]
                .as_array()
                .unwrap()
                .contains(&json!("Satellites"))
        };
        let rx = all.find(used).unwrap();
        (
            rx["frequency_hz"].clone(),
            rx["mode"].clone(),
            rx["width_khz"].clone(),
        )
    };
    let before = receiver(&mut app);
    app.call("satellite", json!({"satellite": "QO-100"}));
    for part in ["CW", "SSB low", "Digital"] {
        app.call("satellite", json!({"go": part}));
        assert_ne!(receiver(&mut app), before, "{part}");
    }
    app.call("satellite", json!({"go": "Back"}));
    assert_eq!(receiver(&mut app), before);

    // Leaving the page of a signal does the same, also after several of them.
    for signals in [&["SSTV", "Repeater"][..], &["Transponder"]] {
        let satellite = if signals.len() > 1 { "ISS" } else { "QO-100" };
        app.call("satellite", json!({"satellite": satellite}));
        for signal in signals {
            app.call("satellite", json!({"listen": signal}));
            assert_ne!(receiver(&mut app), before, "{signal}");
        }
        app.call("satellite", json!({"listen": "none"}));
        assert_eq!(receiver(&mut app), before, "{satellite}");
        assert_eq!(app.look(|s| SATELLITES[s.tracked].name), satellite);
    }

    // The picture of the transponder is kept in the middle, which must not open its page again.
    app.call(
        "satellite",
        json!({"satellite": "QO-100", "listen": "Transponder"}),
    );
    app.wait(1.0);
    app.look(|s| s.tablet.stop_listening());
    app.wait(3.0);
    assert!(app.look(|s| s.signal_shown().is_none()));
    app.look(|s| s.tune_back());

    // Another satellite, too, but not once it was tuned somewhere else by hand.
    app.call("satellite", json!({"satellite": "ISS", "listen": "SSTV"}));
    app.call("satellite", json!({"satellite": "RS-44"}));
    assert_eq!(receiver(&mut app), before);
    app.call("satellite", json!({"listen": "Transponder"}));
    app.call(
        "receiver",
        json!({"screen": "Satellites", "frequency_hz": 145.2e6}),
    );
    app.call("satellite", json!({"listen": "none"}));
    assert_eq!(receiver(&mut app).0, 145.2e6);
}

/// The radio of the Satellites screen is chosen by its name, and the open page of a signal goes along.
#[gpui::test]
fn a_screen_works_with_the_radio_that_is_clicked(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.show(Screen::Satellites);
        let first = s.receiver().unwrap().device;
        let other = s.radios.iter().find(|r| r.device != first).unwrap().device;
        let heard = s.selected_on(Screen::Receive);
        let iss = SATELLITES.iter().position(|s| s.name == "ISS").unwrap();
        s.track(iss);

        s.use_radio(other);
        assert_eq!(s.receiver().unwrap().device, other);
        assert_eq!(s.selected_on(Screen::Receive), heard);
        s.show(Screen::Receive);
        s.show(Screen::Satellites);
        assert_eq!(s.receiver().unwrap().device, other);

        let before = s.receiver().unwrap().frequency;
        s.listen_to_channel(&SATELLITES[iss].channels[0]);
        let signal = s.receiver().unwrap().frequency;
        assert_ne!(signal, before);
        s.use_radio(first);
        assert!(s.signal_shown().is_some());
        let rx = s.receiver().unwrap();
        assert_eq!((rx.device, rx.frequency), (first, signal));
        let left = s.receivers.iter().find(|r| r.device == other).unwrap();
        assert_eq!(left.frequency, before);

        // One without a receiver gets one.
        while let Some(i) = s.receivers.iter().position(|r| r.device == other) {
            s.close_receiver(i);
        }
        s.use_radio(other);
        let rx = s.receiver().unwrap();
        assert_eq!((rx.device, rx.frequency), (other, signal));
    });
}

#[gpui::test]
fn propagation_is_explained(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "KN41"}}));
    app.wait(1.0);
    let state = app.call("propagation", json!({}));
    let bands = state["bands"].as_array().unwrap();
    let band = bands.iter().find(|b| b["band"] == "20 m").unwrap();
    assert!(band["reports"].as_u64().unwrap() >= 490, "{state}");
    assert_ne!(band["condition"], "Closed");
    assert_eq!(state["solar_flux"], 88.0);
    assert!(state["kp"].is_number(), "{state}");
    app.call("propagation", json!({"listen": "20 m"}));
}

/// The forms work with the keyboard alone, and something is only deleted after a yes.
#[gpui::test]
fn a_contact_is_typed_and_deleted_by_hand(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"screen": "Logbook"}));
    app.look(|s| s.edit("Call"));
    app.call("input", json!({"action": "type", "text": "dl0abd"}));
    app.call("input", json!({"action": "key", "text": "backspace"}));
    app.call("input", json!({"action": "type", "text": "c"}));
    app.call("input", json!({"action": "key", "text": "enter"}));
    let found = app.call("contacts", json!({}));
    assert_eq!(found["contacts"][0]["call"], "DL0ABC", "{found}");
    let id = found["contacts"][0]["id"].as_str().unwrap().to_string();
    app.look(|s| s.ask(Ask::DeleteContact(id)));
    assert_eq!(app.state()["window"], "question");
    app.call("input", json!({"action": "key", "text": "escape"}));
    assert_eq!(app.call("contacts", json!({}))["found"], 1);
}

#[gpui::test]
fn a_layout_comes_back(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.call("window", json!({"window": "radio 4", "action": "out"}));
    app.call("show", json!({"layout": "grid", "save_layout": "Mine"}));
    let saved = app.call("state", json!({}));
    app.call("window", json!({"window": "radio 4", "action": "back"}));
    app.call("show", json!({"layout": "stacked"}));
    app.call("show", json!({"layout": "mine"}));
    let back = app.call("state", json!({}));
    for part in ["layout", "own_windows"] {
        assert_eq!(saved[part], back[part], "{part}");
    }
    assert_eq!(back["own_windows"], json!(["radio 4"]));
    app.call("show", json!({"delete_layout": "Mine"}));
    assert_eq!(app.call("state", json!({}))["saved_layouts"], json!([]));
}

/// What an open window shows has to be kept up to date, which needs to know that it is open.
#[gpui::test]
fn knows_which_window_is_open(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad] {
        let mut app = Running::start(cx, device);
        for window in ["radios", "settings", "recordings", "schedule"] {
            app.call("show", json!({"page": "Display", "window": window}));
            assert_eq!(app.state()["window"], window, "{device:?}");
        }
        app.call("show", json!({"window": "none"}));
        assert_eq!(app.state()["window"], Value::Null, "{device:?}");
    }
}

/// A click on the map in the settings fills in the grid locator, and the wheel only makes the map larger.
#[gpui::test]
fn finds_the_grid_locator_on_the_map(cx: &mut TestAppContext) {
    use crate::station::Place;

    let mut app = Running::start(cx, Device::Computer);
    app.call("set", json!({"values": {"Grid locator": "JO40"}}));
    app.call("show", json!({"window": "settings", "page": "Station"}));
    let map = app.look(|s| s.places.borrow()[&Place::Globe]);
    let middle = (f32::from(map.center().x), f32::from(map.center().y));
    let click = |dx: f32| json!({"action": "click", "x": middle.0 + dx, "y": middle.1});
    let grid = |app: &mut Running| app.look(|s| s.text("Grid locator").to_string());
    // The middle of the old square, which is a corner of small ones, and so many pixels to the east.
    app.call("input", click(2.0));
    let first = grid(&mut app);
    assert!(first.starts_with("JO40M"), "{first}");
    app.call("input", click(200.0));
    let far = grid(&mut app);
    assert!(!far.starts_with("JO40") && far.len() == 6, "{far}");

    // The larger the map, the shorter the way of the same pixels.
    app.call("set", json!({"values": {"Grid locator": "JO40"}}));
    app.look(|s| s.center_globe());
    let wheel = json!({"action": "scroll", "x": middle.0, "y": middle.1, "steps": 40});
    app.call("input", wheel);
    let after = app.look(|s| s.places.borrow()[&Place::Globe]);
    assert_eq!(after, map, "the page moved");
    // While the page is being moved, the map under the mouse stays as it is, and the page goes on.
    let before = app.look(|s| s.globe_scale());
    app.look(|s| s.tablet.page_moved = Some(std::time::Instant::now()));
    app.call(
        "input",
        json!({"action": "scroll", "x": middle.0, "y": middle.1, "steps": -1}),
    );
    assert_eq!(app.look(|s| s.globe_scale()), before);
    app.look(|s| s.tablet.page_moved = None);
    app.call("show", json!({"window": "settings", "page": "Station"}));
    app.call("input", click(200.0));
    let near = grid(&mut app);
    assert!(near.starts_with("JO40"), "{near}");
}

/// An address that was found fills in the grid locator, and what was typed goes nowhere else.
#[gpui::test]
fn takes_the_grid_locator_of_an_address(cx: &mut TestAppContext) {
    use crate::address::{FIND, Found};

    let mut app = Running::start(cx, Device::Computer);
    app.call("show", json!({"window": "settings", "page": "Station"}));
    app.look(|s| {
        s.texts.insert(FIND, "Zeil 1, Frankfurt".into());
        s.finder.found = vec![Found {
            name: "Zeil 1".into(),
            about: "Frankfurt, Germany".into(),
            place: crate::atlas::spot(50.1109, 8.6821),
        }];
    });
    assert!(!app.call("state", json!({})).to_string().contains("Zeil"));
    app.look(|s| s.choose_address(0));
    app.look(|s| {
        assert_eq!(s.text("Grid locator"), "JO40IC");
        assert_eq!(s.text(FIND), "");
        assert!(s.finder.found.is_empty() && s.finder.chosen.is_some());
    });
    // The way back leads to the street, without an address to the town.
    let scale = |app: &mut Running| app.look(|s| s.globe_scale().unwrap().1);
    let street = scale(&mut app);
    app.look(|s| s.center_globe());
    assert!(scale(&mut app) < street);
    app.look(|s| s.show_my_place());
    assert_eq!(scale(&mut app), street);
    app.look(|s| {
        s.finder.chosen = None;
        s.show_my_place();
    });
    assert_eq!(scale(&mut app), crate::streets::scale_of(12));
}

/// Typing while talking: the line needs no mouse, and the frequency of the other radio stays.
#[gpui::test]
fn contacts_are_typed_one_after_another(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "Logbook"}));
        if device == Device::Ipad {
            app.look(|s| s.edit(quick_log::LINE));
        }
        let line = |app: &mut Running, text: &str| {
            app.call("input", json!({"action": "type", "text": text}));
            app.call("input", json!({"action": "key", "text": "enter"}));
        };
        let newest = |app: &mut Running| {
            app.call("contacts", json!({"fields": true}))["contacts"][0]["fields"].clone()
        };
        line(&mut app, "145,500 fm");
        assert_eq!(app.call("contacts", json!({}))["found"], 0);
        line(&mut app, "q1abc 57 59 Maria JO40 loud and clear");
        let first = newest(&mut app);
        for (field, text) in [
            ("CALL", "Q1ABC"),
            ("FREQ", "145.5"),
            ("BAND", "2m"),
            ("MODE", "FM"),
            ("RST_SENT", "57"),
            ("RST_RCVD", "59"),
            ("NAME", "Maria"),
            ("GRIDSQUARE", "JO40"),
            ("COMMENT", "loud and clear"),
        ] {
            assert_eq!(first[field], text, "{field}: {first}");
        }
        // The next one at once, also several. It is the selected one, although its place is not known.
        line(&mut app, "q8new");
        app.wait(0.2);
        assert_eq!(app.look(|s| s.contacts[s.contact].call.clone()), "Q8NEW");
        line(&mut app, "q2xyz, q3def");
        assert_eq!(app.call("contacts", json!({}))["found"], 4);
        // A slip is corrected, the contact stays the same one.
        app.call("input", json!({"action": "key", "text": "up"}));
        assert_eq!(
            app.look(|s| s.text(quick_log::LINE).to_string()),
            "Q2XYZ, Q3DEF"
        );
        app.call("input", json!({"action": "key", "text": "backspace"}));
        line(&mut app, "g 55");
        let found = app.call("contacts", json!({"search": "Q3DEG"}));
        assert_eq!(
            (&found["found"], &found["in_logbook"]),
            (&json!(1), &json!(4))
        );
        assert_eq!(found["contacts"][0]["sent"], "55");
        // The other radio, where another mode is usual, and the name from before.
        line(&mut app, "7.11 q1abc portable");
        let last = app.call("contacts", json!({"search": "portable", "fields": true}));
        let last = &last["contacts"][0]["fields"];
        assert_eq!(
            (&last["BAND"], &last["SUBMODE"]),
            (&json!("40m"), &json!("LSB"))
        );
        assert_eq!(
            (&last["NAME"], &last["COMMENT"]),
            (&json!("Maria"), &json!("portable"))
        );
        // The start of a callsign is enough.
        app.call("input", json!({"action": "type", "text": "2x"}));
        app.call("input", json!({"action": "key", "text": "tab"}));
        assert_eq!(app.look(|s| s.text(quick_log::LINE).to_string()), "Q2XYZ ");
        app.call("input", json!({"action": "key", "text": "escape"}));
        // What is no callsign stays in the line.
        line(&mut app, "hello");
        assert_eq!(app.look(|s| s.text(quick_log::LINE).to_string()), "HELLO");
        assert_eq!(app.call("contacts", json!({}))["found"], 5);
        assert_eq!(app.look(|s| s.text(quick_log::MHZ).to_string()), "7.110");
        app.call("input", json!({"action": "key", "text": "escape"}));
        // Frequencies used before, without broadcasts and without the one that the receiver has its own button for.
        let here = app.look(|s| s.receiver().map(|rx| s.on_air(rx)).unwrap());
        for hz in [here, 99.7e6] {
            app.call(
                "log_contact",
                json!({"call": "Q9XYZ", "frequency_hz": hz, "mode": "FM"}),
            );
        }
        let mut recent = app.look(|s| s.recent_places());
        recent.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(
            recent,
            [(7.11e6, "LSB".to_string()), (145.5e6, "FM".to_string())]
        );
        // The large frequency: another one brings the usual mode, Escape brings the one before back.
        app.look(|s| s.type_frequency());
        app.call("input", json!({"action": "type", "text": "145,5"}));
        let place = |app: &mut Running| {
            app.look(|s| [quick_log::MHZ, quick_log::MODE].map(|t| s.text(t).to_string()))
        };
        assert_eq!(place(&mut app), ["145.500", "FM"]);
        app.call("input", json!({"action": "key", "text": "escape"}));
        assert_eq!(place(&mut app), ["7.110", "LSB"]);
        app.look(|s| s.type_frequency());
        app.call("input", json!({"action": "type", "text": "7120"}));
        app.call("input", json!({"action": "key", "text": "enter"}));
        assert_eq!(place(&mut app), ["7.120", "LSB"]);
        assert_eq!(app.look(|s| s.editing), Some(quick_log::LINE));
        // What was typed goes along into the form with all fields.
        app.look(|s| s.edit(quick_log::LINE));
        app.call("input", json!({"action": "type", "text": "q7all 55 Jo"}));
        app.look(|s| s.quick_to_form());
        app.call("input", json!({"action": "key", "text": "enter"}));
        let last = app.call("contacts", json!({"search": "Q7ALL", "fields": true}));
        let last = &last["contacts"][0]["fields"];
        assert_eq!(
            (&last["NAME"], &last["RST_SENT"]),
            (&json!("Jo"), &json!("55"))
        );
        assert_eq!(
            (&last["FREQ"], &last["SUBMODE"]),
            (&json!("7.12"), &json!("LSB"))
        );
        app.wait(0.2);
    }
}

/// Hear, answer and write down on one screen: the parts beside the waterfall open and close.
#[gpui::test]
fn a_contact_is_made_beside_the_waterfall(cx: &mut TestAppContext) {
    use crate::tablet::beside::{LOG, SEND};
    use crate::transmit::{OTHER, REPEATER, SEND_MHZ, SHIFT, WAY};

    for device in [Device::Computer, Device::Ipad] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"screen": "Receive"}));
        app.look(|s| assert!(s.can_send_here() && s.is_on(LOG)));
        app.look(|s| s.jump_with(145.6e6, Mode::Nfm));
        let hz = app.look(|s| s.receiver().unwrap().frequency);
        // The key for the log stays on the screen, and Enter saves on the frequency that is heard.
        app.look(|s| {
            s.toggle(LOG);
            s.start_contact();
            assert_eq!(
                (s.screen, s.editing),
                (Screen::Receive, Some(quick_log::LINE))
            );
            assert!(s.is_on(LOG));
        });
        app.call(
            "input",
            json!({"action": "type", "text": "q1abc 57 59 Maria"}),
        );
        app.call("input", json!({"action": "key", "text": "enter"}));
        let found = app.call("contacts", json!({"fields": true}));
        let first = &found["contacts"][0]["fields"];
        assert_eq!(
            (&first["CALL"], &first["MODE"]),
            (&json!("Q1ABC"), &json!("FM"))
        );
        let mhz: f64 = first["FREQ"].as_str().unwrap().parse().unwrap();
        assert!((mhz * 1e6 - hz).abs() < 1.0);
        // Where one sends.
        let sends = |app: &mut Running| app.look(|s| s.sending_place().hz);
        assert_eq!(sends(&mut app), hz);
        app.call("set", json!({"values": {WAY: REPEATER}}));
        assert!((sends(&mut app) - hz + 0.6e6).abs() < 1.0);
        app.call("set", json!({"values": {SHIFT: "-1,6"}}));
        assert!((sends(&mut app) - hz + 1.6e6).abs() < 1.0);
        app.call("set", json!({"values": {WAY: OTHER, SEND_MHZ: "146.5"}}));
        assert_eq!(sends(&mut app), 146.5e6);
        // The old name of the screen leads to its part.
        app.look(|s| s.toggle(SEND));
        app.call("show", json!({"screen": "Logbook"}));
        app.call("show", json!({"screen": "Transmit"}));
        app.look(|s| {
            assert_eq!(s.screen, Screen::Receive);
            assert!(s.can_send_here());
        });
        // A program must not switch the microphone on, with the keys either.
        app.look(|s| s.edit(quick_log::LINE));
        let key = if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "ctrl-enter"
        };
        app.call("input", json!({"action": "key", "text": key}));
        app.look(|s| assert!(!s.is_testing()));
    }
}
