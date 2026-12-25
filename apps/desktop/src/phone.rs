// SPDX-License-Identifier: MPL-2.0

//! The layout for a phone: one screen at a time, chosen at the bottom, and of each screen one part at a time.
//!
//! The parts are the same as everywhere else, drawn as if each had a window of its own. Only the Receive screen, the list
//! under "More" and the frame around them are made here. Whether the window is that of a phone follows from its size.

use std::collections::HashMap;

use gpui::{
    AnyElement, Context, Div, Edges, MouseButton, MouseDownEvent, Pixels, SharedString, Size,
    Stateful, div, prelude::*, px, relative, rgb, rgba,
};

use crate::choice::At;
use crate::ribbon;
use crate::station::*;
use crate::theme::*;
use crate::windows::{Inside, Module};

/// The shorter side of a phone is shorter than this, that of an iPad or a window on a computer is not.
const WIDEST: f32 = 500.0;
/// Height of the bar with the screens, and its width when the phone lies on its side.
const BAR: f32 = 58.0;
const SIDE: f32 = 78.0;
/// Height of the line that says which screen it is.
const TITLE: f32 = 48.0;
/// Receivers that are shown at once.
const LINES: f32 = 3.0;

#[derive(Default)]
pub struct Phone {
    pub on: bool,
    page: Page,
    /// The part of each screen that was open last.
    parts: HashMap<Screen, Part>,
    /// The controls of the receiver lie over the Receive screen.
    controls: bool,
    /// The keys for a frequency lie over the screen.
    keys: bool,
    /// The keyboard leaves so little of a phone on its side that only the field and what is around it have room.
    cramped: bool,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Screen,
    /// Everything that is in the ribbon on a larger screen.
    Functions,
    Memories,
    More,
}

/// What a screen shows at a time.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Of(Module),
    /// The spectrum of the radio this screen works with.
    Signal,
    Contacts,
    NewContact,
}

impl Part {
    fn label(self) -> &'static str {
        match self {
            Part::Of(Module::Map | Module::ContactMap | Module::PropagationMap) => "Map",
            Part::Of(Module::Panorama) => "Whole band",
            Part::Of(Module::Found) => "Found",
            Part::Of(Module::ScanControls) => "Controls",
            Part::Of(Module::Broadcast) => "Broadcast",
            Part::Of(Module::Magnetic) => "Magnetic",
            Part::Of(module) => module.title(),
            Part::Signal => "Signal",
            Part::Contacts => "Contacts",
            Part::NewContact => "New contact",
        }
    }
}

/// The parts of a screen, the most important one first.
fn parts(screen: Screen, qo100: bool) -> &'static [Part] {
    use Module::*;
    use Part::*;
    match screen {
        Screen::Receive => &[Signal],
        Screen::Satellites if qo100 => &[Of(CloseUp), Of(Talk), Of(Beacon), Of(Dish), Signal],
        Screen::Satellites => &[Of(Passes), Of(Map), Of(Frequencies), Signal],
        Screen::Propagation => &[
            Of(PropagationMap),
            Of(Bands),
            Of(Beacons),
            Of(Broadcast),
            Of(Magnetic),
        ],
        Screen::Scan => &[Of(Panorama), Of(Found), Of(ScanControls)],
        Screen::Sstv => &[Of(Picture), Signal],
        Screen::Logbook => &[Contacts, NewContact, Of(Card), Of(ContactMap)],
        Screen::Transmit => &[Of(Transmit), Signal],
    }
}

/// Whether a window of this size is that of a phone.
pub fn is_phone(size: Size<Pixels>) -> bool {
    size.width.min(size.height) < px(WIDEST)
}

/// The screens in the bar at the bottom. The others are under "More".
const BAR_SCREENS: [(Screen, &str); 4] = [
    (Screen::Receive, "rx"),
    (Screen::Satellites, "sat"),
    (Screen::Logbook, "log"),
    (Screen::Transmit, "tx"),
];

impl Station {
    /// Another screen was opened, or something on it was tuned: what lay over it closes.
    pub fn leave_page(&mut self) {
        self.phone.page = Page::Screen;
        self.close_keys();
    }

    /// Opens the keys to type a frequency for this receiver.
    pub fn open_keys(&mut self, index: usize) {
        if index != self.selected() && index < self.receivers.len() {
            self.select(index);
        }
        self.entry.clear();
        self.phone.keys = true;
    }

    fn close_keys(&mut self) {
        self.phone.keys = false;
        self.entry.clear();
    }

    fn type_digit(&mut self, key: char) {
        match key {
            ERASE => {
                self.entry.pop();
            }
            _ if self.entry.len() >= 10 => {}
            '.' if self.entry.contains('.') => {}
            '.' if self.entry.is_empty() => self.entry.push_str("0."),
            _ => self.entry.push(key),
        }
    }

