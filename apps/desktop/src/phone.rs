// SPDX-License-Identifier: MPL-2.0

//! The layout for a phone: five pages at the bottom, and what belongs to them opens over them, one step at a time.
//!
//! Pages say what one wants to know first and have large lines and buttons. What is changed while listening opens from
//! below, so that the spectrum stays in sight. Whether the window is that of a phone follows from its size. A larger
//! window never shows anything from here.

use gpui::{
    AnyElement, Context, Div, Edges, MouseButton, MouseDownEvent, Pixels, Size, Stateful, div,
    prelude::*, px, relative, rgb, rgba,
};

use crate::choice::At;
use crate::orbit::SATELLITES;
use crate::station::*;
use crate::tablet;
use crate::theme::*;
use crate::windows::{Inside, Module};

mod air;
pub mod globe;
mod kit;
mod listen;
pub mod log;
mod qsl;
mod radios;
mod scan;
mod settings;
mod signal;
mod sky;
mod tape;
pub mod tools;

use globe::Globe;
pub use radios::{NEW, PORT, shown_address};

/// The shorter side of a phone is shorter than this, that of an iPad or a window on a computer is not.
const WIDEST: f32 = 500.0;
/// Height of the bar with the pages, and its width when the phone lies on its side.
const BAR: f32 = 58.0;
const SIDE: f32 = 78.0;

#[derive(Default)]
pub struct Phone {
    pub on: bool,
    page: Page,
    /// The pages one goes back through, the last one first to come.
    back: Vec<Page>,
    /// What lies over the lower part of the page to listen.
    sheet: Option<Sheet>,
    /// Whether every pass is listed, and not only the next ones.
    all_passes: bool,
    /// Which of the saved frequencies are listed.
    saved: usize,
    /// The test transmitter shows Morse code and not the voice.
    morse: bool,
    /// The recordings can be deleted.
    edits: bool,
    /// The line of a plan whose choices are open.
    picker: Option<&'static str>,
    /// The radio that was asked for last, until it answers.
    connecting: Option<usize>,
    /// The address of the radio whose address is being changed.
    changing: Option<String>,
    /// How the sample signals stood that made room for it. They come back if it does not answer.
    instead_of_samples: Option<Layout>,
    /// The contact that has a page now. Its place in the list may change.
    contact: Option<String>,
    satellite_globe: Globe,
    contact_globe: Globe,
    air_globe: Globe,
    /// The keys for a frequency lie over the page.
    keys: bool,
    /// The keyboard leaves so little of a phone on its side that only the field and what is around it have room.
    cramped: bool,
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Page {
    /// What the screen begins with.
    #[default]
    Home,
    Satellite,
    SatelliteMap,
    /// The later passes of the satellite.
    Passes,
    SkyOptions,
    /// The parts of QO-100.
    Dish,
    Beacon,
    Talk,
    /// To write a contact.
    Edit,
    Contact,
    ContactMap,
    LogOptions,
    /// To rename and delete saved frequencies.
    Memories,
    Tools,
    /// The other bands and the channels of a scan.
    ScanBand,
    ScanHeard,
    /// What a scan has found.
    ScanRun,
    ScanOptions,
    PictureTune,
    PictureMode,
    /// The spectrum of the radio this screen works with.
    Signal,
    AirBand,
    AirMap,
    AirOptions,
    AirBeacons,
    AirBroadcast,
    AirSpace,
    AirWeb,
    Recordings,
    /// To plan a recording.
    Plan,
    /// The transceiver, with everything that is in the ribbon on a larger screen.
    Functions,
    Settings,
}

impl Page {
    /// The name of the list that a page is, if that shows something else each time.
    fn list(self) -> &'static str {
        match self {
            Page::Satellite => "satellite",
            Page::Passes => "passes",
            Page::Contact => "contact",
            Page::Edit => "edit contact",
            Page::Functions => "functions",
            Page::ScanBand => "scan band",
            Page::ScanRun => "scan found",
            Page::PictureTune => "picture tune",
            Page::AirBand => "propagation band",
            Page::Recordings => "recordings",
            Page::Plan => "plan",
            _ => "",
        }
    }
}

