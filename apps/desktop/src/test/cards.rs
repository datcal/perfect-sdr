// SPDX-License-Identifier: MPL-2.0

//! QSL cards and their editor.

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use serde_json::json;

use super::{ADIF, Device, Running};
use crate::card::{self, Kind};
use crate::cards::DESIGN;

impl Running {
    /// Waits until the card on the screen is drawn, and returns where a part of it is in the window.
    fn part_at(&mut self, index: usize) -> (f32, f32) {
        self.wait(0.2);
        let (area, place) = self.look(|s| {
            let before = s.cards.selected;
            s.select_part(Some(index));
            let place = s.selected_area();
            s.select_part(before);
            (s.cards.area.get(), place.expect("the part is on the card"))
        });
        let scale = f32::from(area.size.width) / card::SIZE.0;
        (
            f32::from(area.origin.x) + (place.0 + place.2 / 2.0) * scale,
            f32::from(area.origin.y) + (place.1 + place.3 / 2.0) * scale,
        )
    }

    fn drag(&mut self, from: (f32, f32), by: (f32, f32)) {
        let place = |x: f32, y: f32| point(px(from.0 + x), px(from.1 + y));
        let none = Modifiers::default();
        self.cx
            .simulate_mouse_down(place(0.0, 0.0), MouseButton::Left, none);
        for part in [0.5, 1.0] {
            self.cx
                .simulate_mouse_move(place(by.0 * part, by.1 * part), MouseButton::Left, none);
        }
        self.cx
            .simulate_mouse_up(place(by.0, by.1), MouseButton::Left, none);
        self.wait(0.1);
    }
}

fn callsign(design: &card::Design) -> usize {
    let own = |p: &card::Part| matches!(&p.kind, Kind::Text(t) if t.text == "{my_callsign}");
    design.parts.iter().position(own).unwrap()
}

#[gpui::test]
fn makes_a_card_of_ones_own(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.call("logbook", json!({"action": "import", "adif": ADIF}));
        app.call("show", json!({"window": "card editor"}));
        let index = app.look(|s| callsign(&s.card_design()));
        let first = app.look(|s| s.card_design().parts[index].at);

        // Moving something makes a copy, because the design comes with the app.
        let place = app.part_at(index);
        app.drag(place, (37.0, 41.0));
        app.look(|s| {
            let design = s.card_design();
            assert_eq!(design.name, "My letterpress");
            let at = design.parts[index].at;
            assert!(at.0 > first.0 + 20.0 && at.1 > first.1 + 20.0, "{at:?}");
            assert_eq!(s.cards.selected, Some(index));
            s.step_design(true);
            assert_eq!(s.card_design().parts[index].at, first);
            s.step_design(false);
            assert_eq!(s.card_design().parts[index].at, at);
        });

        // Typing changes what the card says.
        app.look(|s| {
            s.insert_field("mode");
            s.edit(crate::cards::WORDS);
        });
        app.call("input", json!({"action": "type", "text": " ok"}));
        app.call("input", json!({"action": "key", "text": "enter"}));
        app.look(|s| match &s.card_design().parts[index].kind {
            Kind::Text(t) => assert_eq!(t.text, "{my_callsign} {mode} ok"),
            other => panic!("{other:?}"),
        });

        app.look(|s| s.close_card_editor());
        let folder = card::folder().unwrap();
        let text = std::fs::read_to_string(folder.join("My letterpress.toml")).unwrap();
        assert!(text.contains("{my_callsign} {mode} ok"));

        // Deleting it goes back to one that is always there.
        app.look(|s| s.ask_delete_design());
        app.station.update(&mut app.cx, |s, cx| s.answer_yes(cx));
        assert_eq!(app.look(|s| s.option(DESIGN)), "Letterpress");
        assert!(!folder.join("My letterpress.toml").exists());
    }
}

