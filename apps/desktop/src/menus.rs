// SPDX-License-Identifier: MPL-2.0

//! The menu bar at the top of the screen on a Mac. Everything in it is also in the window, where the other systems have it.

use gpui::{
    Action, App, Context, KeyBinding, Menu, MenuItem, SystemMenuType, Window, WindowHandle,
};

use crate::dialogs::PAGES;
use crate::records::FileWish;
use crate::station::*;

/// What was chosen: a menu of [`MENUS`] and its line.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = perfect_sdr, no_json)]
struct Choose {
    menu: usize,
    line: usize,
}

enum Line {
    /// Between two kinds of things.
    Gap,
    /// Other programs that can do something with this one, filled in by the system.
    Services,
    /// Label, keys, and what it does.
    Do(&'static str, &'static str, fn(&mut Station)),
    /// The same for what needs the window or the program.
    Window(
        &'static str,
        &'static str,
        fn(&mut Station, &mut Window, &mut Context<Station>),
    ),
    /// Label and switch, with a tick while it is on.
    Switch(&'static str, &'static str),
    Screen(Screen, &'static str),
    Mode(Mode),
}
use Line::{Do, Gap, Services, Switch, Window as InWindow};

const MENUS: [(&str, &[Line]); 8] = [
    (
        "Perfect SDR",
        &[
            Do("About Perfect SDR", "", |s| s.open_settings("About")),
            Gap,
            Do("Settings\u{2026}", "cmd-,", |s| s.open_settings(PAGES[0])),
            Gap,
            Services,
            Gap,
            InWindow("Hide Perfect SDR", "cmd-h", |_, _, cx| cx.hide()),
            InWindow("Hide others", "alt-cmd-h", |_, _, cx| cx.hide_other_apps()),
            InWindow("Show all", "", |_, _, cx| cx.unhide_other_apps()),
            Gap,
            InWindow("Quit Perfect SDR", "cmd-q", |_, _, cx| cx.quit()),
        ],
    ),
    (
        "File",
        &[
            Do("Open recording\u{2026}", "cmd-o", Station::show_recordings),
            Do("Schedule recordings\u{2026}", "", Station::show_schedule),
            Do("Show recordings in Finder", "", |s| {
                s.open_recordings = true
            }),
            Gap,
            Do("Import contacts\u{2026}", "", |s| {
                s.file_wish = Some(FileWish::Import)
            }),
            Do("Export contacts\u{2026}", "", |s| {
                s.file_wish = Some(FileWish::Export)
            }),
            Do("Back up the logbook", "", Station::save_backup),
            Gap,
            Do("Print cards\u{2026}", "cmd-p", Station::ask_print_cards),
        ],
    ),
    (
        "Radio",
        &[
            Do("Radios\u{2026}", "shift-cmd-r", |s| {
                s.dialog = Some(Dialog::Radios)
            }),
            Do("Start or stop", "cmd-r", |s| {
                if s.has_receiver() {
                    s.toggle_radio()
                }
            }),
            Do("Calibrate\u{2026}", "", |s| s.open_settings("Radios")),
            Do("Transceiver\u{2026}", "", |s| {
                s.open_settings("Transceiver")
            }),
            Gap,
            Do("Back 10 s", "", |s| {
                if s.has_receiver() {
                    s.jump_back()
                }
            }),
            Do("Ahead 10 s", "", |s| {
                if s.has_receiver() {
                    s.jump_ahead()
                }
            }),
            Do("Live", "", |s| {
                if s.has_receiver() {
                    s.go_live()
                }
            }),
            Gap,
            Switch("Record audio", "Record audio"),
            Switch("Record spectrum", "Record spectrum"),
        ],
    ),
    (
        "Receiver",
        &[
            Do("New receiver", "cmd-n", Station::new_receiver),
            Do("Copy receiver", "", |s| {
                if s.has_receiver() {
                    s.copy_receiver(0.0)
                }
            }),
            Do("Close receiver", "", Station::close_selected),
            Gap,
            Do("Next receiver", "", |s| {
                if s.has_receiver() {
                    s.select((s.selected() + 1) % s.receivers.len())
                }
            }),
            Do("Previous frequency", "", Station::previous_frequency),
            Do("Mute or unmute", "", |s| {
                if s.has_receiver() {
                    s.toggle_mute()
                }
            }),
            Gap,
            Line::Mode(Mode::Am),
            Line::Mode(Mode::Nfm),
            Line::Mode(Mode::Wfm),
            Line::Mode(Mode::Usb),
            Line::Mode(Mode::Lsb),
            Line::Mode(Mode::Cw),
        ],
    ),
    (
        "Logbook",
        &[
            Do("Log contact", "cmd-l", Station::start_contact),
            Do("Change contact", "", |s| {
                s.show(Screen::Logbook);
                s.change_contact();
            }),
            Do("Delete contact\u{2026}", "", |s| {
                s.show(Screen::Logbook);
                s.ask_delete_contact();
            }),
            Gap,
            Do("Search contacts", "", |s| {
                s.show(Screen::Logbook);
                s.edit("Search");
            }),
            Do("Sync\u{2026}", "", |s| s.open_settings("Sync")),
        ],
    ),
    (
        "View",
        &[
            Line::Screen(Screen::Receive, "cmd-1"),
            Line::Screen(Screen::Scan, "cmd-2"),
            Line::Screen(Screen::Satellites, "cmd-3"),
            Line::Screen(Screen::Propagation, "cmd-4"),
            Line::Screen(Screen::Sstv, "cmd-5"),
            Line::Screen(Screen::Logbook, "cmd-6"),
            Line::Screen(Screen::Transmit, "cmd-7"),
            Line::Screen(Screen::Cards, "cmd-8"),
            Gap,
            Switch("Controls", "Controls"),
            Switch("Log beside the waterfall", "Log part"),
            Switch("Transmitter beside the waterfall", "Transmit part"),
            Switch("Receivers", "Receivers"),
            Do("Saved frequencies", "", Station::show_memories),
            Switch("Navigator", "Navigator"),
            Switch("Band plan", "Band plan"),
            Switch("Signal names", "Signal names"),
            Switch("Peak hold", "Peak hold"),
            Switch("3D waterfall", "3D view"),
            Do("Display settings\u{2026}", "", |s| {
                s.open_settings("Display")
            }),
        ],
    ),
    (
        "Window",
        &[
            InWindow("Minimize", "cmd-m", |_, window, _| window.minimize_window()),
            InWindow("Zoom", "", |_, window, _| window.zoom_window()),
            InWindow("Full screen", "ctrl-cmd-f", |_, window, _| {
                window.toggle_fullscreen()
            }),
            Gap,
            Do("Layouts\u{2026}", "", |s| s.dialog = Some(Dialog::Layouts)),
            Do("Put all windows back", "", Station::put_all_back),
        ],
    ),
    (
        "Help",
        &[
            InWindow("Search for a function", "cmd-k", |s, _, cx| {
                s.open_search(cx)
            }),
            Do("Keyboard", "", |s| s.open_settings("Keyboard")),
            Switch("Show info buttons", "Show info buttons"),
            Gap,
            Do("First steps", "", |s| s.open_site("#readme")),
            Do("What is new", "", |s| s.open_site("/releases")),
            Do("Report a problem", "", |s| {
                s.open_site("/issues/new/choose")
            }),
        ],
    ),
];

impl Line {
    fn keys(&self) -> &'static str {
        match self {
            Do(_, keys, _) | InWindow(_, keys, _) | Line::Screen(_, keys) => keys,
            _ => "",
        }
    }

