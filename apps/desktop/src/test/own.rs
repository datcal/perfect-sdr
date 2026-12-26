// SPDX-License-Identifier: MPL-2.0

//! Several own callsigns: changing between them, what follows, and what stays as it was.

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::{Device, Running, folder};
use crate::own;
use crate::station::Screen;

impl Running {
    /// The callsigns, with the one in use first.
    fn calls(&mut self) -> Vec<String> {
        let list = self.call("own_callsign", json!({}));
        let mut list = list.as_array().unwrap().clone();
        list.sort_by_key(|o| o["in_use"] == false);
        let call = |o: &Value| o["callsign"].as_str().unwrap().to_string();
        list.iter().map(call).collect()
    }

    /// What the card of the contact with this callsign says about the own station.
    fn card_says(&mut self, call: &str) -> [String; 4] {
        self.look(|s| {
            let contact = s.contacts.iter().find(|c| c.call == call).unwrap();
            let facts = s.card_facts(contact);
            ["my_callsign", "my_locator", "my_place", "my_name"].map(|f| facts.get(f).to_string())
        })
    }

    fn with_two(&mut self) {
        let first = json!({"Callsign": "Q1ABC", "Grid locator": "KN41", "City and country": "Istanbul",
            "Operator name": "Deniz"});
        self.call("set", json!({"values": first}));
        self.call("log_contact", json!({"call": "Q8AA", "grid": "KN41"}));
        self.call(
            "own_callsign",
            json!({"action": "add", "callsign": "q2xyz", "grid": "JO62", "city_and_country": "Berlin"}),
        );
        self.call("log_contact", json!({"call": "Q9BB", "grid": "KN41"}));
    }
}

#[gpui::test]
fn each_callsign_has_its_own_place(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    assert_eq!(app.calls(), [""; 0]);
    app.with_two();
    assert_eq!(app.calls(), ["Q2XYZ", "Q1ABC"]);
    let texts = |app: &mut Running| {
        app.look(|s| ["Callsign", "Grid locator"].map(|t| s.text(t).to_string()))
    };
    assert_eq!(texts(&mut app), ["Q2XYZ", "JO62"]);
    app.call(
        "own_callsign",
        json!({"action": "use", "callsign": "Q1ABC"}),
    );
    assert_eq!(texts(&mut app), ["Q1ABC", "KN41"]);

    // What was made before stays as it was.
    assert_eq!(
        app.card_says("Q8AA"),
        ["Q1ABC", "KN41", "Istanbul", "Deniz"]
    );
    assert_eq!(app.card_says("Q9BB"), ["Q2XYZ", "JO62", "Berlin", "Deniz"]);
    let far = app.look(|s| {
        let of = |call: &str| s.contacts.iter().find(|c| c.call == call).unwrap();
        ["Q8AA", "Q9BB"].map(|c| s.km_of(of(c)).unwrap())
    });
    assert!(far[0] < 1.0 && far[1] > 1500.0, "{far:?}");

    // Another one can be changed without using it.
    let set = json!({"action": "set", "callsign": "Q2XYZ", "new_callsign": "Q2XY", "grid": "JO40"});
    app.call("own_callsign", set);
    assert_eq!(texts(&mut app), ["Q1ABC", "KN41"]);
    assert_eq!(app.calls(), ["Q1ABC", "Q2XY"]);
    // The contact was not made with that one.
    assert_eq!(app.card_says("Q9BB"), ["Q2XYZ", "JO62", "", "Deniz"]);

    for wrong in [
        json!({"action": "add", "callsign": "Q1ABC"}),
        json!({"action": "add", "callsign": "hello"}),
        json!({"action": "add", "callsign": "Q3AA", "grid": "nowhere"}),
        json!({"action": "use", "callsign": "Q7AA"}),
    ] {
        assert!(
            app.try_call("own_callsign", wrong.clone()).is_err(),
            "{wrong}"
        );
    }
    assert_eq!(app.calls(), ["Q1ABC", "Q2XY"]);

    // The one in use can go, but not the last one.
    let remove = |call: &str| json!({"action": "remove", "callsign": call});
    app.call("own_callsign", remove("Q1ABC"));
    assert_eq!(texts(&mut app), ["Q2XY", "JO40"]);
    assert!(app.try_call("own_callsign", remove("Q2XY")).is_err());
    assert_eq!(app.look(|s| s.contacts.len()), 2);
}

#[gpui::test]
fn callsigns_are_there_after_a_start(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_two();
    app.look(|s| s.save());
    let set = app.look(|s| s.config.set.clone());
    assert_eq!(set["Callsign"], "Q2XYZ");
    app.look(|s| {
        s.own = Default::default();
        s.texts.insert("Callsign", String::new());
        s.restore();
    });
    assert_eq!(app.calls(), ["Q2XYZ", "Q1ABC"]);
    // Who has only one has no line for it.
    app.look(|s| {
        s.own = Default::default();
        s.config.set.retain(|name, _| !own::is_line(name));
        s.restore();
        s.save();
        assert!(!s.config.set.keys().any(|name| own::is_line(name)));
    });
    assert_eq!(app.calls(), ["Q2XYZ"]);
}