    /// Tunes to what was typed, in this unit.
    fn tune_typed(&mut self, unit: f64) {
        if let Ok(number) = self.entry.parse::<f64>() {
            self.close_keys();
            self.jump(number * unit);
        }
    }

    /// Before a field is typed into: opens the part it is in.
    pub fn show_field(&mut self, field: &str) {
        if self.phone.on && self.screen == Screen::Logbook && FORM.contains(&field) {
            self.leave_page();
            self.phone.parts.insert(self.screen, Part::NewContact);
        }
    }

    pub fn show_card(&mut self) {
        let part = Part::Of(Module::Card);
        self.phone.parts.insert(Screen::Logbook, part);
    }

    /// Switches that show a part of the window on a larger screen open it here. Returns whether it was one.
    pub fn open_part(&mut self, name: &str) -> bool {
        if !self.phone.on {
            return false;
        }
        match name {
            "Memories" => self.phone.page = Page::Memories,
            "Controls" => (self.phone.page, self.phone.controls) = (Page::Screen, true),
            _ => return false,
        }
        true
    }

    fn open_page(&mut self, page: Page) {
        self.show(self.screen);
        self.phone.page = page;
    }

    fn part_shown(&self) -> Part {
        let parts = parts(self.screen, self.shows_qo100());
        let last = self.phone.parts.get(&self.screen);
        let last = last.filter(|p| parts.contains(p)).copied();
        last.unwrap_or(parts[0])
    }

    /// Everything between the edges of the screen that are left free by `insets`.
    pub fn phone_screen(
        &mut self,
        insets: Edges<Pixels>,
        typing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (width, height) = self.window;
        let lies = width > height;
        self.phone.cramped = typing && lies;
        // The keyboard needs the place, and whoever types stays here.
        let bar = (!typing).then(|| self.screen_bar(lies, cx));
        let taken = if typing { 0.0 } else { either_side(lies) };
        let area = match lies {
            true => (width - taken, height),
            false => (width, height - taken),
        };
        // There the message lies over the waterfall, not over the buttons.
        let signal = self.phone.page == Page::Screen && self.screen == Screen::Receive;
        let content = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(match self.phone.page {
                Page::Screen if self.screen == Screen::Receive => self.receive_page(area, cx),
                Page::Screen => self.screen_page(area, cx),
                Page::Functions => self.functions_page(cx),
                Page::Memories => self.memories_page(area, cx),
                Page::More => self.more_page(cx),
            })
            .children((!signal).then(|| self.message()).flatten());
        let sheet = self.phone.controls && self.phone.page == Page::Screen;
        let sheet = match self.phone.keys && self.receiver().is_some() {
            true => Some(self.key_sheet(insets, lies, cx)),
            false => {
                (sheet && self.screen == Screen::Receive).then(|| self.control_sheet(insets, cx))
            }
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .when(!lies, |d| d.flex_col())
            .pl(insets.left)
            .pr(insets.right)
            .map(|d| match lies {
                true => d.children(bar).child(content),
                false => d.child(content).children(bar),
            })
            .children(sheet)
            .into_any_element()
    }

    fn screen_bar(&self, lies: bool, cx: &mut Context<Self>) -> Div {
        let page = self.phone.page;
        let home = |screen: Screen| BAR_SCREENS.iter().any(|s| s.0 == screen);
        let more = matches!(page, Page::More | Page::Memories) || !home(self.screen);
        let entry = |id: &'static str, picture: &'static str, on: bool| {
            let color = match on {
                true => hue().text_strong,
                false => hue().text_dim,
            };
            column()
                .id(id)
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .text_size(px(12.0))
                .line_height(px(14.0))
                .text_color(rgb(color))
                .when(on, |d| d.bg(rgb(hue().header)))
                .cursor_pointer()
                .child(icon(picture, 22.0, color))
                .child(id)
        };
        let screens = BAR_SCREENS.map(|(screen, picture)| {
            entry(screen.label(), picture, !more && screen == self.screen)
                .on_click(Self::act(cx, move |s| s.show(screen)))
        });
        div()
            .flex()
            .flex_none()
            .bg(rgb(hue().background))
            .border_color(rgb(hue().edge))
            .when(lies, |d| d.flex_col().w(px(SIDE)).border_r_1())
            .when(!lies, |d| d.h(px(BAR)).border_t_1())
            .children(screens)
            .child(entry("More", "more", more).on_click(Self::act(cx, |s| s.open_page(Page::More))))
    }

    /// What was just done or went wrong. The status bar says it on a larger screen.
    fn message(&self) -> Option<Div> {
        let text = self.notice.as_ref().map(|n| crate::files::short(&n.0));
        let text = text.or_else(|| self.audio_error.clone());
        let problem = || Some(self.current()?.problem()?.to_string());
        let text = text.or_else(|| problem().filter(|_| self.screen == Screen::Receive))?;
        Some(
            div()
                .absolute()
                .bottom(px(8.0))
                .left(px(8.0))
                .right(px(8.0))
                .px(px(12.0))
                .py(px(9.0))
                .bg(rgb(hue().popup))
                .border_1()
                .border_color(rgb(hue().edge))
                .child(text),
        )
    }

    /// The line above everything but the Receive screen.
    fn title_line(
        &self,
        title: impl Into<SharedString>,
        back: Option<Page>,
        functions: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .flex_none()
            .h(px(TITLE))
            .pl(px(if back.is_some() { 0.0 } else { 12.0 }))
            .bg(rgb(hue().header))
            .children(back.map(|page| {
                back_button("page back").on_click(Self::act(cx, move |s| s.open_page(page)))
            }))
            .child(
                bold(title)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(17.0)),
            )
            .when(functions, |d| {
                d.child(
                    flat("functions", "Functions")
                        .on_click(Self::act(cx, |s| s.open_page(Page::Functions))),
                )
            })
    }

