// SPDX-License-Identifier: MPL-2.0

//! To connect a radio on a phone: type its address, or touch one that was used before. Also changes such an address.

use std::net::Ipv6Addr;

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};
use perfect_sdr_engine::{Connection, full_address, spyserver, usb};
use perfect_sdr_orbit::Location;

use super::kit::*;
use super::log::day_words;
use crate::config;
use crate::shared::{self, Shared};
use crate::station::*;
use crate::theme::*;

/// The fields for a new radio.
pub const NEW: &str = "New address";
pub const PORT: &str = "New port";
const USUAL_PORT: &str = "1234";
const SPYSERVER_PORT: &str = "5555";
/// How often the address of a connected radio is noted, in seconds.
const NOTED: f64 = 600.0;

/// Address and port as one, without the usual port. The address may have a port already.
fn whole_address(address: &str, port: &str) -> String {
    let (address, port) = (address.trim(), port.trim());
    if let Some(host) = spyserver::without_scheme(address) {
        let whole = match port {
            "" => host.to_string(),
            _ if host.parse::<Ipv6Addr>().is_ok() => format!("[{host}]:{port}"),
            _ if host.contains(':') => host.to_string(),
            _ => format!("{host}:{port}"),
        };
        return format!("{}{whole}", spyserver::SCHEME);
    }
    match port {
        "" | USUAL_PORT => address.to_string(),
        _ if address.parse::<Ipv6Addr>().is_ok() => format!("[{address}]:{port}"),
        _ if address.contains(':') => address.to_string(),
        _ => format!("{address}:{port}"),
    }
}

/// With the port, so that nobody has to know the usual one.
pub fn shown_address(address: &str) -> String {
    match config::host_and_port(address) {
        Some(_) => full_address(address),
        None => address.to_string(),
    }
}

impl Station {
    fn typed_radio(&self) -> String {
        whole_address(self.text(NEW), self.text(PORT))
    }

    /// Connects what was typed. An attempt before that did not work is given up.
    pub fn connect_typed(&mut self) {
        if self.changes_radio() {
            return self.save_changed();
        }
        let address = self.typed_radio();
        if address.is_empty() {
            return self.edit(NEW);
        }
        // Nobody else uses this port, and what other programs show has no `sdr://` before it.
        let address = match config::host_and_port(&address) {
            Some((host, port)) if port == SPYSERVER_PORT && !address.contains("://") => {
                whole_address(&format!("{}{host}", spyserver::SCHEME), &port)
            }
            _ => address,
        };
        self.connect_again(&address);
    }

    // Changing an address

    /// Whether the fields are there to change a radio and not to add one.
    pub fn changes_radio(&self) -> bool {
        let open = match self.tablet.on {
            true => self.tablet.edits_radio(),
            false => self.dialog == Some(Dialog::Radios),
        };
        open && self.phone.changing.is_some()
    }

    /// Opens the fields with the address of a radio on the network.
    pub fn begin_change(&mut self, address: &str) {
        let Some((host, port)) = config::host_and_port(address) else {
            return self.say("Only a radio on the network has an address to change");
        };
        // It is kept, also if it does not answer.
        self.phone.connecting = None;
        self.phone.instead_of_samples = None;
        self.phone.changing = Some(address.to_string());
        self.texts.insert(NEW, host);
        self.texts.insert(PORT, port);
        match self.tablet.on {
            true => self.tablet.edit_radio(),
            false => self.dialog = Some(Dialog::Radios),
        }
        self.edit(NEW);
    }

    pub fn end_change(&mut self) {
        if self.phone.changing.take().is_some() {
            self.texts.insert(NEW, String::new());
            self.texts.insert(PORT, String::new());
        }
        self.editing = None;
        self.tablet.stop_editing_radio();
    }

    fn save_changed(&mut self) {
        let Some(old) = self.phone.changing.clone() else {
            return;
        };
        match self.change_address(&old, &self.typed_radio()) {
            Ok(()) => self.end_change(),
            Err(problem) => self.say(problem),
        }
    }