    /// Whether it has a tick.
    fn is_on(&self, station: &Station) -> bool {
        match self {
            Switch(_, key) => station.is_on(key),
            Line::Screen(screen, _) => station.screen == *screen,
            Line::Mode(mode) => station.receiver().is_some_and(|r| r.mode == *mode),
            _ => false,
        }
    }

    fn item(&self, action: Choose, on: bool) -> MenuItem {
        let label = match self {
            Gap => return MenuItem::separator(),
            Services => return MenuItem::os_submenu("Services", SystemMenuType::Services),
            Do(label, ..) | InWindow(label, ..) | Switch(label, _) => label,
            Line::Screen(screen, _) => screen.label(),
            Line::Mode(mode) => mode.label(),
        };
        MenuItem::action(label, action).checked(on)
    }
}

fn menus(ticks: &[bool]) -> Vec<Menu> {
    let mut ticks = ticks.iter();
    let menus = MENUS.iter().enumerate();
    menus
        .map(|(menu, (name, lines))| {
            let items = lines.iter().enumerate().map(|(line, item)| {
                item.item(
                    Choose { menu, line },
                    ticks.next().copied().unwrap_or_default(),
                )
            });
            Menu::new(*name).items(items.collect::<Vec<_>>())
        })
        .collect()
}

