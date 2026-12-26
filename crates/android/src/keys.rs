// SPDX-License-Identifier: MPL-2.0

//! Turns the keys of Android into those of GPUI. The keyboard on the screen sends them too.

use android_activity::AndroidApp;
use android_activity::input::{KeyAction, KeyEvent, KeyMapChar, Keycode, MetaState};
use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, PlatformInput};

pub fn input(app: &AndroidApp, event: &KeyEvent) -> Option<PlatformInput> {
    let meta = event.meta_state();
    let modifiers = Modifiers {
        control: meta.ctrl_on(),
        alt: meta.alt_on(),
        shift: meta.shift_on(),
        platform: meta.meta_on(),
        function: meta.function_on(),
    };
    let typed = character(app, event, meta);
    let key = match name(event.key_code()) {
        Some(name) => name.into(),
        // The key is called by what it types without Shift.
        None => character(app, event, MetaState(0))
            .or(typed)?
            .to_lowercase()
            .to_string(),
    };
    let key_char = typed
        .filter(|c| !c.is_control() && !modifiers.control && !modifiers.platform)
        .map(String::from);
    let keystroke = Keystroke {
        modifiers,
        key,
        key_char,
    };
    match event.action() {
        KeyAction::Down => Some(PlatformInput::KeyDown(KeyDownEvent {
            keystroke,
            is_held: event.repeat_count() > 0,
            prefer_character_input: false,
        })),
        KeyAction::Up => Some(PlatformInput::KeyUp(KeyUpEvent { keystroke })),
        _ => None,
    }
}

fn character(app: &AndroidApp, event: &KeyEvent, meta: MetaState) -> Option<char> {
    let map = app.device_key_character_map(event.device_id()).ok()?;
    match map.get(event.key_code(), meta).ok()? {
        KeyMapChar::Unicode(c) => Some(c),
        _ => None,
    }
}

fn name(key: Keycode) -> Option<&'static str> {
    Some(match key {
        // The way back out of what is open.
        Keycode::Back | Keycode::Escape => "escape",
        Keycode::Enter | Keycode::NumpadEnter => "enter",
        Keycode::Del => "backspace",
        Keycode::ForwardDel => "delete",
        Keycode::Tab => "tab",
        Keycode::Space => "space",
        Keycode::DpadLeft => "left",
        Keycode::DpadRight => "right",
        Keycode::DpadUp => "up",
        Keycode::DpadDown => "down",
        Keycode::MoveHome => "home",
        Keycode::MoveEnd => "end",
        Keycode::PageUp => "pageup",
        Keycode::PageDown => "pagedown",
        Keycode::F1 => "f1",
        Keycode::F2 => "f2",
        Keycode::F3 => "f3",
        Keycode::F4 => "f4",
        Keycode::F5 => "f5",
        Keycode::F6 => "f6",
        Keycode::F7 => "f7",
        Keycode::F8 => "f8",
        Keycode::F9 => "f9",
        Keycode::F10 => "f10",
        Keycode::F11 => "f11",
        Keycode::F12 => "f12",
        _ => return None,
    })
}
