// SPDX-License-Identifier: MPL-2.0

//! The two tools around a frequency: pictures that are received, and a test of what one would send.

use gpui::{AnyElement, Context, SharedString, div, prelude::*, px, relative, rgb};

use super::Page;
use super::kit::*;
use crate::ribbon::PICTURES;
use crate::screen::mhz;
use crate::sstv::{MODES, fitted, name, time_label};
use crate::station::*;
use crate::theme::*;
use crate::transmit::{SPEED, TEXT};

/// Height of a picture for its width.
const SHAPE: f32 = 0.775;

impl Station {
    /// The frequency of the receiver, with the name it is saved under.
    fn tuned_words(&self) -> String {
        let Some(rx) = self.receiver() else {
            return "No radio".into();
        };
        let hz = rx.frequency + self.shown_offset(rx);
        let known = self
            .memories
            .iter()
            .find(|m| (m.frequency - hz).abs() < 500.0);
        match known {
            Some(memory) => format!("{}, {}", mhz(hz), memory.name),
            None => format!("{} {}", mhz(hz), rx.mode.label()),
        }
    }

    pub fn pictures_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let lies = area.0 > area.1;
        // On its side the picture stands beside everything else.
        let wide = match lies {
            true => ((area.1 - 62.0) / SHAPE).min(area.0 * 0.5),
            false => area.0,
        };
        let share = cfg!(target_os = "ios")
            .then(|| flat("share", "Share").on_click(Self::act(cx, Self::share_picture)));
        let title = self.small_title("SSTV pictures", share, cx);
        let shown = self.shown_picture();
        let picture = div()
            .relative()
            .flex_none()
            .w(px(wide))
            .h(px(wide * SHAPE))
            .overflow_hidden()
            .bg(rgb(hue().well))
            .child(shown.picture);
        let progress = div().flex_none().h(px(3.0)).bg(rgb(hue().well)).child(
            div()
                .h_full()
                .w(relative(shown.progress))
                .bg(rgb(hue().accent)),
        );
        let state = match shown.lines.is_empty() {
            true => shown.title,
            false => format!("{}, {}", shown.title, shown.lines.to_lowercase()),
        };
        let mode = MODES[self.choice("Picture mode")];
        let picture = column().flex_none().child(picture).child(progress);
        let mut content = vec![
            column()
                .flex_none()
                .px(px(SIDES))
                .pt(px(11.0))
                .pb(px(4.0))
                .child(div().child(state))
                .child(dim(shown.note).text_size(px(14.0)))
                .into_any_element(),
            self.page_line("Frequency", self.tuned_words(), Page::PictureTune, cx),
            self.page_line("Picture mode", mode, Page::PictureMode, cx),
            self.deed_line("Write a contact", "", cx, |s| {
                s.show_with_receiver(Screen::Logbook);
                s.edit("Call");
            }),
            caption("Saved pictures").into_any_element(),
        ];
        let room = if lies { area.0 - wide } else { area.0 };
        content.push(self.saved_pictures_grid(room, cx));
        let done = self.is_picture_saved();
        let label = if done { "Saved" } else { "Save picture" };
        let save = large_button("save picture", label, !done).on_click(Self::act(cx, move |s| {
            if !done {
                s.save_this_picture();
            }
        }));
        if !lies {
            content.insert(0, picture.into_any_element());
            let page = self.rolls("pictures", title, content, cx);
            return self.with_foot(page, [save], cx);
        }
        let list = self.rolls("pictures", div(), content, cx);
        let list = self.with_foot(list, [save], cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(
                row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(picture)
                    .child(list),
            )
            .into_any_element()
    }

