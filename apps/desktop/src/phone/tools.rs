// SPDX-License-Identifier: MPL-2.0

//! The lists of tools and settings, and the frame around a tool.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::kit::*;
use super::{Page, Part, Sheet, parts};
use crate::ribbon;
use crate::station::*;
use crate::theme::*;

/// The groups of the settings, with the page behind each line.
pub const SETTINGS: [(&str, &[(&str, &str)]); 4] = [
    (
        "You",
        &[
            ("Callsign and place", "Station"),
            ("Sync and backup", "Sync"),
        ],
    ),
    (
        "Radio",
        &[
            ("Correction and radio settings", "Radios"),
            ("Sound", "Audio"),
            ("Transceiver", "Transceiver"),
            ("Transmit", "Transmit"),
        ],
    ),
    (
        "App",
        &[
            ("Appearance", "Display"),
            ("Satellites", "Satellites"),
            ("Propagation", "Propagation"),
            ("Recording", "Recording"),
        ],
    ),
    (
        "Help",
        &[
            ("Help", "Help"),
            ("Error log", crate::journal::PAGE),
            ("Control by other programs", "Control"),
            ("Keyboard", "Keyboard"),
            ("About", "About"),
        ],
    ),
];

impl Station {
    /// Opens a tool from the list, which is one step back from it.
    fn open_tool(&mut self, screen: Screen) {
        self.show(screen);
        self.phone.back = vec![Page::Tools];
    }

