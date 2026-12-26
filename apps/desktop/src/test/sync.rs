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

/// Waits until this device has these own designs of QSL cards.
fn until_designs(app: &mut Running, wanted: &[&str]) {
    for _ in 0..60 {
        app.call("sync", json!({"action": "now"}));
        std::thread::sleep(std::time::Duration::from_millis(50));
        app.wait(2.0);
        if designs(app) == wanted {
            return;
        }
    }
    panic!("{:?} instead of {wanted:?}", designs(app));
}

fn designs(app: &mut Running) -> Vec<String> {
    let list = app.call("card_design", json!({}));
    let names = list["designs"].as_array().unwrap().iter().skip(5);
    names.map(|d| d["name"].as_str().unwrap().into()).collect()
}

fn design(app: &mut Running, name: &str) -> String {
    let get = json!({"action": "get", "name": name});
    app.call("card_design", get)["design"]
        .as_str()
        .unwrap()
        .into()
}

#[gpui::test]
fn card_designs_are_on_every_device(cx: &mut TestAppContext) {
    let shared = folder("shared-cards");
    let _ = std::fs::remove_dir_all(&shared);
    std::fs::create_dir_all(&shared).unwrap();
    let mut desk = Running::start(cx, Device::Computer);
    let mut second = TestAppContext::single();
    let mut phone = Running::start(&mut second, Device::Iphone);
    let photo = desk.home.join("me.png");
    let image = image::RgbImage::from_pixel(30, 20, image::Rgb([200, 0, 0]));
    image.save(&photo).unwrap();
    let first = design(&mut desk, "Photo")
        .replace("name = \"Photo\"", "name = \"Mine\"")
        .replace("\"example\"", &format!("{:?}", photo.to_str().unwrap()));
    let save = |text: &str| json!({"action": "save", "design": text});
    desk.call("card_design", save(&first));
    // The other one has a design of the same name before they know each other.
    let other = design(&mut phone, "Morse").replace("name = \"Morse\"", "name = \"Mine\"");
    phone.call("card_design", save(&other));
    let to = json!({"values": {"Sync folder": shared, "Keep data in": "A folder"}});
    desk.call("set", to.clone());
    until_designs(&mut desk, &["Mine"]);
    desk.wait(4.0);
    desk.call("sync", json!({"action": "now"}));
    std::thread::sleep(std::time::Duration::from_millis(300));
    phone.call("set", to);
    until_designs(&mut phone, &["Mine", "Mine 2"]);
    until_designs(&mut desk, &["Mine", "Mine 2"]);
    let same = design(&mut desk, "Mine");
    assert!(same.contains("part 1"), "{same}");
    assert_eq!(design(&mut phone, "Mine"), same);
    assert_eq!(design(&mut desk, "Mine 2"), design(&mut phone, "Mine 2"));

    // A change, a new name and deleting arrive too.
    phone.call("card_design", save(&same.replace("#0b1c2c", "#102030")));
    let rename = json!({"action": "rename", "new_name": "Ours"});
    phone.call("card_design", rename);
    phone.call("card_design", json!({"action": "delete", "name": "Mine 2"}));
    until_designs(&mut phone, &["Ours"]);
    until_designs(&mut desk, &["Ours"]);
    assert!(design(&mut desk, "Ours").contains("#102030"));
    until_designs(&mut phone, &["Ours"]);
    drop((desk, phone));
    second.quit();
    let _ = std::fs::remove_dir_all(shared);
}
