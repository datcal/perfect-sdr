// SPDX-License-Identifier: MPL-2.0

//! What is in the place of the spectrum while no radio is connected: every way to get one.

use gpui::{Context, Stateful, prelude::*, px, rgb};

use crate::config;
use crate::phone::shown_address;
use crate::station::*;
use crate::theme::*;
use crate::usb;

const FIRST: &str = "Connect a radio first";

impl Station {
    /// Whether there is a radio. If not, says so and shows how to connect one.
    pub fn has_radio(&mut self) -> bool {
        if self.radios.is_empty() {
            self.say(FIRST);
            self.dialog = Some(Dialog::Radios);
        }
        !self.radios.is_empty()
    }

    /// The same for what needs a receiver.
    pub fn has_receiver(&mut self) -> bool {
        if !self.has_radio() {
            return false;
        }
        if self.receiver().is_none() {
            self.say("Add a receiver first, with New RX");
        }
        self.receiver().is_some()
    }

    /// Adds a receiver beside the selected one, or the first one in the middle of a radio.
    pub fn new_receiver(&mut self) {
        if !self.has_radio() {
            return;
        }
        let count = self.receivers.len();
        match self.receiver() {
            Some(_) => self.copy_receiver(25e3),
            None => {
                let (device, center) = (self.radios[0].device, self.radios[0].center);
                self.add_receiver(device, center);
            }
        }
        if self.receivers.len() == count {
            self.say(format!("There can be {MAX_RECEIVERS} receivers at most"));
        }
    }

    pub fn close_selected(&mut self) {
        if self.has_receiver() {
            self.close_receiver(self.selected());
        }
    }

    pub fn previous_frequency(&mut self) {
        match self.history.first().copied() {
            Some(past) => {
                if self.has_radio() {
                    self.go_back_to(past)
                }
            }
            None => self.say("You have not changed the frequency yet"),
        }
    }

    pub fn start_page(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let line = |name: String, about: String| {
            row()
                .w_full()
                .h(px(if tablet() { tight(56.0) } else { 38.0 }))
                .gap(px(10.0))
                .border_t_1()
                .border_color(rgb(hue().line))
                .child(bold(name).flex_none())
                .child(dim(about).flex_1().min_w_0().truncate())
        };
        let known: Vec<usize> = (0..ADDRESSES.len())
            .filter(|d| !self.address(*d).is_empty())
            .collect();
        let is_known = |address: &str| known.iter().any(|d| self.address(*d) == address);
        let mut rows = Vec::new();
        for (i, stick) in self.sticks.iter().enumerate() {
            let address = stick.address.clone();
            if !is_known(&address) {
                rows.push(
                    line(stick.name.clone(), "USB".into()).child(
                        button(("start stick", i), "Connect", true)
                            .on_click(Self::act(cx, move |s| s.connect_address(&address))),
                    ),
                );
            }
        }
        for &device in &known {
            let address = self.address(device);
            let stick = self.sticks.iter().find(|s| s.address == address);
            let (name, about) = match stick {
                Some(stick) => (stick.name.clone(), "USB".to_string()),
                None if usb::is_address(address) => {
                    ("RTL-SDR stick".into(), "USB, not plugged in".into())
                }
                None => ("Network radio".into(), shown_address(address)),
            };
            let change = config::host_and_port(address).map(|_| {
                let address = address.to_string();
                button(("change radio", device), "Edit", false)
                    .on_click(Self::act(cx, move |s| s.begin_change(&address)))
            });
            rows.push(
                line(name, about).children(change).child(
                    button(("start radio", device), "Connect", true)
                        .on_click(Self::act(cx, move |s| s.connect(device))),
                ),
            );
        }
        let hint = match rows.is_empty() {
            false => "",
            // It cannot reach USB sticks.
            true if crate::MOBILE => {
                "Radios are reached through the network: start rtl_tcp on the computer with the stick and add its address. You can also choose a public radio."
            }
            true => {
                "Plug in an RTL-SDR stick and it appears here. You can also add the address of a computer that runs rtl_tcp or choose a public radio."
            }
        };
        let more = [
            (
                "Add a radio",
                (|s| s.dialog = Some(Dialog::Radios)) as fn(&mut Self),
            ),
            ("Public radios", Self::show_shared),
            ("Open a recording", Self::show_recordings),
            (self.sample_label(), Self::play_sample),
        ];
        let more =
            more.map(|(label, run)| button(label, label, false).on_click(Self::act(cx, run)));
        column()
            .id("start page")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .items_center()
            .justify_center()
            .overflow_y_scroll()
            .bg(rgb(hue().panel))
            .child(
                column()
                    .w_full()
                    .max_w(px(460.0))
                    .p(px(12.0))
                    .gap(px(10.0))
                    .child(bold("No radio is connected").text_size(px(15.0)))
                    .when(!hint.is_empty(), |d| d.child(dim(hint)))
                    .child(column().children(rows))
                    .child(row().flex_wrap().gap(px(6.0)).children(more)),
            )
    }
}