    /// Tabs side by side. They can be moved with the finger if there is no room for all.
    fn strip<T: Copy + PartialEq + 'static>(
        id: &'static str,
        tabs: impl Iterator<Item = (T, &'static str)>,
        open: T,
        cx: &mut Context<Self>,
        choose: fn(&mut Self, T),
    ) -> Stateful<Div> {
        let tabs: Vec<_> = tabs
            .map(|(tab, label)| {
                let on = tab == open;
                row()
                    .id(label)
                    .flex_none()
                    .flex_grow(1.0)
                    .justify_center()
                    .h_full()
                    .px(px(11.0))
                    .pt(px(2.0))
                    .border_b_2()
                    .border_color(rgb(if on { hue().accent } else { hue().panel }))
                    .text_color(rgb(if on {
                        hue().text_strong
                    } else {
                        hue().text_dim
                    }))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .child(label)
                    .on_click(Self::act(cx, move |s| choose(s, tab)))
            })
            .collect();
        row()
            .id(id)
            .flex_none()
            .h(px(tap(28.0)))
            .overflow_x_scroll()
            .bg(rgb(hue().panel))
            .children(tabs)
    }

    /// Any screen but Receive: its name, its parts and one of them.
    fn screen_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let shown = self.part_shown();
        let all = parts(self.screen, self.shows_qo100());
        let back = BAR_SCREENS.iter().all(|s| s.0 != self.screen);
        let title = self.title_line(self.screen.label(), back.then_some(Page::More), true, cx);
        let tabs = all.iter().map(|p| (*p, p.label()));
        let strip = Self::strip("parts", tabs, shown, cx, |s, part| {
            s.phone.parts.insert(s.screen, part);
        });
        let listens = match shown {
            Part::Of(module) => module.follows_receiver(),
            Part::Signal => true,
            Part::Contacts | Part::NewContact => false,
        };
        let choice = (listens && self.receivers.len() > 1).then(|| self.receiver_choice(cx));
        let lines = if choice.is_some() { 2.0 } else { 1.0 };
        let above = !self.phone.cramped;
        let taken = if above {
            TITLE + lines * tap(28.0)
        } else {
            0.0
        };
        let area = (area.0, area.1 - taken);
        let content = match shown {
            Part::Of(module) => self.part_page(module, area, cx),
            Part::Signal => self.signal_page(area, cx),
            Part::Contacts => self.contact_list(cx).min_h_0().into_any_element(),
            Part::NewContact => self
                .scrolls(
                    "new contact",
                    div()
                        .id("new contact")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .bg(rgb(hue().panel))
                        .child(self.new_contact(cx)),
                    cx,
                )
                .into_any_element(),
        };
        column()
            .flex_1()
            .min_h_0()
            .when(above, |d| {
                let choice = choice.map(|c| row().flex_none().h(px(tap(28.0))).child(c));
                d.child(title).child(strip).children(choice)
            })
            .child(column().flex_1().min_h_0().child(content))
            .into_any_element()
    }

    /// A part as in a window of its own, of this size.
    fn part_page(
        &mut self,
        module: Module,
        area: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inside = Inside { module, bare: true };
        let content = self.within_area(inside, area, |s| s.part_content(module, cx));
        row()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .bg(rgb(hue().panel))
            .child(content)
            .into_any_element()
    }

    /// Spectrum and waterfall of the radio this screen works with.
    fn signal_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let Some(device) = self.current().map(|r| r.device) else {
            let page = self.start_page(cx).into_any_element();
            return column().flex_1().min_h_0().child(page).into_any_element();
        };
        let inside = Inside {
            module: Module::Radio(device),
            bare: true,
        };
        let head = self.signal_head(device, cx);
        // Not the screen of the part, which is always Receive.
        let screen = self.screen;
        let pane = self.within_area(inside, area, |s| {
            s.at(At::On(screen), |s| {
                let radio = s.radio(device)?;
                Some(s.pane(radio, true, cx).into_any_element())
            })
        });
        column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .children(head)
            .children(pane)
            .into_any_element()
    }

    /// Above the spectrum: what the radio does, how much of the band is shown, and the switch of the radio.
    fn signal_head(&self, device: usize, cx: &mut Context<Self>) -> Option<Div> {
        let radio = self.radio(device)?;
        let info = match self.recorded(device) {
            Some(text) => text.to_string(),
            // The message over the picture says why.
            None if radio.problem().is_some() => "Not connected".into(),
            None => radio.info(),
        };
        let running = radio.running;
        Some(
            row()
                .flex_none()
                .h(px(tap(26.0)))
                .pl(px(12.0))
                .bg(rgb(hue().header))
                .whitespace_nowrap()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(hue().text_soft))
                        .child(info),
                )
                .children(self.past_label(radio, cx))
                .children(self.info("Spectrum window", cx))
                .child(
                    flat("wider", "\u{2212}")
                        .min_w(px(44.0))
                        .justify_center()
                        .on_click(Self::act(cx, move |s| s.zoom(device, 1))),
                )
                .child(
                    row()
                        .justify_center()
                        .min_w(px(66.0))
                        .child(crate::screen::khz(radio.span)),
                )
                .child(
                    flat("narrower", "+")
                        .min_w(px(44.0))
                        .justify_center()
                        .on_click(Self::act(cx, move |s| s.zoom(device, -1))),
                )
                .child(
                    flat("run", if running { "Stop" } else { "Start" })
                        .on_click(Self::act(cx, move |s| s.set_running(device, !running))),
                )
                .when(self.is_alone() && self.screen == Screen::Receive, |d| {
                    d.child(self.radios_button(cx))
                }),
        )
    }

    /// The Receive screen as it was designed for a phone. Lying on its side, the controls are beside the spectrum.
    fn receive_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let lies = area.0 > area.1;
        let beside = (area.0 * 0.46).clamp(330.0, 400.0);
        let signal_width = if lies { area.0 - beside } else { area.0 };
        let signal = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.signal_page((signal_width, area.1), cx))
            .children(self.message());
        let radios = (!self.is_alone()).then(|| self.radio_tabs(cx));
        let frequency = self.frequency_box(if lies { beside } else { area.0 }, cx);
        let receivers = self.receiver_lines(cx);
        let buttons = self
            .receiver()
            .is_some()
            .then(|| self.receive_buttons(cx).into_any_element());
        if lies {
            return row()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .child(signal)
                .child(
                    column()
                        .id("beside")
                        .flex_none()
                        .w(px(beside))
                        .min_h_0()
                        .overflow_y_scroll()
                        .bg(rgb(hue().panel))
                        .border_l_1()
                        .border_color(rgb(hue().edge))
                        .children(radios)
                        .children(frequency)
                        .children(buttons)
                        .children(receivers),
                )
                .into_any_element();
        }
        column()
            .flex_1()
            .min_h_0()
            .children(radios)
            .children(frequency)
            .child(signal)
            .children(receivers)
            .children(buttons)
            .into_any_element()
    }

    /// Whether there is one radio that is listened to, held upright. Then there is nothing to choose, and the picture gets
    /// the place of the tabs.
    fn is_alone(&self) -> bool {
        self.radios.len() == 1 && self.current().is_some() && self.window.0 < self.window.1
    }

    fn radios_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        flat("radios", "Radios")
            .flex_none()
            .on_click(Self::act(cx, |s| s.dialog = Some(Dialog::Radios)))
    }

    /// The connected radios. Touching one goes on with a receiver of it.
    fn radio_tabs(&self, cx: &mut Context<Self>) -> Div {
        let current = self.current().map(|r| r.device);
        let tabs = self.radios.iter().map(|radio| {
            let device = radio.device;
            let on = current == Some(device);
            row()
                .id(("radio tab", device))
                .min_w_0()
                .h_full()
                .gap(px(8.0))
                .px(px(13.0))
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(hue().panel)))
                .child(square(radio.color(), 11.0))
                .child(div().min_w_0().truncate().child(radio.name()))
                .on_click(Self::act(cx, move |s| {
                    if let Err(e) = s.select_radio(device) {
                        s.say(e);
                    }
                }))
        });
        let tabs: Vec<_> = tabs.collect();
        row()
            .flex_none()
            .h(px(44.0))
            .bg(rgb(hue().background))
            .whitespace_nowrap()
            .children(tabs)
            .child(div().flex_1())
            .child(self.radios_button(cx))
            .children(self.info("Radios", cx))
    }

    /// The large frequency, mode, width and level.
    fn frequency_box(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let (rx, radio) = (self.receiver()?, self.current()?);
        let level = self.level(rx);
        let unit = if radio.is_sample() { "dBm" } else { "dB" };
        let strength = match level {
            Some((db, _)) => format!("{db:.0} {unit}").replace('-', "\u{2212}"),
            None if radio.running => "Elsewhere".into(),
            None => "Stopped".into(),
        };
        // Nine digits of 24 and two gaps, or up to two digits more.
        let digits = match rx.received() {
            hz if hz >= 1e10 => 288.0,
            hz if hz >= 1e9 => 262.0,
            _ => 234.0,
        };
        let scale = ((width - 24.0 - 72.0) / digits).clamp(0.8, 1.4);
        Some(
            column()
                .flex_none()
                .px(px(12.0))
                .pb(px(5.0))
                .bg(rgb(hue().panel))
                .whitespace_nowrap()
                .child(
                    row()
                        .justify_between()
                        .child(self.digits(self.selected(), scale, cx).flex_none())
                        .child(
                            column()
                                .items_end()
                                .child(bold(rx.mode.label()))
                                .child(dim(format!("{} kHz", rx.width))),
                        ),
                )
                .child(
                    row()
                        .items_start()
                        .gap(px(8.0))
                        .child(div().flex_1().min_w_0().child(self.signal_meter(
                            self.fraction(level),
                            rx.peak,
                            radio.color(),
                        )))
                        .child(
                            row()
                                .flex_none()
                                .justify_end()
                                .w(px(66.0))
                                .text_color(rgb(hue().text_soft))
                                .child(strength),
                        ),
                ),
        )
    }

    fn receiver_lines(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        // A single one is what the rest of the screen shows.
        if self.receivers.len() < 2 {
            return None;
        }
        let lines: Vec<_> = self
            .receivers
            .iter()
            .enumerate()
            .filter_map(|(i, rx)| Some((i, rx, self.radio(rx.device)?)))
            .map(|(i, rx, radio)| {
                let number = row()
                    .justify_center()
                    .flex_none()
                    .size(px(20.0))
                    .bg(rgb(radio.color()))
                    .text_color(rgb(hue().accent_text))
                    .child(bold((i + 1).to_string()));
                let hz = rx.frequency + self.shown_offset(rx);
                let level = self.fraction(self.level(rx));
                row()
                    .id(("line", i))
                    .flex_none()
                    .h(px(44.0))
                    .pl(px(12.0))
                    .gap(px(10.0))
                    .border_t_1()
                    .border_color(rgb(hue().line))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when(i == self.selected(), |d| d.bg(rgb(hue().row_selected)))
                    .child(number)
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(74.0))
                            .font_weight(MEDIUM)
                            .child(crate::screen::mhz(hz)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(38.0))
                            .text_color(rgb(hue().text_soft))
                            .child(rx.mode.label()),
                    )
                    .child(div().flex_1().min_w_0().child(self.meter(
                        level,
                        rx.peak,
                        radio.color(),
                        9.0,
                    )))
                    .child(
                        flat("mute", if rx.muted { "Muted" } else { "Mute" })
                            .flex_none()
                            .w(px(66.0))
                            .text_color(rgb(if rx.muted {
                                hue().text_strong
                            } else {
                                hue().text_dim
                            }))
                            .on_click(Self::act(cx, move |s| {
                                if let Some(rx) = s.receivers.get_mut(i) {
                                    rx.set_muted(!rx.muted);
                                }
                                s.sync();
                            })),
                    )
                    .child(close("close").on_click(Self::act(cx, move |s| {
                        if i < s.receivers.len() {
                            s.close_receiver(i);
                        }
                    })))
                    .on_click(Self::act(cx, move |s| {
                        if i < s.receivers.len() {
                            s.select(i);
                        }
                    }))
            })
            .collect();
        // Upright the picture needs the place.
        let lines_shown = if self.window.0 < self.window.1 {
            LINES - 1.0
        } else {
            LINES
        };
        let list = column()
            .id("receiver lines")
            .flex_none()
            .max_h(px(lines_shown * 44.0))
            .overflow_y_scroll()
            .bg(rgb(hue().panel))
            .children(lines);
        Some(self.scrolls("receiver lines", list, cx))
    }

    /// The sound of the selected receiver.
    fn volume_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        let rx = self.receiver()?;
        // On a small phone the lines of several receivers leave no place for it. It is in the controls too.
        if self.receivers.len() > 1 && self.window.0 < self.window.1 && self.window.1 < 700.0 {
            return None;
        }
        let (label, color) = match rx.muted {
            true => ("Muted", hue().text_strong),
            false => ("Mute", hue().text_soft),
        };
        Some(
            row()
                .h(px(44.0))
                .gap(px(8.0))
                .child(
                    flat("mute selected", label)
                        .flex_none()
                        .w(px(66.0))
                        .text_color(rgb(color))
                        .on_click(Self::act(cx, Self::toggle_mute)),
                )
                .child(self.slider(Slider::Volume, cx))
                .child(
                    row()
                        .flex_none()
                        .justify_end()
                        .w(px(50.0))
                        .pr(px(6.0))
                        .text_color(rgb(hue().text_soft))
                        .child(format!("{:.0} %", rx.volume)),
                )
                .children(self.info("Volume", cx)),
        )
    }

    /// Mode and step below the thumb, and the way to everything else.
    fn receive_buttons(&self, cx: &mut Context<Self>) -> Div {
        let mode = self.receiver().map(|r| r.mode);
        let modes = [
            Mode::Nfm,
            Mode::Wfm,
            Mode::Am,
            Mode::Usb,
            Mode::Lsb,
            Mode::Cw,
        ];
        let modes = modes.map(|m| {
            button(m.label(), m.label(), mode == Some(m))
                .flex_1()
                .px(px(0.0))
                .on_click(Self::act(cx, move |s| s.set_mode(m)))
        });
        let line = || row().gap(px(4.0));
        let wide = |id: &'static str, label: SharedString, share: f32| {
            button(id, label, false)
                .flex_1()
                .flex_grow(share)
                .px(px(0.0))
        };
        column()
            .flex_none()
            .px(px(8.0))
            .py(px(6.0))
            .gap(px(5.0))
            .bg(rgb(hue().panel))
            .border_t_1()
            .border_color(rgb(hue().edge))
            .children(self.volume_line(cx))
            .child(line().children(modes).children(self.info("Mode", cx)))
            .child(
                line()
                    .child(
                        wide("down", "\u{2212}".into(), 0.6)
                            .on_click(Self::act(cx, |s| s.nudge(-1.0))),
                    )
                    .child(
                        wide("step", format!("{} kHz", self.step / 1e3).into(), 1.3).on_click(
                            Self::act(cx, |s| {
                                s.step = next_step(s.step);
                                s.unsaved = true;
                            }),
                        ),
                    )
                    .child(wide("up", "+".into(), 0.6).on_click(Self::act(cx, |s| s.nudge(1.0))))
                    .child(
                        wide("new", "New RX".into(), 1.0)
                            .on_click(Self::act(cx, Self::new_receiver)),
                    )
                    .child(
                        wide("controls", "Controls".into(), 1.0)
                            .on_click(Self::act(cx, |s| s.phone.controls = true)),
                    ),
            )
    }

    /// The controls of the receiver, from the bottom over the rest.
    fn control_sheet(&self, insets: Edges<Pixels>, cx: &mut Context<Self>) -> Stateful<Div> {
        let done = |s: &mut Self| s.phone.controls = false;
        let sheet = column()
            .id("control sheet")
            .occlude()
            .w_full()
            .max_h(relative(0.86))
            .pb(insets.bottom)
            .pl(insets.left)
            .pr(insets.right)
            .bg(rgb(hue().panel))
            .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                cx.stop_propagation()
            })
            .child(
                row()
                    .flex_none()
                    .h(px(46.0))
                    .pl(px(12.0))
                    .bg(rgb(hue().header))
                    .child(bold(format!("Receiver {} controls", self.selected() + 1)).flex_1())
                    .child(flat("functions", "Functions").on_click(Self::act(cx, |s| {
                        s.phone.controls = false;
                        s.open_page(Page::Functions);
                    })))
                    .child(flat("done", "Done").on_click(Self::act(cx, done))),
            )
            .child(self.controls(cx).w_full().flex_1().min_h_0());
        Self::cover("sheet cover", cx, done)
            .flex()
            .flex_col()
            .justify_end()
            .bg(rgba(0x00000080))
            .child(sheet)
    }

    /// Large keys for a frequency, and the saved ones.
    fn key_sheet(
        &self,
        insets: Edges<Pixels>,
        lies: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let high = if lies { 44.0 } else { 54.0 };
        let typed = self.entry.parse::<f64>().is_ok_and(|n| n > 0.0);
        let key = |key: char, cx: &mut Context<Self>| {
            button(("key", key as usize), key.to_string(), false)
                .flex_1()
                .h(px(high))
                .text_size(px(22.0))
                .on_click(Self::act(cx, move |s| s.type_digit(key)))
        };
        let unit = |label: &'static str, hz: f64, on: bool, cx: &mut Context<Self>| {
            button(label, label, on)
                .flex_1()
                .h(px(high))
                .on_click(Self::act(cx, move |s| s.tune_typed(hz)))
        };
        let line = || row().gap(px(5.0));
        let shown = match self.entry.is_empty() {
            true => dim("Type it, then touch MHz or kHz").text_size(px(16.0)),
            false => div()
                .text_size(px(30.0))
                .text_color(rgb(hue().text_strong))
                .child(self.entry.clone()),
        };
        let keys = column()
            .flex_none()
            .map(|d| if lies { d.w(relative(0.5)) } else { d.w_full() })
            .px(px(8.0))
            .pb(px(8.0))
            .gap(px(5.0))
            .child(row().flex_none().h(px(high)).px(px(8.0)).child(shown))
            .child(line().children(['1', '2', '3', ERASE].map(|k| key(k, cx))))
            .child(
                line()
                    .children(['4', '5', '6'].map(|k| key(k, cx)))
                    .child(unit("GHz", 1e9, false, cx)),
            )
            .child(
                line()
                    .children(['7', '8', '9'].map(|k| key(k, cx)))
                    .child(unit("kHz", 1e3, false, cx)),
            )
            .child(
                line()
                    .children(['.', '0'].map(|k| key(k, cx)))
                    // As wide as two keys and the space between them.
                    .child(unit("MHz", 1e6, typed, cx).flex_grow(2.0).ml(px(0.0))),
            );
        let saved = self.memories.iter().enumerate().map(|(i, memory)| {
            let (hz, mode) = (memory.frequency, memory.mode);
            row()
                .id(("saved", i))
                .flex_none()
                .h(px(46.0))
                .px(px(16.0))
                .gap(px(10.0))
                .border_t_1()
                .border_color(rgb(hue().line))
                .whitespace_nowrap()
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(memory.name.clone()),
                )
                .child(dim(mode.label()).flex_none())
                .child(
                    row()
                        .flex_none()
                        .justify_end()
                        .w(px(92.0))
                        .child(crate::screen::mhz(hz)),
                )
                .on_click(Self::act(cx, move |s| s.jump_with(hz, mode)))
        });
        let empty = self.memories.is_empty();
        let saved = column()
            .id("saved frequencies")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .child(
                dim(match empty {
                    true => "Frequencies saved under More, Memories appear here",
                    false => "Saved frequencies",
                })
                .px(px(16.0))
                .py(px(8.0)),
            )
            .children(saved);
        let sheet = column()
            .id("key sheet")
            .occlude()
            .w_full()
            .h(relative(if lies { 0.94 } else { 0.86 }))
            .pb(insets.bottom)
            .pl(insets.left)
            .pr(insets.right)
            .bg(rgb(hue().panel))
            .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                cx.stop_propagation()
            })
            .child(
                row()
                    .flex_none()
                    .h(px(46.0))
                    .pl(px(12.0))
                    .bg(rgb(hue().header))
                    .child(bold(format!("Frequency of receiver {}", self.selected() + 1)).flex_1())
                    .child(flat("cancel", "Cancel").on_click(Self::act(cx, Self::close_keys))),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!lies, |d| d.flex_col())
                    .child(keys)
                    .child(self.scrolls("saved frequencies", saved, cx)),
            );
        Self::cover("key cover", cx, Self::close_keys)
            .flex()
            .flex_col()
            .justify_end()
            .bg(rgba(0x00000080))
            .child(sheet)
    }

    /// All that the ribbon has on a larger screen, one group below the other.
    fn functions_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tabs = ribbon::tabs(self.screen);
        let tabs = tabs.iter().filter(|t| !ribbon::for_windows(t));
        let title = format!("{} functions", self.screen.label());
        let title = self.title_line(title, Some(Page::Screen), false, cx);
        let strip = Self::strip("tabs", tabs.map(|t| (*t, *t)), self.tab(), cx, |s, tab| {
            s.tabs.insert(s.screen, tab);
        });
        let groups = self.ribbon_groups(cx);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(strip)
            .child(
                self.scrolls(
                    "function groups",
                    column()
                        .id("function groups")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .bg(rgb(hue().panel))
                        .children(groups),
                    cx,
                ),
            )
            .into_any_element()
    }

    fn memories_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let above = !self.phone.cramped;
        let title = above.then(|| self.title_line("Memories", Some(Page::More), false, cx));
        let area = (area.0, area.1 - if above { TITLE } else { 0.0 });
        let list = self.part_page(Module::Memories, area, cx);
        column()
            .flex_1()
            .min_h_0()
            .children(title)
            .child(list)
            .into_any_element()
    }

    fn more_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.title_line("More", None, false, cx);
        let line = |picture: &'static str, name: &'static str, state: String| {
            row()
                .id(name)
                .flex_none()
                .h(px(54.0))
                .px(px(14.0))
                .gap(px(14.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .cursor_pointer()
                .child(icon(picture, 22.0, hue().text))
                .child(div().flex_1().child(name))
                .child(dim(state))
        };
        let radios = match self.radios.len() {
            0 => "None connected".into(),
            n => format!("{n} connected"),
        };
        let recording = self.is_on(RECORDINGS[0]);
        let state = if recording { "Recording" } else { "Off" };
        let screen = |picture, screen: Screen, cx: &mut Context<Self>| {
            line(picture, screen.label(), String::new())
                .on_click(Self::act(cx, move |s| s.show(screen)))
        };
        let search = cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            this.open_search(cx);
            cx.notify();
        });
        let lines = [
            line("radio", "Radios", radios)
                .on_click(Self::act(cx, |s| s.dialog = Some(Dialog::Radios))),
            line("zoom", "Search", "Function or frequency".into()).on_click(search),
            line("mem", "Memories", self.memories.len().to_string())
                .on_click(Self::act(cx, |s| s.open_page(Page::Memories))),
            screen("wf", Screen::Scan, cx),
            screen("sstv", Screen::Sstv, cx),
            screen("map", Screen::Propagation, cx),
            line("rec", "Record audio", state.into())
                .when(recording, |d| d.bg(rgb(hue().button_lit)))
                .on_click(Self::act(cx, |s| s.toggle(RECORDINGS[0]))),
            line("play", "Recordings", String::new())
                .on_click(Self::act(cx, Self::show_recordings)),
            line("cal", "Schedule", String::new()).on_click(Self::act(cx, Self::show_schedule)),
            line("cloud", "Sync", self.sync_short().0).on_click(Self::act(cx, Self::press_sync)),
            line("dsp", "Settings", String::new())
                .on_click(Self::act(cx, |s| s.open_settings(NO_PAGE))),
        ];
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(
                self.scrolls(
                    "more",
                    column()
                        .id("more")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .bg(rgb(hue().panel))
                        .children(lines),
                    cx,
                ),
            )
            .into_any_element()
    }
}