    fn saved_pictures_grid(&self, room: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.pictures.saved.is_empty() {
            return remark("None yet. Every picture that is received is kept here.")
                .into_any_element();
        }
        let today = date();
        let wide = (room - 24.0 - 16.0) / 3.0;
        let all = self.pictures.saved.iter().map(|saved| {
            let path = saved.path.clone();
            let open = self.pictures.open.as_ref().is_some_and(|o| o.0 == path);
            let color = if open {
                hue().text_strong
            } else {
                hue().text_dim
            };
            column()
                .id(SharedString::from(format!("saved {}", name(&path))))
                .flex_none()
                .w(px(wide))
                .cursor_pointer()
                .child(
                    div()
                        .w_full()
                        .h(px(wide * SHAPE))
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .bg(rgb(hue().well))
                        .when(open, |d| d.border_2().border_color(rgb(hue().text_strong)))
                        .children(saved.image.clone().map(fitted)),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(color))
                        .child(time_label(name(&saved.path), &today)),
                )
                // The open one again shows what is received.
                .on_click(Self::act(cx, move |s| {
                    s.pictures.wanted = Some((!open).then(|| path.clone()));
                    s.scroll_up("pictures");
                }))
        });
        row()
            .flex_none()
            .flex_wrap()
            .items_start()
            .px(px(12.0))
            .gap(px(8.0))
            .children(all.collect::<Vec<_>>())
            .into_any_element()
    }

    fn share_picture(&mut self) {
        match self.picture_to_share() {
            Ok(path) => self.share(&path),
            Err(_) if self.current().is_some_and(Radio::is_sample) => {
                self.say("The sample picture cannot be shared")
            }
            Err(e) => self.say(e),
        }
    }

    /// Gives a file to another app or person.
    pub fn share(&mut self, path: &std::path::Path) {
        #[cfg(target_os = "ios")]
        if let Err(e) = crate::ios::share(path) {
            self.say(e);
        }
        #[cfg(not(target_os = "ios"))]
        self.say(format!("The file is {}", path.display()));
    }

    /// Where pictures are sent, and everything about the receiver.
    pub fn picture_tune(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Frequency", None, cx);
        let mut content = vec![caption("Where pictures are sent").into_any_element()];
        let tuned = self.receiver().map(|r| r.frequency);
        content.extend(PICTURES.iter().map(|(place, megahertz, mode)| {
            let (hz, mode) = ((megahertz * 1e6).round(), *mode);
            let on = tuned.is_some_and(|f| (f - hz).abs() < 500.0);
            let about = format!("{} MHz {}", mhz(hz), mode.label());
            Self::tick_line(*place, *place, about, on)
                .on_click(Self::act(cx, move |s| match s.has_radio() {
                    true => s.jump_with(hz, mode),
                    false => s.say("Connect a radio first"),
                }))
                .into_any_element()
        }));
        content.push(caption("Another one").into_any_element());
        content.push(self.deed_line("Type a frequency", self.tuned_words(), cx, Self::type_here));
        content.push(self.mode_strip(cx));
        content.push(self.page_line("Spectrum", "", Page::Signal, cx));
        content.push(self.switch_line("Record the sound", RECORDINGS[0], cx));
        content.extend(self.which_receiver(cx));
        self.rolls("picture tune", title, content, cx)
    }

    /// Opens the keys for the receiver of this screen.
    fn type_here(&mut self) {
        match self.receiver() {
            Some(_) => self.open_keys(self.selected()),
            None => self.say("Connect a radio first"),
        }
    }

    fn mode_strip(&self, cx: &mut Context<Self>) -> AnyElement {
        let mode = self.receiver().map(|r| r.mode).or(self.test_mode());
        let chips = Mode::ALL.map(|m| {
            chip(m.label(), m.label(), mode == Some(m))
                .on_click(Self::act(cx, move |s| s.set_mode(m)))
        });
        column()
            .flex_none()
            .pt(px(9.0))
            .pb(px(6.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(div().px(px(SIDES)).child(self.label("Mode", "Mode", cx)))
            .child(strip("modes", chips))
            .into_any_element()
    }

    pub fn picture_mode_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Picture mode", None, cx);
        let chosen = self.choice("Picture mode");
        let content = MODES.iter().enumerate().map(|(i, mode)| {
            let about = match i {
                0 => "Finds out by itself which one is sent",
                _ => "",
            };
            Self::tick_line(*mode, *mode, about, i == chosen)
                .on_click(Self::act(cx, move |s| {
                    s.set_choice("Picture mode", i);
                    s.go_back();
                }))
                .into_any_element()
        });
        let content: Vec<_> = content.collect();
        self.rolls("picture mode", title, content, cx)
    }

    pub fn test_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Test transmitter", None, cx);
        let morse = self.phone.morse;
        let place = self.sending_place();
        let kinds = [("Voice", false), ("Morse", true)].map(|(name, kind)| {
            chip(name, name, morse == kind).on_click(Self::act(cx, move |s| s.phone.morse = kind))
        });
        let frequency = column()
            .id("test frequency")
            .flex_none()
            .px(px(SIDES))
            .pt(px(12.0))
            .pb(px(6.0))
            .cursor_pointer()
            .child(
                div()
                    .text_size(px(38.0))
                    .line_height(px(46.0))
                    .text_color(rgb(hue().text_strong))
                    .child(mhz(place.hz)),
            )
            .child(dim(format!("MHz, {}", self.sending_verdict())))
            .on_click(Self::act(cx, Self::type_here));
        let mut content = vec![
            segments(kinds).into_any_element(),
            card()
                .mt(px(4.0))
                .child(dim(
                    "Nothing goes on the air. The test is recorded, so you can hear how you would sound.",
                ))
                .into_any_element(),
            frequency.into_any_element(),
            self.mode_strip(cx),
        ];
        let (label, hint, level) = self.speak_words();
        if morse {
            content.push(
                self.typing_line("Text", TEXT, "CQ CQ DE YOURCALL K", cx)
                    .into_any_element(),
            );
            content.push(self.option_line("Morse speed", SPEED, cx));
        } else {
            content.push(
                self.deed_line("Microphone", self.microphone_name(), cx, |s| {
                    s.open_settings("Transmit")
                }),
            );
            let gain = format!("{:.0} %", self.value(Slider::Microphone));
            content.push(self.sheet_slider("Mic gain", Slider::Microphone, gain, cx));
            if self.is_speaking() {
                content.push(
                    column()
                        .flex_none()
                        .px(px(SIDES))
                        .gap(px(8.0))
                        .child(self.speak_meter(level))
                        .child(dim(hint))
                        .into_any_element(),
                );
            }
        }
        content.push(caption("Last test").into_any_element());
        content.push(match &self.tests.last {
            Some((_, seconds, place)) => {
                let about = format!("{} MHz {}", mhz(place.hz), place.mode.label());
                let long = format!("{seconds:.0} s");
                entry("last test")
                    .child(two_lines(long, about))
                    .child(
                        chip("play test", "Play", false).on_click(Self::act(cx, Self::hear_test)),
                    )
                    .on_click(Self::act(cx, Self::hear_test))
                    .into_any_element()
            }
            None => remark("None yet").into_any_element(),
        });
        if self.tests.last.is_some() {
            content.push(self.page_line("Spectrum of the test", "", Page::Signal, cx));
        }
        content.push(self.deed_line("All recordings", "", cx, Self::show_recordings));
        content.extend(self.which_receiver(cx));
        content.push(
            remark("Sending on the air needs a radio that can transmit, such as a Pluto+. The app does not work with one yet.")
                .into_any_element(),
        );
        let page = self.rolls("test", title, content, cx);
        let foot = match morse {
            true => large_button("make morse", "Make the signal", true)
                .on_click(Self::act(cx, Self::send_morse)),
            false => {
                let color = match self.is_speaking() {
                    true => hue().transmit,
                    false => hue().transmit_ready,
                };
                div()
                    .id("speak")
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .h(px(68.0))
                    .rounded(px(12.0))
                    .bg(rgb(color))
                    .text_color(rgb(hue().text_strong))
                    .text_size(px(19.0))
                    .font_weight(MEDIUM)
                    .cursor_pointer()
                    .child(label)
                    .on_click(Self::act(cx, Self::toggle_speaking))
            }
        };
        self.with_foot(page, [foot], cx)
    }
}
