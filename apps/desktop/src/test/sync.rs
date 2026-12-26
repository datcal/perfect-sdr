// SPDX-License-Identifier: MPL-2.0

//! Two devices of one person with a folder that both can reach.

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running, folder};

#[gpui::test]
fn two_devices_become_alike(cx: &mut TestAppContext) {
    let shared = folder("shared");
    let _ = std::fs::remove_dir_all(&shared);
    std::fs::create_dir_all(&shared).unwrap();
    let mut desk = Running::start(cx, Device::Computer);
    // With a clock of its own, so that one of them stands still while the other is used.
    let mut second = TestAppContext::single();
    let mut pad = Running::start(&mut second, Device::Ipad);
    desk.call(
        "set",
        json!({"values": {"Callsign": "TA0AAA", "Grid locator": "KN41"}}),
    );
    desk.call("log_contact", json!({"call": "DL0ABC"}));
    pad.call("log_contact", json!({"call": "SV0AA"}));
    pad.call(
        "memory",
        json!({"action": "add", "name": "From the iPad", "frequency_hz": 7.1e6, "mode": "LSB"}),
    );
    for app in [&mut desk, &mut pad] {
        app.wait(3.0);
        app.call(
            "set",
            json!({"values": {"Sync folder": shared, "Keep data in": "A folder"}}),
        );
    }
    for app in [&mut desk, &mut pad] {
        app.wait(3.0);
        app.call("sync", json!({"action": "now"}));
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    for app in [&mut desk, &mut pad] {
        app.until("the other contact is missing", |s| {
            s["contacts_in_logbook"] == 2
        });
        app.until("the memory is missing", |s| {
            s["memories"].to_string().contains("From the iPad")
        });
        app.until("the callsign is missing", |s| {
            s["texts"]["Callsign"] == "TA0AAA"
        });
    }

    // What one deletes is gone on the other, and does not come back.
    let found = pad.call("contacts", json!({"search": "DL0ABC"}));
    pad.call(
        "contact",
        json!({"id": found["contacts"][0]["id"], "action": "delete"}),
    );
    pad.call("sync", json!({"action": "now"}));
    desk.until("the contact is still there", |s| {
        s["contacts_in_logbook"] == 1
    });
    desk.call("sync", json!({"action": "now"}));
    pad.until("the contact came back", |s| s["contacts_in_logbook"] == 1);
    drop((desk, pad));
    second.quit();
    let _ = std::fs::remove_dir_all(shared);
}