/// What opens from below while one listens.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sheet {
    Radios,
    Saved,
    Mode,
    Filter,
    Squelch,
    Gain,
    Step,
    View,
    Rewind,
}

/// Whether a window of this size is that of a phone.
pub fn is_phone(size: Size<Pixels>) -> bool {
    // Two apps beside each other on an iPad leave as little room as a phone has.
    let shared = size.width < px(crate::tablet::narrowest());
    size.width.min(size.height) < px(WIDEST) || shared
}

/// The key that takes the last digit back.
pub const ERASE: char = '\u{232b}';

/// The bar at the bottom.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    Listen,
    Satellites,
    Logbook,
    Tools,
    Settings,
}

impl Tab {
    const ALL: [(Tab, &'static str, &'static str); 5] = [
        (Tab::Listen, "Listen", "listen"),
        (Tab::Satellites, "Satellites", "sat"),
        (Tab::Logbook, "Logbook", "log"),
        (Tab::Tools, "Tools", "grid"),
        (Tab::Settings, "Settings", "dsp"),
    ];

    /// Where a page belongs that was opened on this screen.
    fn of(screen: Screen, page: Page, back: &[Page]) -> Self {
        if page == Page::Settings || back.contains(&Page::Settings) {
            return Tab::Settings;
        }
        match screen {
            _ if matches!(page, Page::Tools | Page::Recordings | Page::Plan) => Tab::Tools,
            Screen::Receive => Tab::Listen,
            Screen::Satellites => Tab::Satellites,
            Screen::Logbook => Tab::Logbook,
            _ => Tab::Tools,
        }
    }
}

impl Station {
    /// Another screen was opened: it begins with its first page.
    pub fn leave_page(&mut self) {
        self.phone.page = Page::Home;
        self.phone.back.clear();
        self.close_over();
    }

    /// What lay over the page closes, because something was tuned.
    pub fn close_over(&mut self) {
        self.phone.sheet = None;
        self.close_keys();
        self.tablet.leave();
    }

    fn open_page(&mut self, page: Page) {
        self.close_over();
        (self.menu, self.hint) = (None, None);
        // Going in circles must not make the way back longer.
        if let Some(place) = self.phone.back.iter().position(|p| *p == page) {
            self.phone.back.truncate(place);
        } else if self.phone.page != page {
            self.phone.back.push(self.phone.page);
            // What is new begins at its top. On the way back everything is where it was.
            self.scroll_up(page.list());
        }
        self.phone.page = page;
    }

    fn go_back(&mut self) {
        self.close_over();
        self.phone.page = match self.phone.back.pop() {
            Some(page) => page,
            // A tool that was opened from somewhere else.
            None if self.phone.page == Page::Home => Page::Tools,
            None => Page::Home,
        };
    }

