// SPDX-License-Identifier: MPL-2.0

//! To connect a radio on a phone: type its address, or touch one that was used before.

use gpui::{Context, Div, div, prelude::*, px, rgb};
use perfect_sdr_engine::Connection;
use perfect_sdr_engine::usb;

use super::kit::*;
use super::log::day_words;
use crate::config;
use crate::station::*;
use crate::theme::*;

/// The fields for a new radio.
pub const NEW: &str = "New address";
pub const PORT: &str = "New port";
const USUAL_PORT: &str = "1234";
/// How often the address of a connected radio is noted, in seconds.
const NOTED: f64 = 600.0;

/// Address and port as one, without the usual port. The address may have a port already.
fn whole_address(address: &str, port: &str) -> String {
    let (address, port) = (address.trim(), port.trim());
    match port {
        "" | USUAL_PORT => address.to_string(),
        _ if address.contains(':') => address.to_string(),
        _ => format!("{address}:{port}"),
    }
}

impl Station {
    fn typed_radio(&self) -> String {
        whole_address(self.text(NEW), self.text(PORT))
    }

    /// Connects what was typed. An attempt before that did not work is given up.
    pub fn connect_typed(&mut self) {
        let address = self.typed_radio();
        if address.is_empty() {
            return self.edit(NEW);
        }
        self.connect_again(&address);
    }

    pub fn connect_again(&mut self, address: &str) {
        self.editing = None;
        self.notice = None;
        self.give_up();
        let there = (0..ADDRESSES.len()).find(|d| config::is_same(self.address(*d), address));
        if let Some(device) = there
            && self.radio(device).is_some_and(|r| r.problem().is_some())
        {
            self.disconnect(device);
        }
        let samples = !self.radios.is_empty() && self.radios.iter().all(Radio::is_sample);
        self.phone.instead_of_samples = samples.then_some(self.layout);
        self.connect_address(address);
        let device = (0..ADDRESSES.len()).find(|d| config::is_same(self.address(*d), address));
        match device.filter(|d| self.radio(*d).is_some()) {
            Some(device) => self.phone.connecting = Some(device),
            None => self.say("Four radios are connected. Disconnect one first"),
        }
    }

    /// Forgets the radio that was tried last, unless it works.
    pub fn give_up(&mut self) {
        let tried = self.phone.connecting.take();
        if let Some(device) = tried.filter(|d| self.radio(*d).is_some_and(|r| !r.is_connected())) {
            self.forget(device);
            let samples = self.phone.instead_of_samples.take();
            if let Some(layout) = samples.filter(|_| self.radios.is_empty()) {
                self.connect_samples();
                self.layout = layout;
            }
        }
    }

    /// Disconnects a radio and leaves nothing of it.
    fn forget(&mut self, device: usize) {
        if self.radio(device).is_some() {
            self.disconnect(device);
        }
        if let Some(name) = ADDRESSES.get(device) {
            self.texts.insert(name, String::new());
            self.config.radios[device] = Default::default();
            self.unsaved = true;
        }
    }

    /// Runs with every refresh: notes which addresses work, and goes to the radio that was just connected.
    pub fn follow_phone(&mut self) {
        if !(self.phone.on || self.tablet.on) || !self.ticks.is_multiple_of(10) {
            return;
        }
        let time = now();
        let there: Vec<(usize, String)> = self
            .radios
            .iter()
            .filter(|r| r.device < ADDRESSES.len() && r.is_connected())
            .map(|r| (r.device, self.address(r.device).to_string()))
            .filter(|r| !usb::is_address(&r.1))
            .collect();
        for (device, address) in there {
            self.unsaved |= self.config.note_used(&address, time, NOTED);
            if self.phone.connecting == Some(device) {
                self.phone.connecting = None;
                self.texts.insert(NEW, String::new());
                if self.dialog == Some(Dialog::Radios) || self.tablet.adds_radio() {
                    self.dialog = None;
                    self.tablet.leave();
                    self.show(Screen::Receive);
                    self.say(format!("Connected to {address}"));
                }
            }
        }
    }

    /// The page that is opened where a larger screen has the window with the radios.
    pub fn radio_page(&self, cx: &mut Context<Self>) -> Div {
        let mut content = Vec::new();
        let connected: Vec<_> = self
            .radios
            .iter()
            .filter(|r| r.device != PLAYED && self.phone.connecting != Some(r.device))
            .collect();
        if !connected.is_empty() {
            content.push(caption("Connected").into_any_element());
        }
        for radio in connected {
            let device = radio.device;
            let state = match radio.problem() {
                Some(problem) => problem.to_string(),
                None => {
                    let range = radio
                        .range()
                        .map(|(low, high)| format!("{} to {} MHz", low / 1e6, high / 1e6));
                    let parts = [
                        Some(self.address(device).to_string()),
                        range,
                        Some(radio.info()),
                    ];
                    let parts: Vec<_> = parts
                        .into_iter()
                        .flatten()
                        .filter(|p| !p.is_empty())
                        .collect();
                    parts.join(", ")
                }
            };
            content.push(
                entry(("radio", device))
                    .cursor_default()
                    .child(square(radio.color(), 12.0).rounded(px(6.0)))
                    .child(two_lines(radio.name(), state))
                    .child(
                        chip(("disconnect", device), "Disconnect", false)
                            .on_click(Self::act(cx, move |s| s.disconnect(device))),
                    )
                    .into_any_element(),
            );
        }
        content.push(caption("Add a radio").into_any_element());
        content.push(
            remark("A network radio is a computer that runs rtl_tcp and is on the same network as this phone.")
                .pt(px(4.0))
                .into_any_element(),
        );
        let attempt = self.phone.connecting.and_then(|d| self.radio(d));
        let problem = attempt.and_then(|r| r.problem());
        content.push(self.address_box(problem.is_some(), cx).into_any_element());
        if let Some(problem) = problem {
            content.push(
                div()
                    .flex_none()
                    .px(px(SIDES))
                    .pt(px(8.0))
                    .text_color(rgb(hue().transmit_text))
                    .child(problem.to_string())
                    .into_any_element(),
            );
        }
        content.push(
            self.typing_line("Port", PORT, USUAL_PORT, cx)
                .into_any_element(),
        );
        content.extend(self.radios_before(cx));
        if !self.radios.iter().any(Radio::is_sample) {
            content.push(self.deed_line("Try with sample signals", "", cx, |s| {
                s.samples = true;
                s.connect_samples();
                s.dialog = None;
                s.show(Screen::Receive);
            }));
        }
        content.push(
            remark("Up to four radios can be connected. They are there again at the next start.")
                .into_any_element(),
        );
        let list = self.rolls("radio page", div(), content, cx);
        let label = match attempt {
            Some(_) if problem.is_none() => "Connecting",
            _ => "Connect",
        };
        let button =
            large_button("connect typed", label, true).on_click(Self::act(cx, Self::connect_typed));
        column()
            .flex_1()
            .min_h_0()
            .child(self.with_foot(list, [button], cx))
    }

