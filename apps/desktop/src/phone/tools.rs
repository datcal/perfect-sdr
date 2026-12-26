// SPDX-License-Identifier: MPL-2.0

//! The lists of tools and settings, and the frame around a tool.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::kit::*;
use super::{Page, Sheet};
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
            tool("cal", "Plan a recording", "At a time you choose")
                .on_click(Self::act(cx, Self::plan_recording))
                .into_any_element(),
            self.switch_line("Record the whole band now", RECORDINGS[1], cx),
            caption("Logbook").into_any_element(),
            tool("qsl", "QSL cards", "Make, print and mark them")
                .on_click(Self::act(cx, |s| s.open_tool(Screen::Cards)))
                .into_any_element(),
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
            "Transmit" => self.microphone_name(),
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

    /// The spectrum of the radio a tool works with.
    pub fn spectrum_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let above = !self.phone.cramped;
        let title = above.then(|| self.small_title("Spectrum", None, cx));
        let area = (area.0, area.1 - if above { 50.0 } else { 0.0 });
        let content = self.signal_page(area, cx);
        column()
            .flex_1()
            .min_h_0()
            .children(title)
            .child(content)
            .into_any_element()
    }

    /// What the ribbon has for the transceiver on a larger screen, one group below the other.
    pub fn functions_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Transceiver", None, cx);
        let groups = self.ribbon_groups(cx);
        let groups = groups.into_iter().map(|g| g.into_any_element());
        self.rolls("functions", title, groups, cx)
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
