// SPDX-License-Identifier: MPL-2.0

//! The layout for an iPad: every screen in a menu on the left, and what belongs to a value opens beside it.
//!
//! The frame, the menu and the pieces all screens are made of are here; each screen has a file of its own in `tablet/`.
//! What draws a signal, a map or a card is the same as everywhere else. There is no ribbon.

mod listen;
mod logbook;
mod recordings;
mod satellites;
mod scan;
mod settings;
mod sheets;
mod tools;

use std::sync::OnceLock;

use gpui::{
    AnyElement, Bounds, Context, Div, Edges, ElementId, MouseButton, PathBuilder, Pixels,
    SharedString, Size, Stateful, canvas, div, point, prelude::*, px, rgb, rgba,
};

use crate::phone::globe::Globe;
use crate::phone::is_phone;
use crate::station::*;
use crate::theme::*;

/// Width of the menu.
const RAIL: f32 = 88.0;
/// Height of the line above each screen.
const HEAD: f32 = 60.0;
/// Below this width an app beside this one leaves too little room, and the layout for a phone is used.
pub const NARROWEST: f32 = 740.0;

#[derive(Default)]
pub struct Tablet {
    pub on: bool,
    /// What the system covers at the edges, and how high its keyboard is.
    pub edges: Edges<Pixels>,
    pub keyboard: f32,
    page: Option<Page>,
    sheet: Option<Sheet>,
    /// The button that opened it.
    opener: &'static str,
    /// Another moment of the pass is shown than the present one.
    pub ahead: bool,
    /// The satellite that was followed before QO-100.
    before: Option<usize>,
    globes: [Globe; 3],
    /// The signal is shown below the map of the satellites.
    listening: bool,
    /// The form for a contact is open.
    pub writing: bool,
    /// The name of the selected memory can be changed.
    memory: bool,
    /// Opens as soon as the page behind it is there.
    wanted: Option<Sheet>,
    /// The map of the contacts fills the screen.
    contact_map: bool,
}

/// What is in the menu but is no [`Screen`] elsewhere.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Recordings,
    Settings,
}

/// What lies over a screen until it is closed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sheet {
    Radios,
    Saved,
    View,
    More,
    Mode,
    Gain,
    Noise,
    /// The keys for a frequency, bands and steps.
    Tune,
    Passes,
    OnMap,
    LogMore,
    ScanMode,
    PropagationMap,
    WebPages,
    Plan,
    AddRadio,
}

impl Tablet {
    pub fn open(&mut self, sheet: Sheet) {
        self.sheet = Some(sheet);
    }

    /// Whether something lies over the screen, so that nothing behind it has to move for the keyboard.
    pub fn covers(&self) -> bool {
        self.on && self.sheet.is_some()
    }

    /// Whether the screen has a map that fingers move.
    pub fn has_globe(&self, screen: Screen) -> bool {
        let maps = [Screen::Satellites, Screen::Logbook, Screen::Propagation];
        self.on && self.page.is_none() && maps.contains(&screen)
    }

    pub fn globe(&mut self, screen: Screen) -> &mut Globe {
        &mut self.globes[match screen {
            Screen::Logbook => 0,
            Screen::Propagation => 1,
            _ => 2,
        }]
    }

    /// Closes what lies over the screen. Returns whether there was something.
    pub fn close(&mut self) -> bool {
        self.sheet.take().is_some()
    }

    pub fn leave(&mut self) {
        (self.page, self.sheet) = (None, None);
        (self.writing, self.contact_map) = (false, false);
    }

    /// Whether the sheet to connect a radio is open.
    pub fn adds_radio(&self) -> bool {
        self.sheet == Some(Sheet::AddRadio)
    }
}

/// Whether this can be an iPad. On a computer PERFECT_SDR_IPAD=1 shows the layout, to work on it.
pub fn fits_ipad() -> bool {
    #[cfg(test)]
    if crate::test::is_ipad() {
        return true;
    }
    static ASKED: OnceLock<bool> = OnceLock::new();
    cfg!(target_os = "ios")
        || *ASKED.get_or_init(|| std::env::var_os("PERFECT_SDR_IPAD").is_some_and(|v| v == "1"))
}

