// SPDX-License-Identifier: MPL-2.0

//! Goes to every place of the app on every device and presses everything. What counts is that nothing breaks.

use gpui::TestAppContext;
use serde_json::json;

use super::{Device, Running};
use crate::dialogs::PAGES;
use crate::station::Screen;

#[gpui::test]
fn draws_every_screen_and_page(cx: &mut TestAppContext) {
    for device in Device::ALL {
        let mut app = Running::start(cx, device);
        app.call(
            "set",
            json!({"values": {"Show info buttons": true, "Grid locator": "KN41"}}),
        );
        for screen in Screen::ALL {
            app.call("show", json!({"screen": screen.label()}));
            // Beside the waterfall it is a part of the Listen screen.
            let shown = match device {
                Device::Computer | Device::Ipad if screen == Screen::Transmit => Screen::Receive,
                _ => screen,
            };
            assert_eq!(app.look(|s| s.screen), shown);
        }
        for page in PAGES {
            app.call("show", json!({"window": "settings", "page": page}));
        }
        for window in [
            "radios",
            "recordings",
            "schedule",
            "layouts",
            "reports",
            "none",
        ] {
            app.call("show", json!({"window": window}));
        }
    }
}

/// Everything that Ctrl+K finds.
#[gpui::test]
fn runs_every_function(cx: &mut TestAppContext) {
    for device in [Device::Computer, Device::Ipad, Device::Iphone] {
        let mut app = Running::start(cx, device);
        app.call("set", json!({"values": {"Grid locator": "KN41"}}));
        let list = app.call("search", json!({}));
        let names: Vec<String> = list["functions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_string())
            .collect();
        assert!(names.len() > 200, "{}", names.len());
        for name in names {
            // Some say why they cannot be done now, which is fine.
            let _ = app.try_call("search", json!({"run": name}));
        }
    }
}

/// Presses every screen, and goes on wherever that leads.
fn press_everything(cx: &mut TestAppContext, device: Device) {
    let mut app = Running::start(cx, device);
    app.fill();
    for screen in Screen::ALL {
        app.call("show", json!({"screen": screen.label(), "window": "none"}));
        app.press(37, |_| ());
    }
}

#[gpui::test]
fn a_child_presses_everything_on_a_computer(cx: &mut TestAppContext) {
    press_everything(cx, Device::Computer);
}

#[gpui::test]
fn a_child_presses_everything_on_an_ipad(cx: &mut TestAppContext) {
    press_everything(cx, Device::Ipad);
}

#[gpui::test]
fn a_child_presses_everything_on_an_upright_ipad(cx: &mut TestAppContext) {
    press_everything(cx, Device::IpadUpright);
}

#[gpui::test]
fn a_child_presses_everything_on_an_iphone(cx: &mut TestAppContext) {
    press_everything(cx, Device::Iphone);
}

#[gpui::test]
fn a_child_presses_everything_on_an_iphone_on_its_side(cx: &mut TestAppContext) {
    press_everything(cx, Device::IphoneOnItsSide);
}

#[gpui::test]
fn draws_every_theme(cx: &mut TestAppContext) {
    let mut app = Running::start(cx, Device::Computer);
    let themes = app.call("themes", json!({}));
    assert_eq!(themes["problems"], json!([]));
    let themes = themes["themes"].as_array().unwrap().clone();
    assert!(themes.len() > 3);
    for theme in themes {
        app.call("set", json!({"values": {"Theme": theme["name"]}}));
        for screen in Screen::ALL {
            app.call("show", json!({"screen": screen.label()}));
        }
    }
}