/// Settings without an open page: on a phone the list of the pages.
pub const NO_PAGE: &str = "";

fn either_side(lies: bool) -> f32 {
    if lies { SIDE } else { BAR }
}

pub fn back_button(id: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .size(px(44.0))
        .cursor_pointer()
        .child(icon("before", 20.0, hue().text))
}

/// The key that takes the last digit back.
const ERASE: char = '\u{232b}';

const STEPS: [f64; 6] = [100.0, 1e3, 2.5e3, 5e3, 12.5e3, 25e3];

/// The next larger step, and after the largest the smallest.
fn next_step(step: f64) -> f64 {
    let larger = STEPS.into_iter().find(|s| *s > step + 1.0);
    larger.unwrap_or(STEPS[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn only_a_phone_gets_this_layout() {
        for (width, height, phone) in [
            (428.0, 926.0, true),
            (926.0, 428.0, true),
            (1366.0, 1024.0, false),
            (744.0, 1133.0, false),
            (1280.0, 720.0, false),
        ] {
            assert_eq!(is_phone(size(px(width), px(height))), phone, "{width}");
        }
    }

    #[test]
    fn every_part_can_be_reached() {
        let mut shown: Vec<Module> = Vec::new();
        for screen in Screen::ALL {
            for part in [false, true].iter().flat_map(|q| parts(screen, *q)) {
                if let Part::Of(module) = part {
                    shown.push(*module);
                }
            }
        }
        // These are on the Receive screen or a page of their own.
        shown.extend([Module::Controls, Module::Receivers, Module::Memories]);
        for screen in Screen::ALL {
            for module in Module::of(screen) {
                assert!(shown.contains(module), "{module:?}");
            }
        }
    }

    #[test]
    fn steps_go_round() {
        assert_eq!(next_step(12.5e3), 25e3);
        assert_eq!(next_step(25e3), 100.0);
        assert_eq!(next_step(100.0), 1e3);
        // One that was set by another program.
        assert_eq!(next_step(10e3), 12.5e3);
    }
}