    /// The name of the page one goes back to.
    fn page_before(&self) -> &'static str {
        let home = match self.screen {
            Screen::Receive => "Listen",
            Screen::Sstv => "Pictures",
            Screen::Transmit => "Test",
            screen => screen.label(),
        };
        match self.phone.back.last() {
            Some(Page::Home) => home,
            Some(Page::Satellite) => SATELLITES[self.tracked].name,
            Some(Page::SatelliteMap | Page::ContactMap) => "Map",
            Some(Page::Tools) => "Tools",
            Some(Page::Settings) => "Settings",
            Some(Page::Recordings) => "Recordings",
            Some(Page::AirMap) => "Map",
            Some(Page::ScanRun) => "Scan",
            None if self.phone.page == Page::Home => "Tools",
            None => home,
            _ => "Back",
        }
    }

    fn open_tab(&mut self, tab: Tab) {
        match tab {
            Tab::Listen => self.show(Screen::Receive),
            Tab::Satellites => self.show(Screen::Satellites),
            Tab::Logbook => self.show(Screen::Logbook),
            // These are lists and no screens.
            Tab::Tools | Tab::Settings => {
                self.show(self.screen);
                self.phone.page = match tab {
                    Tab::Tools => Page::Tools,
                    _ => Page::Settings,
                };
            }
        }
    }

    /// Opens the keys to type a frequency for this receiver.
    pub fn open_keys(&mut self, index: usize) {
        if index != self.selected() && index < self.receivers.len() {
            self.select(index);
        }
        self.entry.clear();
        if self.tablet.on {
            return self.tablet.open(tablet::Sheet::Tune);
        }
        self.phone.keys = true;
    }

    fn close_keys(&mut self) {
        self.phone.keys = false;
        self.entry.clear();
    }

    pub fn type_digit(&mut self, key: char) {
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
    pub fn tune_typed(&mut self, unit: f64) {
        if let Ok(number) = self.entry.parse::<f64>() {
            self.close_keys();
            self.jump(number * unit);
        }
    }

    /// Before a field is typed into: opens the page it is on.
    pub fn show_field(&mut self, field: &str) {
        if self.phone.on && self.screen == Screen::Logbook && FORM.contains(&field) {
            self.open_page(Page::Edit);
        }
    }

    /// Opens what belongs to the spectrum from below.
    pub fn open_view(&mut self) {
        self.open_sheet(Sheet::View);
    }

    fn open_sheet(&mut self, sheet: Sheet) {
        self.phone.sheet = Some(sheet);
        self.scroll_up("sheet content");
    }

    /// The list of saved frequencies.
    pub fn show_memories(&mut self) {
        self.open_part("Memories");
    }

    /// Switches that show a part of the window on a larger screen open it here. Returns whether it was one.
    pub fn open_part(&mut self, name: &str) -> bool {
        if self.tablet.on && name == "Memories" {
            self.show(Screen::Receive);
            self.tablet.open(tablet::Sheet::Saved);
            return true;
        }
        if !self.phone.on {
            return false;
        }
        match name {
            "Memories" => self.open_sheet(Sheet::Saved),
            "Controls" => self.open_sheet(Sheet::Filter),
            "Receivers" => self.open_sheet(Sheet::Radios),
            "Card" => self.open_contact(self.contact),
            "Contact map" => self.open_page(Page::ContactMap),
            "Sky plot" => self.open_page(Page::Satellite),
            _ => return false,
        }
        true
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
        let bar = (!typing).then(|| self.tab_bar(lies, cx));
        let taken = match (typing, lies) {
            (true, _) => 0.0,
            (_, true) => SIDE,
            _ => BAR,
        };
        let area = match lies {
            true => (width - taken, height),
            false => (width, height - taken),
        };
        let page = self.page_content(area, cx);
        // On the page to listen the message lies over the waterfall, not over the buttons.
        let listens = self.phone.page == Page::Home && self.screen == Screen::Receive;
        let content = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(page)
            .children((!listens).then(|| self.message()).flatten());
        let over = match (self.phone.keys, self.phone.sheet) {
            (true, _) if self.receiver().is_some() => Some(self.key_sheet(insets, lies, cx)),
            (_, Some(sheet)) if listens => Some(self.listen_sheet(sheet, insets, cx)),
            _ => None,
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .bg(rgb(hue().background))
            .when(!lies, |d| d.flex_col())
            .pl(insets.left)
            .pr(insets.right)
            .map(|d| match lies {
                true => d.children(bar).child(content),
                false => d.child(content).children(bar),
            })
            .children(over)
            .into_any_element()
    }

    fn page_content(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        match self.phone.page {
            Page::Home => match self.screen {
                Screen::Receive => self.listen_page(area, cx),
                Screen::Satellites => self.sky_page(cx),
                Screen::Logbook => self.log_page(cx),
                Screen::Cards => self.cards_page(cx),
                Screen::Scan => self.scan_page(cx),
                Screen::Sstv => self.pictures_page(area, cx),
                Screen::Transmit => self.test_page(cx),
                Screen::Propagation => self.air_page(cx),
            },
            Page::Satellite => self.satellite_page(area, cx),
            Page::SatelliteMap => self.satellite_map(cx),
            Page::Passes => self.passes_page(cx),
            Page::SkyOptions => self.sky_options(cx),
            Page::Dish => self.qo100_part("Dish", Module::Dish, area, cx),
            Page::Beacon => self.qo100_part("Beacon", Module::Beacon, area, cx),
            Page::Talk => self.qo100_part("Talk", Module::Talk, area, cx),
            Page::Edit => self.edit_page(cx),
            Page::Contact => self.contact_page(area, cx),
            Page::ContactMap => self.log_map(cx),
            Page::LogOptions => self.log_options(cx),
            Page::Memories => self.memories_page(area, cx),
            Page::Tools => self.tools_page(cx),
            Page::ScanBand => self.scan_band(cx),
            Page::ScanHeard => self.scan_heard(cx),
            Page::ScanRun => self.scan_run(area, cx),
            Page::ScanOptions => self.scan_options(cx),
            Page::PictureTune => self.picture_tune(cx),
            Page::PictureMode => self.picture_mode_page(cx),
            Page::Signal => self.spectrum_page(area, cx),
            Page::AirBand => self.air_band(cx),
            Page::AirMap => self.air_map(cx),
            Page::AirOptions => self.air_options(cx),
            Page::AirBeacons => self.air_beacons(cx),
            Page::AirBroadcast => self.air_broadcast(cx),
            Page::AirSpace => self.air_space(area, cx),
            Page::AirWeb => self.air_web(cx),
            Page::Recordings => self.recordings_page(cx),
            Page::Plan => self.plan_page(cx),
            Page::Functions => self.functions_page(cx),
            Page::Settings => self.settings_page(cx),
        }
    }

    fn tab_bar(&self, lies: bool, cx: &mut Context<Self>) -> Div {
        let open = Tab::of(self.screen, self.phone.page, &self.phone.back);
        let tabs = Tab::ALL.map(|(tab, name, picture)| {
            let color = match tab == open {
                true => hue().text_strong,
                false => hue().text_dim,
            };
            column()
                .id(name)
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .text_size(px(12.0))
                .line_height(px(14.0))
                .text_color(rgb(color))
                .when(tab == open, |d| d.font_weight(MEDIUM))
                .cursor_pointer()
                .child(icon(picture, 23.0, color))
                .child(name)
                .on_click(Self::act(cx, move |s| s.open_tab(tab)))
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .bg(rgb(hue().background))
            .border_color(rgb(hue().line))
            .when(lies, |d| d.flex_col().w(px(SIDE)).border_r_1())
            .when(!lies, |d| d.h(px(BAR)).border_t_1())
            .child(Self::stays(cx))
            .children(tabs)
    }

    /// Height of the large buttons at the lower end of the open page.
    fn foot(&self) -> f32 {
        let small = self.editing.is_some();
        match (self.phone.page, self.screen) {
            _ if small => 0.0,
            (Page::ScanRun, _) | (Page::Home, Screen::Scan | Screen::Sstv) => 66.0,
            (Page::Home, Screen::Transmit) if self.phone.morse => 66.0,
            (Page::Home, Screen::Transmit) => 84.0,
            (Page::Recordings, _) if self.tape().is_some() => 166.0,
            (Page::AirMap | Page::SatelliteMap | Page::ContactMap, _) => 84.0,
            _ => 0.0,
        }
    }

    /// What was just done or went wrong. The status bar says it on a larger screen.
    pub fn message(&self) -> Option<Div> {
        let text = self.notice.as_ref().map(|n| crate::files::short(&n.0));
        let text = text.or_else(|| self.audio_error.clone());
        let problem = || Some(self.current()?.problem()?.to_string());
        let text = text.or_else(|| problem().filter(|_| self.screen == Screen::Receive))?;
        Some(
            div()
                .absolute()
                .bottom(px(8.0 + self.foot()))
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
        // The page to listen has all of this in its sheets.
        let head = (self.screen != Screen::Receive).then(|| self.signal_head(device, cx));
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
            .children(head.flatten())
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
                ),
        )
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
                    true => "Frequencies you save under the star appear here",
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

    fn memories_page(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let above = !self.phone.cramped;
        let title = above.then(|| self.small_title("Saved frequencies", None, cx));
        let area = (area.0, area.1 - if above { 50.0 } else { 0.0 });
        let list = self.part_page(Module::Memories, area, cx);
        column()
            .flex_1()
            .min_h_0()
            .children(title)
            .child(list)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::{Device, Running};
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
    fn a_page_belongs_to_the_tab_it_was_opened_from() {
        let of = |screen, page, back: &[Page]| Tab::of(screen, page, back);
        assert_eq!(of(Screen::Receive, Page::Home, &[]), Tab::Listen);
        assert_eq!(of(Screen::Scan, Page::Home, &[Page::Tools]), Tab::Tools);
        assert_eq!(of(Screen::Logbook, Page::Tools, &[]), Tab::Tools);
        let recordings = of(Screen::Receive, Page::Recordings, &[Page::Home]);
        assert_eq!(recordings, Tab::Tools);
        let functions = of(Screen::Receive, Page::Functions, &[Page::Settings]);
        assert_eq!(functions, Tab::Settings);
        assert_eq!(
            of(
                Screen::Satellites,
                Page::Dish,
                &[Page::Home, Page::Satellite]
            ),
            Tab::Satellites
        );
    }

    #[gpui::test]
    fn every_page_and_sheet_can_be_pressed(cx: &mut gpui::TestAppContext) {
        use Page::*;
        let sky = [
            Satellite,
            SatelliteMap,
            Passes,
            SkyOptions,
            Dish,
            Beacon,
            Talk,
        ];
        let log = [Edit, Contact, ContactMap, LogOptions];
        let scan = [ScanBand, ScanHeard, ScanRun, ScanOptions];
        let air = [
            AirBand,
            AirMap,
            AirOptions,
            AirBeacons,
            AirBroadcast,
            AirSpace,
            AirWeb,
        ];
        let rest = [
            Memories, Tools, Signal, Recordings, Plan, Functions, Settings,
        ];
        let pages = [
            (Screen::Satellites, &sky[..]),
            (Screen::Logbook, &log),
            (Screen::Scan, &scan),
            (Screen::Sstv, &[PictureTune, PictureMode]),
            (Screen::Propagation, &air),
            (Screen::Receive, &rest),
        ];
        let mut app = Running::start(cx, Device::Iphone);
        app.fill();
        for (screen, pages) in pages {
            for page in pages {
                app.press(80, |s| {
                    s.show(screen);
                    s.dialog = None;
                    s.phone.contact = s.contacts.first().map(|c| c.id.clone());
                    (s.phone.page, s.phone.sheet) = (*page, None);
                });
            }
        }
        for sheet in [
            Sheet::Radios,
            Sheet::Saved,
            Sheet::Mode,
            Sheet::Filter,
            Sheet::Squelch,
            Sheet::Gain,
            Sheet::Step,
            Sheet::View,
            Sheet::Rewind,
        ] {
            app.press(80, |s| {
                s.show(Screen::Receive);
                s.dialog = None;
                (s.phone.page, s.phone.sheet) = (Home, Some(sheet));
            });
        }
    }
}