pub fn is_tablet(size: Size<Pixels>) -> bool {
    fits_ipad() && !is_phone(size)
}

// The pieces

/// A button in the line above a screen.
fn pill(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let (back, text) = match on {
        true => (hue().selected, hue().selected_text),
        false => (hue().header, hue().text),
    };
    row()
        .id(id)
        .relative()
        .flex_none()
        .justify_center()
        .h(px(44.0))
        .px(px(15.0))
        .gap(px(8.0))
        .rounded(px(12.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .bg(rgb(back))
        .text_color(rgb(text))
        .when(on, |d| d.font_weight(BOLD))
        .child(label.into())
}

/// The same with a picture in front of its name.
fn pictured(
    id: impl Into<ElementId>,
    picture: &'static str,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let text = if on { hue().selected_text } else { hue().text };
    pill(id, "", on)
        .child(icon(picture, 20.0, text))
        .child(label.into())
}

/// A square button with a picture.
fn round(id: impl Into<ElementId>, picture: &'static str, on: bool) -> Stateful<Div> {
    let text = if on { hue().selected_text } else { hue().text };
    pill(id, "", on)
        .w(px(44.0))
        .px(px(0.0))
        .gap(px(0.0))
        .child(icon(picture, 20.0, text))
}

/// A choice in a sheet.
fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let (back, text) = match on {
        true => (hue().selected, hue().selected_text),
        false => (hue().button, hue().text),
    };
    row()
        .id(id)
        .relative()
        .flex_none()
        .justify_center()
        .h(px(38.0))
        .px(px(13.0))
        .rounded(px(10.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .text_size(px(normal() - 1.0))
        .bg(rgb(back))
        .text_color(rgb(text))
        .when(on, |d| d.font_weight(BOLD))
        .child(label.into())
}

fn wrap(chips: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    row().flex_wrap().gap(px(7.0)).children(chips)
}

/// Lines of so many equal columns.
fn columns(count: usize, cells: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    let mut cells = cells.into_iter().peekable();
    let mut lines = Vec::new();
    while cells.peek().is_some() {
        let line: Vec<_> = cells.by_ref().take(count).collect();
        let empty = count - line.len();
        lines.push(
            row()
                .items_stretch()
                .gap(px(7.0))
                .children(line.into_iter().map(|c| {
                    // The padding of the cell must not make it wider than an empty one.
                    let cell = c.flex_1().min_w_0();
                    div().flex().flex_1().min_w_0().child(cell)
                }))
                .children((0..empty).map(|_| div().flex_1().min_w_0())),
        );
    }
    column().flex_none().gap(px(7.0)).children(lines)
}

fn card() -> Div {
    column()
        .relative()
        .overflow_hidden()
        .bg(rgb(hue().panel))
        .rounded(px(14.0))
        .p(px(14.0))
        .gap(px(10.0))
}

fn headline(text: impl Into<SharedString>) -> Div {
    bold(text)
        .text_size(px(normal() + 2.0))
        .line_height(px(22.0))
        .text_color(rgb(hue().text_strong))
}

/// The name of what follows.
fn above(text: impl Into<SharedString>) -> Div {
    dim(text)
        .flex_none()
        .pt(px(4.0))
        .text_size(px(small()))
        .line_height(px(17.0))
}

/// One line of a list: what is given stands beside each other, and a thin line is below.
fn line() -> Div {
    row()
        .flex_none()
        .min_h(px(50.0))
        .py(px(5.0))
        .gap(px(12.0))
        .border_b_1()
        .border_color(rgb(hue().line))
}

/// A name with something smaller below it.
fn two_lines(name: impl Into<SharedString>, about: impl Into<SharedString>) -> Div {
    column()
        .flex_1()
        .min_w_0()
        .child(bold(name).truncate().text_color(rgb(hue().text_strong)))
        .child(
            dim(about)
                .truncate()
                .text_size(px(small()))
                .line_height(px(18.0)),
        )
}

/// The marks at both sides of a value that opens more.
const MORE: &str = "\u{203a}";
const DOWN: &str = "\u{25be}";

fn minus(text: String) -> String {
    text.replace('-', "\u{2212}")
}

/// Makes the corners of something that is painted look round, and draws a line around it. Whatever is painted by hand
/// fills its whole area.
pub fn rounded_off(radius: f32, outline: Option<u32>) -> Div {
    corners(radius, hue().background, outline)
}

/// The same on something of another color.
fn corners(radius: f32, back: u32, outline: Option<u32>) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, (), window, _| {
                    let r = px(radius);
                    for (right, down) in
                        [(false, false), (true, false), (false, true), (true, true)]
                    {
                        let x = if right { bounds.right() } else { bounds.left() };
                        let y = if down { bounds.bottom() } else { bounds.top() };
                        let side = if right { -1.0 } else { 1.0 };
                        let way = if down { -1.0 } else { 1.0 };
                        let mut path = PathBuilder::fill();
                        path.move_to(point(x, y));
                        for step in 0..=8 {
                            let angle = std::f32::consts::FRAC_PI_2 * step as f32 / 8.0;
                            path.line_to(point(
                                x + r * (side * (1.0 - angle.sin())),
                                y + r * (way * (1.0 - angle.cos())),
                            ));
                        }
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, rgb(back));
                        }
                    }
                },
            )
            .size_full(),
        )
        .children(outline.map(|color| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(px(radius))
                .border_2()
                .border_color(rgb(color))
        }))
}