#[gpui::test]
fn the_logbook_tells_them_apart(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.with_two();
    let shown = |app: &mut Running| {
        app.look(|s| {
            let shown = s.contacts_shown().into_iter();
            shown
                .map(|i| s.contacts[i].call.clone())
                .collect::<Vec<_>>()
        })
    };
    app.call("show", json!({"screen": "Logbook"}));
    app.call("set", json!({"values": {own::LOGGED_AS: "Q1ABC"}}));
    assert_eq!(shown(&mut app), ["Q8AA"]);
    let found = app.call("contacts", json!({"own_callsign": "q2xyz"}));
    assert_eq!(found["found"], 1);
    let export = json!({"action": "export", "own_callsign": "Q2XYZ"});
    let file = app.call("logbook", export)["file"].clone();
    let text = std::fs::read_to_string(file.as_str().unwrap()).unwrap();
    assert!(text.contains("Q9BB") && !text.contains("Q8AA"), "{text}");
    let all = app.call("logbook", json!({"action": "backup"}))["file"].clone();
    let text = std::fs::read_to_string(all.as_str().unwrap()).unwrap();
    assert!(text.contains("Q9BB") && text.contains("Q8AA"), "{text}");

    // Somebody forgot to change to the other one.
    app.look(|s| {
        s.contact = s.contacts.iter().position(|c| c.call == "Q8AA").unwrap();
        s.change_contact();
        assert_eq!(s.form_callsigns().len(), 2);
        s.choose_form_callsign("Q2XYZ");
        s.log_contact();
        let contact = s.contacts.iter().find(|c| c.call == "Q8AA").unwrap();
        assert_eq!(
            (contact.own.as_str(), contact.own_grid.as_str()),
            ("Q2XYZ", "JO62")
        );
    });
    assert_eq!(shown(&mut app), [""; 0]);
}

#[gpui::test]
fn callsigns_are_the_same_on_every_device(cx: &mut TestAppContext) {
    let shared = folder("shared-callsigns");
    let _ = std::fs::remove_dir_all(&shared);
    std::fs::create_dir_all(&shared).unwrap();
    let mut desk = Running::start(cx, Device::Computer);
    let mut second = TestAppContext::single();
    let mut phone = Running::start(&mut second, Device::Iphone);
    desk.with_two();
    let to = json!({"values": {"Sync folder": shared, "Keep data in": "A folder"}});
    let until = |app: &mut Running, wanted: &[&str], grid: &str| {
        for _ in 0..60 {
            app.call("sync", json!({"action": "now"}));
            std::thread::sleep(std::time::Duration::from_millis(50));
            app.wait(2.0);
            if app.calls() == wanted && app.look(|s| s.text("Grid locator") == grid) {
                return;
            }
        }
        panic!("{:?} instead of {wanted:?}", app.calls());
    };
    desk.call("set", to.clone());
    until(&mut desk, &["Q2XYZ", "Q1ABC"], "JO62");
    phone.call("set", to);
    until(&mut phone, &["Q2XYZ", "Q1ABC"], "JO62");
    // Changing to another one does not mix the places.
    phone.call(
        "own_callsign",
        json!({"action": "use", "callsign": "Q1ABC"}),
    );
    phone.call("set", json!({"values": {"Grid locator": "KN40"}}));
    until(&mut phone, &["Q1ABC", "Q2XYZ"], "KN40");
    until(&mut desk, &["Q1ABC", "Q2XYZ"], "KN40");
    desk.call(
        "own_callsign",
        json!({"action": "use", "callsign": "Q2XYZ"}),
    );
    until(&mut desk, &["Q2XYZ", "Q1ABC"], "JO62");
    until(&mut phone, &["Q2XYZ", "Q1ABC"], "JO62");
    phone.call(
        "own_callsign",
        json!({"action": "remove", "callsign": "Q1ABC"}),
    );
    until(&mut phone, &["Q2XYZ"], "JO62");
    until(&mut desk, &["Q2XYZ"], "JO62");
    drop((desk, phone));
    second.quit();
    let _ = std::fs::remove_dir_all(shared);
}

#[gpui::test]
fn a_child_presses_the_callsigns(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.with_two();
        app.press(41, |s| {
            s.question = None;
            s.show(Screen::Logbook);
            s.open_settings("Station");
        });
        app.press(97, |s| {
            s.show(Screen::Logbook);
            s.contact = 0;
            s.change_contact();
        });
    }
}

#[gpui::test]
fn types_another_callsign_in_the_settings(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.call("set", json!({"values": {"Callsign": "Q1ABC"}}));
        app.look(|s| {
            s.open_settings("Station");
            s.edit(own::NEW);
        });
        app.call("input", json!({"action": "type", "text": "dl/q1abc"}));
        app.call("input", json!({"action": "key", "text": "enter"}));
        assert_eq!(app.calls(), ["DL/Q1ABC", "Q1ABC"]);
    }
}