    fn address_box(&self, wrong: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.editing == Some(NEW);
        let text = self.text(NEW).to_string();
        let blank = text.is_empty() && !editing;
        let edge = match (wrong, editing) {
            (true, _) => hue().transmit_text,
            (_, true) => hue().text_strong,
            _ => hue().mark,
        };
        column()
            .id(NEW)
            .relative()
            .flex_none()
            .mx(px(SIDES))
            .px(px(14.0))
            .py(px(9.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(rgb(edge))
            .cursor_pointer()
            .children(editing.then(|| self.typed_place(NEW)))
            .child(dim("Address").text_size(px(13.0)))
            .child(
                row()
                    .h(px(26.0))
                    .text_size(px(19.0))
                    .overflow_hidden()
                    .child(match blank {
                        true => div()
                            .text_color(rgb(hue().text_faint))
                            .child("192.168.1.20"),
                        false => div().text_color(rgb(hue().text_strong)).child(text),
                    })
                    .child(self.caret(editing, 21.0)),
            )
            .on_click(Self::act(cx, |s| s.edit(NEW)))
    }

    /// What is wrong with the radio that is being connected, or nothing if it only takes time.
    pub fn attempt(&self) -> Option<Option<String>> {
        let radio = self.phone.connecting.and_then(|d| self.radio(d))?;
        Some(radio.problem().map(|p| p.to_string()))
    }

    /// Every address that can be connected without typing it, and what is known about it.
    pub fn addresses_before(&self) -> Vec<(String, String)> {
        let time = now();
        let is_open = |address: &str| {
            let mut all = self.radios.iter();
            all.any(|r| config::is_same(self.address(r.device), address))
        };
        let mut all: Vec<(String, String)> = Vec::new();
        for (address, when) in &self.config.used {
            all.push((address.clone(), day_words(&date_at(*when), time)));
        }
        for device in 0..ADDRESSES.len() {
            let address = self.address(device);
            if !address.is_empty() && !all.iter().any(|a| config::is_same(&a.0, address)) {
                all.push((address.to_string(), "Not connected yet".into()));
            }
        }
        for stick in &self.sticks {
            all.retain(|a| a.0 != stick.address);
            all.insert(0, (stick.address.clone(), format!("{}, USB", stick.name)));
        }
        all.retain(|a| !is_open(&a.0));
        all
    }

    fn radios_before(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let all = self.addresses_before();
        if all.is_empty() {
            return Vec::new();
        }
        let mut lines = vec![caption("Used before").into_any_element()];
        lines.extend(all.into_iter().enumerate().map(|(i, (address, about))| {
            let gone = address.clone();
            let name = match usb::is_address(&address) {
                true => "RTL-SDR stick".to_string(),
                false => address.clone(),
            };
            entry(("used", i))
                .cursor_default()
                .child(two_lines(name, about))
                .child(
                    row()
                        .id(("forget", i))
                        .flex_none()
                        .justify_center()
                        .size(px(HIGH))
                        .cursor_pointer()
                        .child(icon("trash", 19.0, hue().text_dim))
                        .on_click(Self::act(cx, move |s| s.forget_address(&gone))),
                )
                .child(
                    chip(("connect", i), "Connect", false)
                        .on_click(Self::act(cx, move |s| s.connect_again(&address))),
                )
                .into_any_element()
        }));
        lines
    }

    pub fn forget_address(&mut self, address: &str) {
        self.config.used.retain(|u| !config::is_same(&u.0, address));
        let place = (0..ADDRESSES.len()).find(|d| config::is_same(self.address(*d), address));
        if let Some(device) = place {
            self.forget(device);
        }
        self.unsaved = true;
    }
}

impl Radio {
    /// Whether signals arrive from a real radio.
    fn is_connected(&self) -> bool {
        matches!(&self.source, Source::Live { status, .. } if status.connection == Connection::Connected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unusual_port_is_written() {
        assert_eq!(
            whole_address(" raspberrypi.local ", ""),
            "raspberrypi.local"
        );
        assert_eq!(whole_address("192.0.2.4", "1234"), "192.0.2.4");
        assert_eq!(whole_address("192.0.2.4", " 7373 "), "192.0.2.4:7373");
        assert_eq!(whole_address("192.0.2.4:99", "7373"), "192.0.2.4:99");
    }
}