#[gpui::test]
fn an_assistant_makes_a_card(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let list = app.call("card_design", json!({}));
    assert_eq!(list["designs"].as_array().unwrap().len(), 5);
    assert_eq!(list["chosen"], "Letterpress");
    let get = json!({"action": "get", "name": "Photo"});
    let photo = app.call("card_design", get)["design"].clone();
    let photo = photo.as_str().unwrap();
    let save = |text: &str| json!({"action": "save", "design": text});
    let error = app.try_call("card_design", save(photo)).unwrap_err();
    assert!(error.contains("comes with the app"), "{error}");

    let picture = app.home.join("me.png");
    let image = image::RgbImage::from_pixel(30, 20, image::Rgb([200, 0, 0]));
    image.save(&picture).unwrap();
    let mine = photo
        .replace("name = \"Photo\"", "name = \"Mine\"")
        .replace("\"example\"", &format!("{:?}", picture.to_str().unwrap()));
    app.call("card_design", save(&mine));
    let short = app.call("card_design", json!({"action": "get"}));
    let short = short["design"].as_str().unwrap();
    assert!(short.contains("part 1"), "{short}");
    // The picture is still there after what was read is saved again.
    app.call("card_design", save(&short.replace("#0b1c2c", "#102030")));
    app.look(|s| {
        let parts = s.card_design().parts.clone();
        assert!(matches!(&parts[0].kind, Kind::Picture(Some(_))));
        assert!(matches!(&parts[1].kind, Kind::Box(b) if b.color == 0x102030));
    });

    let rename = json!({"action": "rename", "new_name": "Ours"});
    assert_eq!(app.call("card_design", rename)["chosen"], "Ours");
    app.call("card_design", json!({"action": "delete"}));
    app.call("set", json!({"values": {DESIGN: "Morse"}}));
    assert_eq!(app.look(|s| s.card_design().name.clone()), "Morse");
    let wrong = json!({"values": {DESIGN: "Waterfall"}});
    assert!(app.try_call("set", wrong).is_err());
}

/// The design can be on another device only.
#[gpui::test]
fn keeps_the_choice_of_another_device(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    app.look(|s| {
        s.set_control(DESIGN, Some("From the club"));
        assert_eq!(s.card_design().name, "Letterpress");
        s.note_controls();
        assert_eq!(s.config.set[DESIGN], "From the club");
    });
}

#[gpui::test]
fn a_child_presses_everything_in_the_editor(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.call("show", json!({"window": "card editor"}));
        app.press(53, |s| {
            s.question = None;
            s.dialog = None;
            s.open_card_editor();
        });
    }
}

#[gpui::test]
fn many_cards_at_once(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        for call in ["Q1ABC", "Q2ABC", "Q3ABC"] {
            app.call("log_contact", json!({"call": call}));
        }
        app.call("show", json!({"screen": "QSL cards"}));
        // Filters of the logbook do not count here.
        app.call("set", json!({"values": {"Card state": "Received"}}));
        assert_eq!(app.look(|s| s.cards_at_once()), (3, false));
        let id = app.look(|s| s.contacts[1].id.clone());
        app.look(|s| s.tick_card(&id));
        assert_eq!(app.look(|s| s.cards_at_once()), (1, true));
        app.look(|s| s.ask_mark_cards());
        app.station.update(&mut app.cx, |s, cx| s.answer_yes(cx));
        app.look(|s| {
            assert_eq!(s.contact_by_id(&id).unwrap().card, "Sent");
            assert_eq!(s.cards_at_once(), (2, false));
        });
        app.call("logbook", json!({"action": "mark_cards"}));
        app.call("set", json!({"values": {"Cards shown": "Sent"}}));
        app.look(|s| assert_eq!(s.contacts_shown().len(), 3));
        // Those that were sent already are only made again if somebody ticks them.
        assert_eq!(app.look(|s| s.cards_at_once()), (0, false));
        app.press(40, |_| ());
    }
}
