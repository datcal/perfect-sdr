// SPDX-License-Identifier: MPL-2.0

//! What a contact needs beside the waterfall of the Listen screen of a computer: the log, and below it the transmitter.
//! One hears a station, answers it and writes it down without leaving the screen.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};
use perfect_sdr_logbook::band_of;

use super::quick_log::{LINE, TYPED, short};
use super::*;
use crate::borders::{Border, Part};
use crate::own::made_as;
use crate::phone::log::{day_words, joined};
use crate::screen::mhz;
use crate::transmit::{self, LONGEST, LOWER, OTHER, REPEATER, SAME, SHIFT, SPEED, WAY};
use crate::windows::Module;

/// The parts of the Listen screen that open and close. The waterfall has the room of those that are closed.
const RECEIVER: &str = "Controls";
pub const LOG: &str = "Log part";
pub const SEND: &str = "Transmit part";

/// The waterfall is not made narrower than this for the parts beside it.
const WATERFALL: f32 = 260.0;
/// Contacts in the list of the last ones.
const LAST: usize = 40;

/// The keys that start and stop sending.
pub const SEND_KEYS: &str = if cfg!(target_os = "macos") {
    "Cmd + Enter"
} else {
    "Ctrl + Enter"
};

fn minutes(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A value as it was understood. It is no field, so it does not look like one.
fn tile(name: &'static str, value: String) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .px(px(tight(12.0)))
        .py(px(tight(6.0)))
        .rounded(px(tight(9.0)))
        .bg(rgb(hue().section))
        .child(
            dim(name)
                .text_size(px(letters(12.0)))
                .line_height(px(wide(15.0))),
        )
        .child(
            div()
                .truncate()
                .h(px(wide(20.0)))
                .text_color(rgb(hue().text_strong))
                .child(value),
        )
}

impl Station {
    /// Whether the switch of a part is on and it is no window of its own.
    fn is_wanted(&self, name: &str) -> bool {
        self.is_on(name) && !(name == SEND && self.is_out(Module::Transmit))
    }

    /// Whether receiver, waterfall and the third column fit beside each other.
    fn fits_three(&self) -> bool {
        let parts = self.extent(Part::Controls) + self.extent(Part::Beside);
        self.window.0 - RAIL - 36.0 - parts >= WATERFALL
    }

    /// Whether the receiver is shown at the left.
    pub(super) fn has_receiver_part(&self) -> bool {
        self.is_on(RECEIVER) && !self.is_out(Module::Controls)
    }

    /// Whether this part is shown at the right. In a narrow window there is only room for the receiver or these.
    pub(super) fn has_beside(&self, name: &str) -> bool {
        self.is_wanted(name) && (self.fits_three() || !self.has_receiver_part())
    }

    /// Whether the part to transmit is in front of the person.
    pub fn can_send_here(&self) -> bool {
        desk()
            && self.screen == Screen::Receive
            && self.tablet.page.is_none()
            && self.has_beside(SEND)
    }

    /// Shows a part of the Listen screen.
    pub fn open_beside(&mut self, name: &'static str) {
        let module = match name {
            RECEIVER => Some(Module::Controls),
            SEND => Some(Module::Transmit),
            _ => None,
        };
        if let Some(module) = module.filter(|m| self.is_out(*m)) {
            self.put_back(module);
        }
        if !self.is_on(name) {
            self.toggle(name);
        }
        // The receiver makes room.
        if name != RECEIVER && !self.has_beside(name) && self.is_on(RECEIVER) {
            self.toggle(RECEIVER);
        }
    }

    fn switch_beside(&mut self, name: &'static str) {
        let shown = match name {
            RECEIVER => self.has_receiver_part(),
            _ => self.has_beside(name),
        };
        if !shown {
            self.open_beside(name);
        } else if name == SEND && self.is_testing() {
            self.say("Stop the test first");
        } else {
            self.toggle(name);
        }
    }

    /// The buttons that open and close the parts, in the order in which these stand.
    pub(super) fn part_buttons(&self, words: bool, cx: &mut Context<Self>) -> Div {
        let testing = self.is_testing();
        let parts = [
            ("Receiver", "dsp", RECEIVER, self.has_receiver_part()),
            ("Log", "log", LOG, self.has_beside(LOG)),
            ("Transmit", "tx", SEND, self.has_beside(SEND)),
        ];
        let buttons = parts.map(|(label, picture, name, on)| {
            let red = name == SEND && testing;
            let color = match (red, on) {
                (true, _) => 0xffffff,
                (_, true) => hue().selected_text,
                _ => hue().text_soft,
            };
            row()
                .id(SharedString::from(format!("part {label}")))
                .flex_none()
                .justify_center()
                .h(px(tight(38.0)))
                .px(px(tight(12.0)))
                .gap(px(tight(8.0)))
                .rounded(px(tight(9.0)))
                .cursor_pointer()
                .text_color(rgb(color))
                .when(on, |d| d.bg(rgb(hue().selected)).font_weight(BOLD))
                .when(red, |d| d.bg(rgb(hue().transmit)).font_weight(BOLD))
                .child(icon(picture, wide(18.0), color))
                .when(words, |d| d.child(if red { "Recording" } else { label }))
                .on_click(Self::act(cx, move |s| s.switch_beside(name)))
        });
        row()
            .flex_none()
            .ml(px(tight(8.0)))
            .p(px(tight(3.0)))
            .gap(px(2.0))
            .rounded(px(tight(11.0)))
            .bg(rgb(hue().section))
            .children(buttons)
    }

    /// The third column: the log, and below it the transmitter.
    pub(super) fn beside(&self, cx: &mut Context<Self>) -> Option<[AnyElement; 2]> {
        let (log, send) = (self.has_beside(LOG), self.has_beside(SEND));
        if !log && !send {
            return None;
        }
        let parts = column()
            .flex_none()
            .w(px(self.extent(Part::Beside)))
            .min_h_0()
            .gap(px(8.0))
            .children(log.then(|| self.log_part(cx)))
            .children(send.then(|| self.send_part(log, cx)));
        let border = self.border(Border::Part(Part::Beside), cx);
        Some([border.into_any_element(), parts.into_any_element()])
    }

    fn log_part(&self, cx: &mut Context<Self>) -> Div {
        let typed = !self.text(LINE).trim().is_empty();
        let since = self.tablet.quick.since.filter(|_| typed);
        // In a low window the transmitter needs the place of the last contacts.
        let roomy = self.window.1 >= 780.0 || !self.has_beside(SEND);
        let head = row()
            .flex_none()
            .gap(px(8.0))
            .whitespace_nowrap()
            .child(headline("Log"))
            .children(self.info(LINE, cx))
            .children(since.map(|t| {
                dim(format!("{} UTC", &clock_at(t)[..5]))
                    .text_size(px(small()))
                    .truncate()
            }))
            .child(div().flex_1())
            .child(
                chip("quick form", "All fields", false).on_click(Self::act(cx, |s| {
                    s.show_with_receiver(Screen::Logbook);
                    s.quick_to_form();
                })),
            )
            .child(
                chip("logbook", format!("Logbook {MORE}"), false)
                    .on_click(Self::act(cx, |s| s.show_with_receiver(Screen::Logbook))),
            );
        card()
            .flex_1()
            .min_h(px(290.0))
            .child(head)
            .child(self.log_place(cx))
            .child(
                self.quick_box("Callsign you hear", 23.0, 20, cx)
                    .flex_none(),
            )
            .children(self.log_understood(cx))
            .child(self.log_buttons(cx))
            .when(roomy, |d| d.child(self.last_contacts(cx)))
    }

    /// Frequency, mode and own callsign of the next contact.
    fn log_place(&self, cx: &mut Context<Self>) -> Div {
        let place = self.quick_place().ok();
        let editing = self.editing == Some(TYPED);
        let typed = self.text(TYPED).to_string();
        let hz = match &place {
            _ if editing && !typed.is_empty() => typed,
            Some((hz, _)) => short(*hz),
            None => "Frequency".into(),
        };
        // Light when it does not follow the receiver.
        let by_hand = self.quick_by_hand();
        let digits = chip(TYPED, "", by_hand)
            .rounded_r_none()
            .pr(px(4.0))
            .when(editing, |d| {
                d.child(self.typed_place(TYPED))
                    .border_1()
                    .border_color(rgb(hue().text_strong))
            })
            .child(hz)
            .when(editing, |d| d.child(self.quick_caret(TYPED, 16.0)))
            .on_click(Self::act(cx, Self::type_frequency));
        let arrow = chip("log places", DOWN, by_hand)
            .rounded_l_none()
            .px(px(7.0));
        let arrow = self.sheet_button("log places", Sheet::LogPlaces, arrow, cx);
        let both = row().id("log place").relative().flex_none();
        let both = self.opens("log place", both.child(digits).child(arrow));
        let mode = place.map_or("FM".into(), |p| match p.1.as_str() {
            "NFM" => "FM".to_string(),
            _ => p.1,
        });
        let mode = chip("log modes", format!("{mode} {DOWN}"), false);
        let mode = self.sheet_button("log modes", Sheet::LogModes, mode, cx);
        let call = self.text("Callsign").trim().to_string();
        let own = self.has_several_callsigns().then(|| {
            let button = chip("own callsign", format!("as {call} {DOWN}"), false);
            self.list_button(crate::own::LIST, button.min_w_0().overflow_hidden(), cx)
        });
        row()
            .flex_none()
            .gap(px(6.0))
            .overflow_hidden()
            .child(both)
            .child(mode)
            .children(own)
    }

    /// Who that is, and what will be saved.
    fn log_understood(&self, cx: &mut Context<Self>) -> [Div; 2] {
        let line = self.quick_line();
        let likely = self.likely_calls(self.begun_call(&line));
        let known = column()
            .flex_none()
            .h(px(wide(42.0)))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(small()));
        let place = self.line_place(&line);
        // A callsign that is begun can already look like a whole one.
        let known = if !likely.is_empty() {
            let chips = likely.into_iter().enumerate().map(|(i, call)| {
                chip(("likely", i), call.clone(), false).on_click(Self::act(cx, move |s| {
                    s.complete_call(&call);
                    s.edit(LINE);
                }))
            });
            known.child(row().gap(px(6.0)).children(chips))
        } else if let Some(first) = line.calls.first() {
            let value = |typed: &String, known: String| match typed.is_empty() {
                true => known,
                false => typed.clone(),
            };
            let grid = value(&line.grid, self.known_as(first, |c| &c.grid));
            let far = self
                .location()
                .and_then(|home| crate::logbook::distance(&grid, home));
            let far = far.map_or(String::new(), |km| format!("{km:.0} km"));
            let known = match line.calls.len() {
                1 => {
                    let name = value(&line.name, self.known_as(first, |c| &c.name));
                    joined([name, grid, far])
                }
                n => format!("{n} contacts: {}", line.calls.join(", ")),
            };
            let new = known.is_empty() && self.met_before(first).is_none();
            known_lines(known, new).children(self.met_before(first).map(|d| d.truncate()))
        } else if !line.wrong.is_empty() {
            known.child(dim(format!("{} is no callsign yet", line.wrong)).truncate())
        } else if let (true, Ok((hz, mode))) = (line.hz.is_some() || !line.mode.is_empty(), &place)
        {
            known.child(format!("From now on {} {mode}", short(*hz)))
        } else if self.quick_by_hand() {
            known.child(dim("The frequency was typed.")).child(
                div()
                    .id("as receiver")
                    .cursor_pointer()
                    .underline()
                    .child("Take that of the receiver")
                    .on_click(Self::act(cx, |s| {
                        s.quick_from_receiver();
                        s.edit(LINE);
                    })),
            )
        } else if let Some(satellite) = self.tablet.quick.satellite {
            known.child(dim(format!("Through {satellite}"))).child(
                div()
                    .id("no satellite")
                    .cursor_pointer()
                    .underline()
                    .child("Not through the satellite")
                    .on_click(Self::act(cx, |s| {
                        s.tablet.quick.satellite = None;
                        s.edit(LINE);
                    })),
            )
        } else {
            known
                .child(dim("Callsign, reports, name, then Enter."))
                .child(dim("Such as: Q1ABC 57 59 Maria"))
        };
        let mode = place.map_or(String::new(), |p| p.1);
        let values = self.understood(&line, &mode);
        let shown = |name: &str| {
            let value = values.iter().find(|v| v.0 == name).map(|v| v.1.clone());
            value.filter(|v| !v.is_empty()).unwrap_or("\u{2013}".into())
        };
        let tiles = ["Sent", "Received", "Name"].map(|name| tile(name, shown(name)));
        [known, row().flex_none().gap(px(6.0)).children(tiles)]
    }

    fn log_buttons(&self, cx: &mut Context<Self>) -> Div {
        let fixing = !self.tablet.quick.fixing.is_empty();
        let add = match fixing {
            true => pill("quick add", "Save", true),
            false => pictured("quick add", "plus", "Log", true),
        };
        row()
            .flex_none()
            .gap(px(6.0))
            .when(fixing, |d| {
                d.child(
                    pill("quick cancel", "Cancel", false)
                        .bg(rgb(hue().button))
                        .on_click(Self::act(cx, Self::quick_clear)),
                )
            })
            .child(add.flex_1().on_click(Self::act(cx, |s| {
                s.edit(LINE);
                s.quick_add();
            })))
    }

    fn last_contacts(&self, cx: &mut Context<Self>) -> Div {
        let today = date();
        let only = self.only_logged_as();
        let first = self.first_callsign();
        let lines = self
            .contacts
            .iter()
            .enumerate()
            .filter(|(_, c)| only.is_none_or(|only| made_as(c, &first) == only))
            .take(LAST)
            .map(|(i, c)| {
                let when = match c.date == today {
                    true => c.time.clone(),
                    false => match day_words(&c.date, now()) {
                        // Without the year.
                        day if day.len() == 10 => day[5..].into(),
                        day => day,
                    },
                };
                row()
                    .id(("last contact", i))
                    .flex_none()
                    .h(px(27.0))
                    .gap(px(8.0))
                    .border_t_1()
                    .border_color(rgb(hue().line))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_size(px(small()))
                    .child(dim(when).flex_none().w(px(58.0)).truncate())
                    .child(
                        bold(c.call.clone())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(c.name.clone()))
                    .child(dim(c.band.clone()).flex_none().w(px(44.0)))
                    .on_click(Self::act(cx, move |s| {
                        s.show_with_receiver(Screen::Logbook);
                        s.contact = i;
                    }))
            })
            .collect::<Vec<_>>();
        let none = lines.is_empty();
        let list = column()
            .id("last contacts")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        column()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .gap(px(4.0))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(above("Last contacts"))
                    .when(self.can_correct_last(), |d| {
                        d.child(
                            chip("quick again", "Correct last", false)
                                .h(px(22.0))
                                .on_click(Self::act(cx, Self::quick_again)),
                        )
                    }),
            )
            .child(match none {
                true => match only {
                    Some(call) => dim(format!("None as {call} yet")),
                    None => dim("None yet"),
                }
                .into_any_element(),
                false => self.scrolls("last contacts", list, cx).into_any_element(),
            })
    }

    /// The transmitter. Whatever the state is, the large button is the last thing of it.
    fn send_part(&self, below: bool, cx: &mut Context<Self>) -> Div {
        let place = self.sending_place();
        let morse = place.mode == Mode::Cw;
        let testing = self.is_testing();
        let more = chip("sending", "\u{22ef}", false);
        let head = row()
            .flex_none()
            .gap(px(8.0))
            .child(headline("Transmit"))
            .children(self.info("Transmit tab", cx))
            .child(div().flex_1())
            .child(self.sheet_button("sending", Sheet::Sending, more, cx));
        let digits = row()
            .items_end()
            .gap(px(8.0))
            .whitespace_nowrap()
            .child(
                div()
                    .text_size(px(28.0))
                    .line_height(px(32.0))
                    .font_family(theme().numbers.clone())
                    .text_color(rgb(hue().text_strong))
                    .child(mhz(place.hz)),
            )
            .child(dim(match place.mode {
                Mode::Nfm => "FM",
                mode => mode.label(),
            }));
        let (about, allowed) = self.sending_words();
        let about = dim(about)
            .text_size(px(small()))
            .when(!allowed, |d| d.text_color(rgb(hue().transmit_text)));
        // The transponder has its own rule for the way up.
        let way = self.chooses_way().then(|| {
            let ways = Self::entries(WAY).into_iter().map(|o| (o, o));
            let chosen = Some(self.option(WAY));
            Self::segments("sending way", ways, chosen, cx, |s, o| s.send_there(o))
        });
        let field = match self.sending_way() {
            _ if way.is_none() && self.receiver().is_some() => None,
            REPEATER => {
                let usual = match transmit::usual_shift(self.sending_from()) {
                    Some(-0.6) => "\u{2212}0.6, usual on 2 m",
                    Some(-7.6) => "\u{2212}7.6, usual on 70 cm",
                    _ => "Such as \u{2212}1.6",
                };
                Some(self.named_field("Shift, MHz", SHIFT, usual, cx))
            }
            OTHER => {
                let empty = "Such as 145.500";
                Some(self.named_field("Send frequency, MHz", transmit::SEND_MHZ, empty, cx))
            }
            _ => None,
        };
        // In a low window this scrolls, and the button stays.
        let values = column()
            .id("send values")
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(8.0))
            .child(column().flex_none().child(digits).child(about))
            .children(way)
            .when(self.receiver().is_none(), |d| {
                d.child(self.mode_segments(cx))
            })
            .children(field)
            .map(|d| match morse {
                true => d.children(self.morse_lines(cx)),
                false => d.children(self.voice_lines(cx)),
            })
            .children(self.last_test().map(|(_, seconds, _)| {
                row()
                    .flex_none()
                    .gap(px(8.0))
                    .child(
                        dim(format!("Last test, {}", minutes(seconds)))
                            .flex_1()
                            .text_size(px(small())),
                    )
                    .child(
                        pictured("play", "play", "Listen", false)
                            .h(px(26.0))
                            .on_click(Self::act(cx, Self::hear_test)),
                    )
            }));
        column()
            .relative()
            .min_h(px(170.0))
            .overflow_hidden()
            .p(px(10.0))
            .gap(px(8.0))
            .rounded(px(tight(14.0)))
            .bg(rgb(hue().panel))
            .border_1()
            .border_color(rgb(match testing {
                true => hue().transmit,
                false => hue().panel,
            }))
            .when(!below, |d| d.flex_1())
            .child(head)
            .child(values)
            .child(self.send_button(morse, cx))
    }

    fn voice_lines(&self, cx: &mut Context<Self>) -> [Div; 2] {
        let gain = self.value(Slider::Microphone);
        let level = self.test_now().filter(|_| self.is_speaking()).map(|t| t.1);
        let (word, loud) = match level {
            None => ("", false),
            Some(l) if l > 1.0 => ("Too loud", true),
            Some(l) if l < 0.03 => ("Silent", false),
            Some(_) => ("Good", false),
        };
        let shown = level.map_or(0.0, |l| (20.0 * l.max(1e-4).log10() + 40.0) / 40.0);
        let shown = shown.clamp(0.0, 1.0);
        let color = if loud { hue().transmit } else { hue().slider };
        let voice = row()
            .flex_none()
            .h(px(24.0))
            .gap(px(tight(12.0)))
            .child(div().flex_none().w(px(wide(92.0))).child("Voice"))
            .child(
                div()
                    .flex_1()
                    .h(px(8.0))
                    .rounded(px(2.0))
                    .bg(rgb(hue().well))
                    .children(level.map(|_| self.meter(shown, shown, color, 8.0))),
            )
            .child(
                row()
                    .flex_none()
                    .justify_end()
                    .w(px(wide(66.0)))
                    .whitespace_nowrap()
                    .when(loud, |d| d.text_color(rgb(hue().transmit_text)))
                    .child(word),
            );
        let gain = format!("{gain:.0} %");
        [
            self.slide_row("Mic gain", Slider::Microphone, gain, cx)
                .min_h(px(26.0)),
            voice,
        ]
    }

    fn morse_lines(&self, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let text = self.named_field("Text", transmit::TEXT, "CQ CQ DE YOURCALL K", cx);
        [
            text.into_any_element(),
            self.option_segments(SPEED, cx).into_any_element(),
        ]
    }

    fn send_button(&self, morse: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let state = self.test_now();
        let (label, about) = match state {
            Some((seconds, _)) => {
                let left = self.longest_test() - seconds;
                let left = format!("{} left. Press again to stop", minutes(left));
                (format!("Recording, {}", minutes(seconds)), left)
            }
            None => (
                match morse {
                    true => "Test in Morse".into(),
                    false => "Speak a test".into(),
                },
                format!("Not on the air. {SEND_KEYS}"),
            ),
        };
        row()
            .id("send")
            .flex_none()
            .justify_center()
            .gap(px(14.0))
            .h(px(60.0))
            .rounded(px(10.0))
            .cursor_pointer()
            .bg(rgb(match state.is_some() {
                true => hue().transmit,
                false => hue().transmit_ready,
            }))
            .text_color(rgb(hue().text_strong))
            .child(icon("tx", 24.0, hue().text_strong))
            .child(
                column()
                    .whitespace_nowrap()
                    .child(bold(label).text_size(px(17.0)).line_height(px(22.0)))
                    .child(div().text_size(px(small())).child(about)),
            )
            .on_click(Self::act(cx, Self::send_or_stop))
    }

    /// What is set once.
    pub(super) fn sending_sheet(&self, cx: &mut Context<Self>) -> Div {
        let microphone = line()
            .id("microphone")
            .cursor_pointer()
            .child(self.label("Microphone", "Microphone", cx).flex_1())
            .child(
                dim(format!("{} {MORE}", self.microphone_name()))
                    .min_w_0()
                    .truncate(),
            )
            .on_click(Self::act(cx, |s| s.open_settings("Transmit")));
        let folder = line()
            .id("folder")
            .cursor_pointer()
            .border_b_0()
            .child(div().flex_1().child("Recorded tests"))
            .child(dim(MORE))
            .on_click(Self::act(cx, |s| s.open_recordings = true));
        column()
            .child(self.sheet_head("Transmit", cx))
            .child(dim(
                "Nothing goes on the air: the app records the signal you would send. Sending needs a radio that can \
                 transmit, and the app does not work with one yet.",
            ))
            .child(
                column()
                    .child(microphone)
                    .child(self.switch_row("Lower sound while speaking", LOWER, cx))
                    .child(self.option_row("Longest transmission", LONGEST, cx))
                    .child(folder),
            )
    }

    /// The band and where one sends compared to the receiver, and whether that is a place to send.
    fn sending_words(&self) -> (String, bool) {
        let hz = self.sending_place().hz;
        if let Some(verdict) = self.qo100_send() {
            return (self.sending_verdict(), verdict.is_ok());
        }
        if !transmit::is_ham(hz) {
            return ("Outside the ham bands".into(), false);
        }
        let band = band_of(hz).map_or("Ham band".into(), |b| {
            let split = b.find(|c: char| !c.is_ascii_digit() && c != '.');
            let (number, unit) = b.split_at(split.unwrap_or(b.len()));
            format!("{number} {unit}")
        });
        let apart = (hz - self.sending_from()) / 1e6;
        let relation = match self.receiver() {
            None => String::new(),
            Some(_) if apart.abs() < 1e-6 && self.option(WAY) != SAME => {
                "same as the receiver".into()
            }
            Some(_) if apart.abs() < 1e-6 => "on the receiving frequency".into(),
            Some(_) => {
                let far = format!("{:.4}", apart.abs());
                let far = far.trim_end_matches('0').trim_end_matches('.').to_string();
                let side = if apart < 0.0 { "below" } else { "above" };
                format!("{far} MHz {side} the receiver")
            }
        };
        (joined([band, relation]), true)
    }
}

fn known_lines(known: String, new: bool) -> Div {
    column()
        .flex_none()
        .h(px(wide(42.0)))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(small()))
        .child(match new {
            true => dim("First contact with this callsign"),
            false => bold(known).truncate().text_color(rgb(hue().text_strong)),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_minutes() {
        assert_eq!(minutes(7.9), "0:07");
        assert_eq!(minutes(173.0), "2:53");
        assert_eq!(minutes(-1.0), "0:00");
    }
}
