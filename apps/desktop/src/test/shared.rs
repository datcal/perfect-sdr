// SPDX-License-Identifier: MPL-2.0

//! The app with radios that others share, played by a SpyServer in the test.

use std::time::{Duration, Instant};

use gpui::{Modifiers, TestAppContext, point, px};
use serde_json::json;

use super::{Device, Running};
use crate::shared::{FIND, LIST};
use crate::station::Station;

#[path = "../../../../crates/engine/tests/spy/mod.rs"]
mod spy;

/// The list with this server in it.
fn list(address: &str, tuned_to: f64) -> String {
    let (host, port) = address
        .strip_prefix("sdr://")
        .unwrap()
        .split_once(':')
        .unwrap();
    json!({"servers": [{
        "streamingHost": host, "streamingPort": port.parse::<u16>().unwrap(), "online": true,
        "generalDescription": "Whistler", "deviceType": "RTL-SDR", "minimumFrequency": 24e6,
        "maximumFrequency": 1.7e9, "currentCenterFrequency": tuned_to, "currentClientCount": 0, "maxClients": 2,
    }]})
    .to_string()
}

#[gpui::test]
fn finds_and_hears_a_public_radio(cx: &mut TestAppContext) {
    let server = spy::Server {
        station: 145.5e6,
        rate: 2_400_000,
        range: (24_000_000, 1_700_000_000),
        fixed: None,
    };
    let (address, _) = server.start();
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| s.directory.fill(&list(&address, 145.5e6)));
    let found = app.call("public_radios", json!({"find": "whistler 145.5"}));
    assert_eq!(found["found"], 1, "{found}");
    assert_eq!(found["radios"][0]["address"], address.as_str());
    let none = app.call("public_radios", json!({"find": "7.1"}));
    assert_eq!(none["found"], 0, "{none}");

    app.call("radio", json!({"action": "connect", "radio": address}));
    // It begins where the radio is tuned to.
    app.until("the public radio is not heard", |s| {
        let all = s["receivers"].as_array().unwrap();
        all.iter().any(|r| {
            r["selected"] == true
                && r["frequency_hz"] == 145.5e6
                && r["mode"] == "NFM"
                && r["above_noise_db"].as_f64().is_some_and(|db| db > 15.0)
        })
    });
}

#[gpui::test]
fn stays_where_the_owner_allows(cx: &mut TestAppContext) {
    let server = spy::Server {
        station: 103.9e6,
        rate: 2_400_000,
        range: (102_700_000, 105_100_000),
        fixed: Some(103_900_000),
    };
    let (address, asked) = server.start();
    let mut app = Running::start(cx, Device::Computer);
    app.call("radio", json!({"action": "connect", "radio": address}));
    app.until("the receiver is outside of the band", |s| {
        let all = s["receivers"].as_array().unwrap();
        all.iter().any(|r| {
            r["selected"] == true
                && r["frequency_hz"]
                    .as_f64()
                    .is_some_and(|f| (102.7e6..=105.1e6).contains(&f))
        })
    });
    let error = app.try_call("receiver", json!({"frequency_hz": 98e6}));
    let error = error.unwrap_err();
    assert!(error.contains("102.700 to 105.100"), "{error}");
    let error = app.try_call("radio", json!({"gain": 30}));
    assert!(error.unwrap_err().contains("owner"));
    // Setting 2 is the gain, which belongs to the owner.
    assert!(
        asked
            .lock()
            .unwrap()
            .iter()
            .all(|(setting, _)| *setting != 2)
    );
}

#[gpui::test]
fn a_web_page_is_no_radio(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let page = json!({"action": "connect", "radio": "http://radio.example:8901/"});
    let error = app.try_call("radio", page).unwrap_err();
    assert!(error.contains("web page"), "{error}");
}

/// The list opens on every device, follows what is typed, and its buttons connect.
#[gpui::test]
fn the_list_is_on_every_device(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let server = spy::Server {
            station: 145.5e6,
            rate: 2_400_000,
            range: (24_000_000, 1_700_000_000),
            fixed: None,
        };
        let (address, asked) = server.start();
        let mut app = Running::start(cx, device);
        app.look(|s| {
            s.directory.fill(LIST);
            s.show_shared();
        });
        app.wait(0.2);
        assert_eq!(app.look(|s| s.directory_words()), "3 radios", "{device:?}");
        app.look(|s| s.texts.insert(FIND, "discone".into()));
        app.wait(0.2);
        assert_eq!(app.look(|s| s.directory_words()), "1 radio", "{device:?}");

        app.look(|s| {
            s.texts.insert(FIND, String::new());
            s.directory.fill(&list(&address, 145.5e6));
        });
        // Whatever else is pressed closes the list or changes nothing.
        let size = device.size();
        let (width, height) = (
            f32::from(size.width) as usize,
            f32::from(size.height) as usize,
        );
        let places = (15..height).step_by(25);
        let mut places = places.flat_map(|y| {
            (15..width)
                .rev()
                .step_by(40)
                .map(move |x| (x as f32, y as f32))
        });
        let pressed = places.any(|(x, y)| {
            app.look(Station::show_shared);
            app.wait(0.025);
            app.cx
                .simulate_click(point(px(x), px(y)), Modifiers::default());
            app.look(|s| s.radios.iter().any(|r| s.address(r.device) == address))
        });
        assert!(pressed, "{device:?}: no button connects");
        let limit = Instant::now() + Duration::from_secs(20);
        while asked.lock().unwrap().is_empty() {
            assert!(Instant::now() < limit, "{device:?}: it does not connect");
            std::thread::sleep(Duration::from_millis(20));
            app.wait(0.05);
        }
    }
}