    /// Gives a radio on the network another address. It keeps its settings and its receivers, and is connected again if
    /// it was in use.
    pub fn change_address(&mut self, old: &str, new: &str) -> Result<(), &'static str> {
        let new = new.trim();
        if config::host_and_port(old).is_none() {
            return Err("Only a radio on the network has an address to change");
        }
        if config::host_and_port(new).is_none() {
            return Err("This is no address. Write it like 192.168.1.20 and the port like 1234");
        }
        let place =
            |s: &Self, a: &str| (0..ADDRESSES.len()).find(|d| config::is_same(s.address(*d), a));
        let used = |s: &Self, a: &str| s.config.used.iter().position(|u| config::is_same(&u.0, a));
        let (device, before) = (place(self, old), used(self, old));
        if device.is_none() && before.is_none() {
            return Err("There is no radio with this address");
        }
        if config::is_same(old, new) {
            return Ok(());
        }
        if place(self, new).is_some() || used(self, new).is_some() {
            return Err("Another radio in the list has this address already");
        }
        if let Some(before) = before {
            self.config.used[before].0 = new.to_string();
        }
        if let Some(device) = device {
            self.texts.insert(ADDRESSES[device], new.to_string());
            self.config.radios[device].address = new.to_string();
            // One that did not answer is tried again too, but not one that was stopped by hand.
            let wanted = self
                .radio(device)
                .is_some_and(|r| r.running || r.problem().is_some());
            if wanted {
                self.set_running(device, false);
                self.set_running(device, true);
            }
        }
        self.save();
        Ok(())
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
                    self.directory.open = false;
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
        if self.changes_radio() {
            return self.change_page(cx);
        }
        if self.directory.open {
            return self.shared_page(cx);
        }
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
                        Some(shown_address(self.address(device))),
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
                    .children(self.change_button(
                        ("change radio", device),
                        self.address(device),
                        cx,
                    ))
                    .child(
                        chip(("disconnect", device), "Disconnect", false)
                            .on_click(Self::act(cx, move |s| s.disconnect(device))),
                    )
                    .into_any_element(),
            );
        }
        content.push(caption("Add a radio").into_any_element());
        content.push(
            remark(
                "A network radio is a computer that runs rtl_tcp and is on the same network as this phone, or a \
                 SpyServer anywhere, whose address begins with sdr://.",
            )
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
        content.push(self.deed_line("Public radios", "On the internet", cx, Self::open_directory));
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

    pub fn open_directory(&mut self) {
        self.editing = None;
        self.directory.open = true;
        self.load_shared();
    }

    fn close_directory(&mut self) {
        self.give_up();
        self.editing = None;
        self.directory.open = false;
    }

    /// The radios that others share.
    fn shared_page(&self, cx: &mut Context<Self>) -> Div {
        let mut content = vec![
            remark(shared::ABOUT).into_any_element(),
            self.typing_line("Look for", shared::FIND, "7.1 or HF+", cx)
                .into_any_element(),
            caption(self.directory_words()).into_any_element(),
        ];
        let home = self.location();
        let found = self.shared_radios(self.text(shared::FIND));
        for (i, radio) in found.into_iter().take(shared::MOST).enumerate() {
            let address = radio.address.clone();
            let (label, about) = self.shared_words(radio, home);
            content.push(
                entry(("shared", i))
                    .cursor_default()
                    .child(two_lines(radio.name.clone(), about))
                    .child(
                        chip(("connect shared", i), label, false)
                            .on_click(Self::act(cx, move |s| s.connect_shared(&address))),
                    )
                    .into_any_element(),
            );
        }
        let list = self.rolls("shared page", div(), content, cx);
        let back =
            large_button("back", "Back", false).on_click(Self::act(cx, Self::close_directory));
        column()
            .flex_1()
            .min_h_0()
            .child(self.with_foot(list, [back], cx))
    }

    /// The button beside a radio of the list and what is said about it. The one that is tried tells how it goes.
    pub fn shared_words(&self, radio: &Shared, home: Option<Location>) -> (&'static str, String) {
        let tried = self
            .phone
            .connecting
            .filter(|d| config::is_same(self.address(*d), &radio.address));
        match tried.and_then(|_| self.attempt()) {
            Some(None) => ("Connecting", radio.about(home)),
            Some(Some(problem)) => ("Try again", problem),
            None => ("Connect", radio.about(home)),
        }
    }

    /// The same fields for a radio that is there already.
    fn change_page(&self, cx: &mut Context<Self>) -> Div {
        let content = vec![
            caption("Change the address").into_any_element(),
            self.address_box(false, cx).into_any_element(),
            self.typing_line("Port", PORT, USUAL_PORT, cx)
                .into_any_element(),
            remark("The radio keeps its settings. If it is in use, it is connected again.")
                .into_any_element(),
        ];
        let list = self.rolls("change page", div(), content, cx);
        let cancel =
            large_button("cancel", "Cancel", false).on_click(Self::act(cx, Self::end_change));
        let save = large_button("save", "Save", true).on_click(Self::act(cx, Self::save_changed));
        column()
            .flex_1()
            .min_h_0()
            .child(self.with_foot(list, [cancel, save], cx))
    }

    /// Only radios on the network have an address to change.
    fn change_button(
        &self,
        id: (&'static str, usize),
        address: &str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        config::host_and_port(address)?;
        let address = address.to_string();
        Some(
            row()
                .id(id)
                .flex_none()
                .justify_center()
                .size(px(HIGH))
                .cursor_pointer()
                .child(icon("edit", 19.0, hue().text_dim))
                .on_click(Self::act(cx, move |s| s.begin_change(&address))),
        )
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
                false => shown_address(&address),
            };
            entry(("used", i))
                .cursor_default()
                .child(two_lines(name, about))
                .children(self.change_button(("change", i), &address, cx))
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
        assert_eq!(whole_address("fd00::1", "7373"), "[fd00::1]:7373");
        assert_eq!(whole_address("sdr://192.0.2.4", ""), "sdr://192.0.2.4");
        assert_eq!(
            whole_address("SDR://192.0.2.4", "1234"),
            "sdr://192.0.2.4:1234"
        );
        assert_eq!(whole_address("sdr://fd00::1", "99"), "sdr://[fd00::1]:99");
        assert_eq!(whole_address("sdr://a:99", "5555"), "sdr://a:99");
    }

    #[test]
    fn a_spyserver_can_be_changed_and_stays_one() {
        for address in ["sdr://192.0.2.4:99", "sdr://[fd00::1]:5555"] {
            let (host, port) = config::host_and_port(address).unwrap();
            assert_eq!(whole_address(&host, &port), address);
        }
        assert_eq!(config::host_and_port("http://radio.local:8901/"), None);
    }
}