    pub fn tools_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.large_title("Tools", [], cx);
        let tool = |picture, name: &'static str, about: &'static str| {
            entry(name)
                .child(icon(picture, 23.0, hue().text))
                .child(two_lines(name, about))
                .child(more(""))
        };
        let content = vec![
            caption("Receive").into_any_element(),
            tool("wf", "Scan", "Find signals in a band")
                .on_click(Self::act(cx, |s| s.open_tool(Screen::Scan)))
                .into_any_element(),
            tool("sstv", "SSTV pictures", "Pictures sent by radio")
                .on_click(Self::act(cx, |s| s.open_tool(Screen::Sstv)))
                .into_any_element(),
            tool("map", "Propagation", "Which bands are open now")
                .on_click(Self::act(cx, |s| s.open_tool(Screen::Propagation)))
                .into_any_element(),
            tool("hist", "Rewind", "Hear again what was just received")
                .on_click(Self::act(cx, |s| {
                    if s.has_receiver() {
                        s.show(Screen::Receive);
                        s.open_sheet(Sheet::Rewind);
                    }
                }))
                .into_any_element(),
            caption("Record").into_any_element(),
            tool("play", "Recordings", "Listen to them again")
                .on_click(Self::act(cx, Self::show_recordings))
                .into_any_element(),
            tool("cal", "Schedule", "Record at a time you choose")
                .on_click(Self::act(cx, Self::show_schedule))
                .into_any_element(),
            self.switch_line("Record the whole band now", RECORDINGS[1], cx),
            caption("Transmit").into_any_element(),
            tool("tx", "Test transmitter", "Nothing goes on the air")
                .on_click(Self::act(cx, |s| s.open_tool(Screen::Transmit)))
                .into_any_element(),
        ];
        self.rolls("tools", title, content, cx)
    }

    pub fn setting_value(&self, page: &str) -> String {
        match page {
            "Station" => {
                let parts = [self.text("Callsign"), self.text("Grid locator")];
                let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
                parts.join(", ")
            }
            "Sync" => self.sync_short().0,
            "Display" => self.option("Theme").into(),
            "Recording" => self.option("Audio format").into(),
            "Transceiver" => match self.is_on(crate::transceiver::SWITCH) {
                true => "On".into(),
                false => "Off".into(),
            },
            _ => String::new(),
        }
    }

    pub fn settings_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let search = chip_icon("search", "zoom", false)
            .w(px(HIGH))
            .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                this.open_search(cx);
                cx.notify();
            }));
        let title = self.large_title("Settings", [search], cx);
        let radios = match self.radios.len() {
            0 => "None connected".to_string(),
            n => format!("{n} connected"),
        };
        let mut content = Vec::new();
        for (group, lines) in SETTINGS {
            content.push(caption(group).into_any_element());
            if group == "Radio" {
                content.push(self.deed_line("Radios", radios.clone(), cx, |s| {
                    s.dialog = Some(Dialog::Radios)
                }));
            }
            for (name, page) in lines {
                let page = *page;
                content.push(
                    entry(*name)
                        .child(div().flex_none().child(*name))
                        .child(div().flex_1())
                        .child(more(self.setting_value(page)))
                        .on_click(Self::act(cx, move |s| s.open_settings(page)))
                        .into_any_element(),
                );
                if page == "Transceiver" {
                    content.push(self.deed_line("Use the transceiver", "", cx, |s| {
                        s.show(Screen::Receive);
                        s.tabs.insert(Screen::Receive, "Transceiver");
                        s.phone.back = vec![Page::Settings];
                        s.phone.page = Page::Functions;
                    }));
                }
            }
        }
        self.rolls("settings", title, content, cx)
    }

    /// One of the tools: its name, its parts and one of them.
    pub fn tool_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let shown = self.part_shown();
        let options =
            flat("functions", "Options").on_click(Self::act(cx, |s| s.open_page(Page::Functions)));
        let title = self.small_title(self.screen.label(), Some(options), cx);
        let chips: Vec<_> = parts(self.screen)
            .iter()
            .map(|p| {
                let part = *p;
                chip(part.label(), part.label(), part == shown).on_click(Self::act(cx, move |s| {
                    s.phone.parts.insert(s.screen, part);
                }))
            })
            .collect();
        let listens = match shown {
            Part::Of(module) => module.follows_receiver(),
            Part::Signal => true,
        };
        let choice = (listens && self.receivers.len() > 1).then(|| self.receiver_choice(cx));
        let above = !self.phone.cramped;
        let taken = match (above, choice.is_some()) {
            (false, _) => 0.0,
            (true, false) => 102.0,
            (true, true) => 102.0 + tap(28.0),
        };
        let area = (area.0, area.1 - taken);
        let content = match shown {
            Part::Of(module) => self.part_page(module, area, cx),
            Part::Signal => self.signal_page(area, cx),
        };
        column()
            .flex_1()
            .min_h_0()
            .when(above, |d| {
                let choice = choice.map(|c| row().flex_none().h(px(tap(28.0))).child(c));
                d.child(title).child(strip("parts", chips)).children(choice)
            })
            .child(column().flex_1().min_h_0().child(content))
            .into_any_element()
    }

    /// What the ribbon has for a tool on a larger screen, one group below the other.
    pub fn functions_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let name = match self.screen {
            Screen::Receive => "Transceiver",
            _ => "Options",
        };
        let title = self.small_title(name, None, cx);
        let tabs = ribbon::tabs(self.screen);
        let tabs: Vec<_> = tabs
            .iter()
            .filter(|t| !ribbon::for_windows(t) && self.screen != Screen::Receive)
            .map(|t| {
                let tab = *t;
                chip(tab, tab, tab == self.tab()).on_click(Self::act(cx, move |s| {
                    s.tabs.insert(s.screen, tab);
                }))
            })
            .collect();
        let mut content = Vec::new();
        if tabs.len() > 1 {
            content.push(strip("tabs", tabs).into_any_element());
        }
        let groups = self.ribbon_groups(cx);
        content.extend(groups.into_iter().map(|g| g.into_any_element()));
        self.rolls("functions", title, content, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_of_the_settings_is_in_the_list() {
        for page in crate::dialogs::PAGES {
            let there = SETTINGS.iter().any(|g| g.1.iter().any(|l| l.1 == page));
            assert!(there, "{page}");
        }
    }
}