/// The values below the signal, and the sheet that each of them opens.
const VALUES: [(&str, Sheet); 8] = [
    ("Mode", Sheet::Mode),
    ("Filter", Sheet::Mode),
    ("Squelch", Sheet::Gain),
    ("RF gain", Sheet::Gain),
    ("AGC", Sheet::Gain),
    ("Noise reduction", Sheet::Noise),
    ("Noise blanker", Sheet::Noise),
    ("Notch", Sheet::Noise),
];

/// Where a sheet stands beside what opened it.
#[derive(Clone, Copy, PartialEq)]
enum Stands {
    /// Above the button, with a tip that points to it.
    Above(&'static str),
    /// Below it, from its left or its right edge.
    Below(&'static str),
    BelowRight(&'static str),
    /// In the middle, over a darker screen.
    Middle,
}

impl Station {
    /// The window that is open. On an iPad it is a page or lies over one.
    pub fn opened(&self) -> Option<Dialog> {
        // Not `or`: without a page, as on a computer, the dialog would be forgotten.
        self.dialog
            .or_else(|| match (self.tablet.page?, self.tablet.sheet) {
                (_, Some(Sheet::Plan)) => Some(Dialog::Schedule),
                (Page::Recordings, _) => Some(Dialog::Recordings),
                (Page::Settings, _) if self.page == "Radios" => Some(Dialog::Radios),
                (Page::Settings, _) => Some(Dialog::Settings),
            })
    }

    fn is_upright(&self) -> bool {
        self.window.0 < self.window.1
    }

    /// Everything between the edges, and what lies over it.
    pub fn tablet_screen(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.follow_dialog();
        let page = self.tablet.page;
        let content = match (page, self.screen) {
            (Some(Page::Recordings), _) => self.recordings_screen(cx),
            (Some(Page::Settings), _) => self.settings_screen(cx),
            (None, Screen::Receive) => self.listen_screen(cx),
            (None, Screen::Satellites) if self.shows_qo100() => self.qo100_wide(cx),
            (None, Screen::Satellites) => self.satellite_screen(cx),
            (None, Screen::Logbook) => self.logbook_page(cx),
            (None, Screen::Scan) => self.scan_wide(cx),
            (None, Screen::Sstv) => self.sstv_page(cx),
            (None, Screen::Propagation) => self.propagation_page(cx),
            (None, Screen::Transmit) => self.transmit_page(cx),
        };
        let frame = row()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .child(self.rail(cx))
            .child(
                column()
                    .id("screen")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .children(content),
            );
        let sheet = self.tablet.sheet.and_then(|s| self.shown_sheet(s, cx));
        std::iter::once(frame.into_any_element())
            .chain(sheet)
            .chain(self.toast(cx))
            .collect()
    }

    /// Other parts of the app open a window for these. Here each one has its place.
    fn follow_dialog(&mut self) {
        let (page, sheet) = match self.dialog {
            Some(Dialog::Settings) => (Page::Settings, None),
            Some(Dialog::Recordings) => (Page::Recordings, None),
            Some(Dialog::Schedule) => (Page::Recordings, Some(Sheet::Plan)),
            Some(Dialog::Radios) => {
                self.page = "Radios";
                // Without one there is nothing else to do there.
                let first = self.radios.is_empty();
                (Page::Settings, first.then_some(Sheet::AddRadio))
            }
            Some(Dialog::Layouts) => {
                self.page = "Display";
                (Page::Settings, None)
            }
            Some(Dialog::Question | Dialog::Reports | Dialog::ReportsOff) | None => return,
        };
        self.dialog = None;
        let sheet = sheet.or(self.tablet.wanted.take());
        (self.tablet.page, self.tablet.sheet) = (Some(page), sheet);
    }

    /// The menu with all screens.
    fn rail(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let entry = |label: &'static str, picture: &'static str, on: bool| {
            let color = match on {
                true => hue().text_strong,
                false => hue().text_dim,
            };
            column()
                .id(label)
                .relative()
                .flex_none()
                .h(px(68.0))
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .rounded(px(12.0))
                .text_size(px(11.5))
                .line_height(px(15.0))
                .text_color(rgb(color))
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(hue().header)).font_weight(BOLD))
                .child(icon(picture, 25.0, color))
                .child(label)
        };
        let page = self.tablet.page;
        let screens = [
            ("Listen", "listen", Screen::Receive),
            ("Satellites", "sat", Screen::Satellites),
            ("Logbook", "log", Screen::Logbook),
            ("Scan", "spec", Screen::Scan),
            ("SSTV", "sstv", Screen::Sstv),
            ("Propagation", "map", Screen::Propagation),
        ]
        .map(|(label, picture, screen)| {
            entry(label, picture, page.is_none() && self.screen == screen)
                .on_click(Self::act(cx, move |s| s.show(screen)))
        });
        let transmit = page.is_none() && self.screen == Screen::Transmit;
        let search = cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
            this.open_search(cx);
            cx.notify();
        });
        // Something in the settings waits for the person.
        let waits = self.sync_short().1 || self.updates.button().is_some();
        column()
            .id("menu")
            .flex_none()
            .w(px(RAIL))
            .px(px(6.0))
            .pt(px(4.0))
            .pb(px(6.0))
            .gap(px(2.0))
            .overflow_y_scroll()
            .border_r_1()
            .border_color(rgb(hue().header))
            .children(screens)
            .child(
                entry("Recordings", "folder", page == Some(Page::Recordings))
                    .on_click(Self::act(cx, Self::show_recordings)),
            )
            .child(
                entry("Transmit", "tx", transmit)
                    .on_click(Self::act(cx, |s| s.show(Screen::Transmit))),
            )
            .child(div().flex_1())
            .child(entry("Search", "zoom", false).on_click(search))
            .child(
                entry("Settings", "dsp", page == Some(Page::Settings))
                    .when(waits, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(9.0))
                                .right(px(20.0))
                                .size(px(9.0))
                                .rounded_full()
                                .bg(rgb(hue().transmit_text)),
                        )
                    })
                    .on_click(Self::act(cx, |s| {
                        s.show(s.screen);
                        s.open_settings(s.page);
                    })),
            )
    }

    /// What was just done or went wrong.
    fn toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = self.notice.as_ref().map(|n| crate::files::short(&n.0));
        let text = text.or_else(|| self.audio_error.clone())?;
        Some(
            row()
                .absolute()
                .top(self.tablet.edges.top + px(8.0))
                .left(px(RAIL + 40.0))
                .right(px(40.0))
                .justify_center()
                .child(
                    div()
                        .id("notice")
                        .occlude()
                        .cursor_pointer()
                        .on_click(Self::act(cx, |s| {
                            s.notice = None;
                            s.audio_error = None;
                        }))
                        .max_w(px(640.0))
                        .px(px(16.0))
                        .py(px(10.0))
                        .rounded(px(12.0))
                        .bg(rgb(hue().popup))
                        .border_1()
                        .border_color(rgb(hue().mark))
                        .shadow_lg()
                        .child(text),
                )
                .into_any_element(),
        )
    }

    /// The line above a screen.
    fn head(&self, title: Option<&'static str>) -> Div {
        row()
            .flex_none()
            .h(px(HEAD))
            .px(px(14.0))
            .gap(px(8.0))
            .whitespace_nowrap()
            .children(title.map(|t| {
                bold(t)
                    .flex_none()
                    .mr(px(10.0))
                    .text_size(px(26.0))
                    .line_height(px(32.0))
                    .text_color(rgb(hue().text_strong))
            }))
    }

    /// Notes where a button is, so that a sheet or a list can stand beside it.
    fn opens(&self, key: &'static str, button: Stateful<Div>) -> Stateful<Div> {
        let places = self.places.clone();
        button.child(
            canvas(
                move |bounds, _, _| {
                    places.borrow_mut().insert(Place::Opener(key), bounds);
                },
                |_, (), _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }

    /// A button that opens a sheet, and closes it again.
    fn sheet_button(
        &self,
        key: &'static str,
        sheet: Sheet,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.opens(key, button).on_click(Self::act(cx, move |s| {
            // Another button of the same sheet only moves it.
            let same = s.tablet.sheet == Some(sheet) && s.tablet.opener == key;
            s.tablet.sheet = (!same).then_some(sheet);
            s.tablet.opener = key;
        }))
    }

    /// Of the values that share a sheet it stands above the one that was touched.
    fn above_one_of(&self, all: &[&'static str]) -> Stands {
        let touched = all.iter().find(|k| **k == self.tablet.opener);
        Stands::Above(touched.unwrap_or(&all[0]))
    }

    /// A button that opens the list of what can be chosen for an option.
    fn list_button(
        &self,
        key: &'static str,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.opens(key, button).on_click(Self::act(cx, move |s| {
            let place = s.places.borrow().get(&Place::Opener(key)).copied();
            s.popup = place.map(|p| Popup {
                name: key,
                position: point(p.left(), p.bottom() + px(4.0)),
            });
        }))
    }

    /// A line whose value opens the list with the others.
    fn option_row(
        &self,
        name: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let value = dim(format!("{} {MORE}", self.option(key))).flex_none();
        let line = line()
            .id(SharedString::from(format!("line {key}")))
            .relative()
            .cursor_pointer()
            .child(self.label(name, key, cx).flex_1())
            .child(value);
        self.list_button(key, line, cx)
    }

    fn switch_row(
        &self,
        name: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        line()
            .id(SharedString::from(format!("line {key}")))
            .child(self.label(name, key, cx).flex_1())
            .child(checkbox(key, self.is_on(key)).on_click(Self::act(cx, move |s| s.toggle(key))))
    }

    /// Several choices in one frame, of which one is on.
    fn segments<T: Copy + PartialEq + 'static>(
        id: &'static str,
        all: impl IntoIterator<Item = (T, &'static str)>,
        chosen: Option<T>,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Self, T) + Copy + 'static,
    ) -> Stateful<Div> {
        let parts: Vec<_> = all
            .into_iter()
            .map(|(value, label)| {
                let on = chosen == Some(value);
                row()
                    .id(label)
                    .flex_grow(1.0)
                    .justify_center()
                    .h(px(38.0))
                    .px(px(11.0))
                    .rounded(px(9.0))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_size(px(normal() - 1.0))
                    .text_color(rgb(hue().text_soft))
                    .when(on, |d| {
                        d.bg(rgb(hue().selected))
                            .text_color(rgb(hue().selected_text))
                            .font_weight(BOLD)
                    })
                    .child(label)
                    .on_click(Self::act(cx, move |s| choose(s, value)))
            })
            .collect();
        row()
            .id(id)
            .flex_none()
            .p(px(3.0))
            .rounded(px(11.0))
            .bg(rgb(hue().section))
            .children(parts)
    }

    /// The same for an option of the app.
    fn option_segments(&self, key: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let all = Self::entries(key).into_iter().map(|o| (o, o));
        Self::segments(key, all, Some(self.option(key)), cx, move |s, o| {
            s.set_option(key, o)
        })
    }

    fn option_chips(&self, key: &'static str, cx: &mut Context<Self>) -> Div {
        let chosen = self.option(key);
        wrap(Self::entries(key).into_iter().map(|o| {
            chip(SharedString::from(format!("{key} {o}")), o, chosen == o)
                .on_click(Self::act(cx, move |s| s.set_option(key, o)))
        }))
    }

    /// Name, slider and value.
    fn slide_row(
        &self,
        name: &'static str,
        slider: Slider,
        value: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .flex_none()
            .min_h(px(44.0))
            .gap(px(12.0))
            .when(!name.is_empty(), |d| {
                d.child(self.label(name, name, cx).flex_none().w(px(92.0)))
            })
            .child(self.slider(slider, cx))
            .child(
                row()
                    .flex_none()
                    .justify_end()
                    .min_w(px(58.0))
                    .whitespace_nowrap()
                    .text_color(rgb(hue().text_soft))
                    .child(value.into()),
            )
    }

    /// A field with its name inside of it.
    fn named_field(
        &self,
        label: &'static str,
        name: &'static str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let editing = self.editing == Some(name);
        let text = match crate::sync::SECRETS.contains(&name) {
            true => "\u{2022}".repeat(self.text(name).chars().count()),
            false => self.text(name).to_string(),
        };
        let blank = text.is_empty() && !editing;
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
        column()
            .id(name)
            .relative()
            .flex_none()
            .min_h(px(54.0))
            .justify_center()
            .px(px(13.0))
            .py(px(6.0))
            .rounded(px(11.0))
            .border_1()
            .border_color(rgb(match editing {
                true => hue().text_strong,
                false => hue().input_line,
            }))
            .bg(rgb(hue().input))
            .children(editing.then(|| self.typed_place(name)))
            .child(
                self.label(label, name, cx)
                    .text_size(px(12.0))
                    .line_height(px(15.0))
                    .text_color(rgb(hue().text_dim)),
            )
            .child(
                row()
                    .h(px(23.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(normal() + 2.0))
                    .text_color(rgb(hue().text_strong))
                    .child(if blank { dim(empty) } else { div().child(text) })
                    .child(
                        div()
                            .flex_none()
                            .w(px(2.0))
                            .h(px(19.0))
                            .when(caret, |d| d.bg(rgb(hue().text_strong))),
                    ),
            )
            .on_click(Self::act(cx, move |s| s.edit(name)))
    }

    /// The radio whose signal this screen works with, and the way to the others.
    fn radio_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let radio = self.current();
        let name = radio.map_or("No radio".into(), |r| {
            // Which receiver matters as soon as there are several.
            match self.receivers.len() {
                0 | 1 => r.name(),
                _ => format!("{}  {}", self.selected() + 1, r.name()),
            }
        });
        let button = pill("radio", "", false)
            .children(radio.map(|r| square(r.color(), 11.0).rounded(px(2.0))))
            .child(name)
            .child(dim(DOWN));
        self.sheet_button("the radio", Sheet::Radios, button, cx)
    }

    /// What lies over the screen.
    fn shown_sheet(&mut self, sheet: Sheet, cx: &mut Context<Self>) -> Option<AnyElement> {
        let radios = match self.screen {
            Screen::Receive => Stands::Below("the receiver"),
            _ => Stands::Below("the radio"),
        };
        let (stands, width, content) = match sheet {
            Sheet::Radios => (radios, 640.0, self.radios_sheet(cx)),
            Sheet::Saved => (Stands::BelowRight("saved"), 420.0, self.saved_sheet(cx)),
            Sheet::View => (Stands::BelowRight("view"), 440.0, self.view_sheet(cx)),
            Sheet::More => (Stands::BelowRight("more"), 460.0, self.more_sheet(cx)),
            Sheet::Mode => (
                self.above_one_of(&["Mode", "Filter"]),
                430.0,
                self.mode_sheet(cx)?,
            ),
            Sheet::Gain => (
                self.above_one_of(&["Squelch", "RF gain", "AGC"]),
                430.0,
                self.gain_sheet(cx)?,
            ),
            Sheet::Noise => (
                self.above_one_of(&["Noise reduction", "Noise blanker", "Notch"]),
                430.0,
                self.noise_sheet(cx),
            ),
            Sheet::Tune => (Stands::Above("frequency"), 760.0, self.tune_sheet(cx)),
            Sheet::Passes => (Stands::BelowRight("passes"), 400.0, self.passes_sheet(cx)),
            Sheet::OnMap => (Stands::BelowRight("on map"), 300.0, self.on_map_sheet(cx)),
            Sheet::LogMore => (Stands::BelowRight("log more"), 330.0, self.log_sheet(cx)),
            Sheet::ScanMode => (Stands::Middle, 420.0, self.scan_sheet(cx)),
            Sheet::PropagationMap => {
                let content = self.propagation_map_sheet(cx);
                (Stands::BelowRight("propagation map"), 300.0, content)
            }
            Sheet::WebPages => (Stands::BelowRight("web pages"), 320.0, self.pages_sheet(cx)),
            Sheet::Plan => (Stands::Middle, 560.0, self.plan_sheet(cx)),
            Sheet::AddRadio => (Stands::Middle, 520.0, self.add_radio_sheet(cx)),
        };
        Some(self.stand(stands, width, content, cx).into_any_element())
    }

    fn stand(
        &self,
        stands: Stands,
        width: f32,
        content: Div,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let edges = self.tablet.edges;
        let whole = (
            self.window.0,
            f32::from(edges.top) + self.window.1 + f32::from(edges.bottom),
        );
        let width = width.min(whole.0 - RAIL - 28.0);
        let opener = match stands {
            Stands::Above(key) | Stands::Below(key) | Stands::BelowRight(key) => {
                self.places.borrow().get(&Place::Opener(key)).copied()
            }
            Stands::Middle => None,
        };
        let (left, right, top, bottom) = opener.map_or((RAIL + 14.0, whole.0, 90.0, 90.0), |p| {
            (
                f32::from(p.left()),
                f32::from(p.right()),
                f32::from(p.top()),
                f32::from(p.bottom()),
            )
        });
        let x = match stands {
            Stands::BelowRight(_) => right - width,
            Stands::Middle => (whole.0 - width) / 2.0,
            _ => left,
        };
        let x = x.min(whole.0 - width - 14.0).max(RAIL + 14.0);
        // The keyboard must not lie over a field.
        let floor = whole.1 - self.tablet.keyboard.max(f32::from(edges.bottom)) - 10.0;
        let ceiling = f32::from(edges.top) + 8.0;
        let box_ = column()
            .id("sheet")
            .occlude()
            .absolute()
            .left(px(x))
            .w(px(width))
            .p(px(16.0))
            .gap(px(11.0))
            .rounded(px(16.0))
            .bg(rgb(hue().section))
            .border_1()
            .border_color(rgb(hue().popup))
            .shadow_lg()
            .overflow_y_scroll()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(
                cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| this.moved(event, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &gpui::MouseUpEvent, _, _| this.released()),
            )
            .child(content.gap(px(11.0)));
        let box_ = match stands {
            Stands::Above(_) => {
                let bottom = top - 12.0;
                box_.bottom(px(whole.1 - bottom))
                    .max_h(px(bottom - ceiling))
            }
            Stands::Middle => {
                let top = if floor < whole.1 * 0.8 {
                    ceiling
                } else {
                    110.0
                };
                box_.top(px(top)).max_h(px(floor - top))
            }
            _ => {
                let top = (bottom + 8.0).min(floor - 200.0);
                box_.top(px(top)).max_h(px(floor - top))
            }
        };
        // The list with its bar would take part in the layout otherwise.
        let box_ = self.scrolls("sheet", box_, cx).absolute();
        let tip = matches!(stands, Stands::Above(_)).then(|| {
            let middle = ((left + right) / 2.0).clamp(x + 24.0, x + width - 24.0);
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, (), window, _| {
                    let mut path = PathBuilder::fill();
                    path.move_to(bounds.origin);
                    path.line_to(point(bounds.right(), bounds.top()));
                    path.line_to(point(bounds.center().x, bounds.bottom()));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(hue().section));
                    }
                },
            )
            .absolute()
            .left(px(middle - 11.0))
            .top(px(top - 13.0))
            .w(px(22.0))
            .h(px(10.0))
        });
        let above = match stands {
            Stands::Above(key) => Some(key),
            _ => None,
        };
        Self::cover("sheet cover", cx, |s| {
            if s.tablet.adds_radio() {
                s.give_up();
            }
            s.tablet.sheet = None;
            s.editing = None;
            s.entry.clear();
        })
        // Touching another value goes there without closing it first.
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                let places = this.places.borrow();
                let touched = VALUES.iter().find(|(key, _)| {
                    let place = places.get(&Place::Opener(key));
                    place.is_some_and(|p| p.contains(&event.position))
                });
                let Some(&(key, sheet)) =
                    touched.filter(|(key, _)| above.is_some_and(|above| above != *key))
                else {
                    return;
                };
                // The same touch closes the sheet that is open.
                let station = cx.entity();
                cx.defer(move |cx| {
                    station.update(cx, |s, cx| {
                        s.tablet.sheet = Some(sheet);
                        s.tablet.opener = key;
                        cx.notify();
                    })
                });
            }),
        )
        .when(stands == Stands::Middle, |d| d.bg(rgba(0x00000077)))
        .child(box_)
        .children(tip)
    }

    /// The first line of a sheet.
    fn sheet_head(&self, title: impl Into<SharedString>, cx: &mut Context<Self>) -> Div {
        row()
            .flex_none()
            .gap(px(10.0))
            .child(headline(title).flex_1().min_w_0().truncate())
            .child(chip("done", "Done", false).on_click(Self::act(cx, |s| s.tablet.sheet = None)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::{Device, Running};
    use gpui::size;

    #[test]
    fn computers_keep_their_layout() {
        // Nobody asked for it, and this is no iPad.
        assert!(!is_tablet(size(px(1366.0), px(1024.0))));
    }

    #[gpui::test]
    fn every_sheet_can_be_pressed(cx: &mut gpui::TestAppContext) {
        let mut app = Running::start(cx, Device::Ipad);
        app.fill();
        for (screen, page, sheet) in [
            (Screen::Receive, None, Sheet::Radios),
            (Screen::Receive, None, Sheet::Saved),
            (Screen::Receive, None, Sheet::View),
            (Screen::Receive, None, Sheet::More),
            (Screen::Receive, None, Sheet::Mode),
            (Screen::Receive, None, Sheet::Gain),
            (Screen::Receive, None, Sheet::Noise),
            (Screen::Receive, None, Sheet::Tune),
            (Screen::Satellites, None, Sheet::Passes),
            (Screen::Satellites, None, Sheet::OnMap),
            (Screen::Logbook, None, Sheet::LogMore),
            (Screen::Scan, None, Sheet::ScanMode),
            (Screen::Propagation, None, Sheet::PropagationMap),
            (Screen::Propagation, None, Sheet::WebPages),
            (Screen::Receive, Some(Page::Recordings), Sheet::Plan),
            (Screen::Receive, Some(Page::Settings), Sheet::AddRadio),
        ] {
            app.press(120, |s| {
                s.show(screen);
                s.dialog = None;
                (s.tablet.page, s.tablet.sheet) = (page, Some(sheet));
            });
        }
    }
}