/// Lets the menus do something in this window.
pub fn start(main: WindowHandle<Station>, cx: &mut App) {
    if cfg!(target_os = "macos") {
        for (menu, (_, lines)) in MENUS.iter().enumerate() {
            let keys = lines.iter().enumerate().filter(|l| !l.1.keys().is_empty());
            cx.bind_keys(
                keys.map(|(line, item)| KeyBinding::new(item.keys(), Choose { menu, line }, None)),
            );
        }
    }
    cx.on_action(move |chosen: &Choose, cx| {
        let chosen = chosen.clone();
        // The window is busy with the key that was pressed until this is over.
        cx.defer(move |cx| {
            let done = main.update(cx, |station, window, cx| {
                station.choose_line(&chosen, window, cx)
            });
            if let Err(e) = done {
                log::error!(target: "app", "The menu has no window: {e}");
            }
        });
    });
}

impl Station {
    fn choose_line(&mut self, chosen: &Choose, window: &mut Window, cx: &mut Context<Self>) {
        let line = MENUS.get(chosen.menu).and_then(|m| m.1.get(chosen.line));
        (self.popup, self.menu, self.editing) = (None, None, None);
        match line {
            Some(Do(_, _, run)) => run(self),
            Some(InWindow(_, _, run)) => run(self, window, cx),
            Some(Switch(_, key)) => self.toggle(key),
            Some(Line::Screen(screen, _)) => self.show(*screen),
            Some(Line::Mode(mode)) => {
                if self.has_receiver() {
                    self.set_mode(*mode)
                }
            }
            Some(Gap | Services) | None => {}
        }
        cx.notify();
    }

    /// Draws the menus again when a tick in them has changed.
    pub fn follow_menus(&mut self, cx: &mut App) {
        let lines = MENUS.iter().flat_map(|m| m.1);
        let ticks: Vec<bool> = lines.map(|l| l.is_on(self)).collect();
        if self.menu_ticks != ticks {
            cx.set_menus(menus(&ticks));
            self.menu_ticks = ticks;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::switches;

    #[test]
    fn no_menu_is_empty_and_no_key_is_there_twice() {
        let mut keys = Vec::new();
        for (name, lines) in &MENUS {
            assert!(lines.len() > 4, "{name}");
            for line in *lines {
                if let Switch(_, key) = line {
                    assert!(switches().any(|s| s == *key), "{key}");
                }
                if !line.keys().is_empty() {
                    assert!(gpui::Keystroke::parse(line.keys()).is_ok());
                    assert!(!keys.contains(&line.keys()), "{}", line.keys());
                    keys.push(line.keys());
                }
            }
        }
        let count: usize = MENUS.iter().map(|m| m.1.len()).sum();
        let mut ticks = vec![false; count];
        ticks[count - 1] = true;
        let made = menus(&ticks);
        assert_eq!(made.len(), MENUS.len());
        assert!(made.last().unwrap().items.last().unwrap().is_checked());
    }
}
