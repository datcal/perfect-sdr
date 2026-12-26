// SPDX-License-Identifier: MPL-2.0

//! Frequency and mode of the radio one talks with, above the line of the logbook, and the lists to choose them from.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};
use perfect_sdr_logbook::{Contact as Entry, band_of};

use super::quick_log::{LINE, MODE, TYPED, short};
use super::*;

/// What can be chosen as the mode. Others can be typed in the line or in the form.
const OFFERED: [&str; 12] = [
    "FM", "USB", "LSB", "AM", "CW", "FT8", "FT4", "RTTY", "SSTV", "DMR", "C4FM", "DSTAR",
];

/// Of the frequencies used before so many can be chosen without opening the list.
const AT_HAND: usize = 3;

/// The frame of a value that can be chosen from a list, with its name above it.
fn value_box(label: impl Into<SharedString>, id: &'static str, lit: bool) -> Stateful<Div> {
    column()
        .id(id)
        .relative()
        .flex_none()
        .justify_center()
        .h(px(tight(66.0)))
        .px(px(tight(14.0)))
        .rounded(px(tight(11.0)))
        .border_1()
        .border_color(rgb(match lit {
            true => hue().text_strong,
            false => hue().input_line,
        }))
        .bg(rgb(hue().input))
        .whitespace_nowrap()
        .cursor_pointer()
        .child(
            dim(label)
                .text_size(px(letters(12.0)))
                .line_height(px(wide(15.0))),
        )
}

/// A line of a list in which one is chosen.
fn choice_line(id: impl Into<ElementId>, name: String, about: String, on: bool) -> Stateful<Div> {
    let (back, text, soft) = match on {
        true => (hue().selected, hue().selected_text, hue().selected_text),
        false => (hue().section, hue().text, hue().text_dim),
    };
    row()
        .id(id)
        .flex_none()
        .h(px(sized(46.0, 32.0)))
        .px(px(tight(12.0)))
        .gap(px(tight(10.0)))
        .rounded(px(tight(9.0)))
        .cursor_pointer()
        .bg(rgb(back))
        .text_color(rgb(text))
        .when(!on, |d| d.hover(|d| d.bg(rgb(hue().button))))
        .child(bold(name).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .text_color(rgb(soft))
                .child(about),
        )
}

impl Station {
    /// The radio one talks with.
    pub(super) fn quick_radio(&self, cx: &mut Context<Self>) -> Div {
        let place = self.quick_place().ok();
        let through = self.tablet.quick.satellite.map(|satellite| {
            let words = format!("Through {satellite}  \u{d7}");
            chip("quick satellite", words, true)
                .on_click(Self::act(cx, |s| s.tablet.quick.satellite = None))
        });
        // Only the others, the present one is shown large.
        let others: Vec<_> = self
            .recent_places()
            .into_iter()
            .filter(|other| place.as_ref() != Some(other))
            .take(AT_HAND)
            .enumerate()
            .map(|(i, (hz, mode))| {
                chip(("quick place", i), format!("{} {mode}", short(hz)), false)
                    .on_click(Self::act(cx, move |s| s.choose_place(hz, &mode)))
            })
            .collect();
        row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(self.place_box(place.as_ref().map(|p| p.0), cx))
            .child(self.mode_box(place.map_or("FM".into(), |p| p.1), cx))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(tight(8.0)))
                    .children(through)
                    .children(others),
            )
            .children(self.info(LINE, cx))
            .when(self.can_correct_last(), |d| {
                d.child(
                    chip("quick again", "Correct last", false)
                        .on_click(Self::act(cx, Self::quick_again)),
                )
            })
            .child(
                chip("quick form", "All fields", false)
                    .on_click(Self::act(cx, Self::quick_to_form)),
            )
    }

    fn choose_place(&mut self, hz: f64, mode: &str) {
        self.set_quick_place(hz, mode);
        self.tablet.sheet = None;
        self.edit(LINE);
    }

    /// The frequency as radios show it. A click on it lets one type another, the arrow opens the list.
    fn place_box(&self, hz: Option<f64>, cx: &mut Context<Self>) -> Stateful<Div> {
        let editing = self.editing == Some(TYPED);
        let open = self.tablet.sheet == Some(Sheet::LogPlaces);
        let label = match self.quick_by_hand() || hz.is_none() {
            true => "Frequency",
            false => "Frequency of the receiver",
        };
        let look = theme();
        let typed = self.text(TYPED).to_string();
        let large = row()
            .h(px(wide(34.0)))
            .text_size(px(letters(31.0)))
            .line_height(px(wide(34.0)))
            .font_family(look.numbers.clone())
            .font_weight(BOLD)
            .text_color(rgb(hue().text_strong));
        let caret = || self.quick_caret(TYPED, 26.0);
        let large = match hz {
            _ if editing && !typed.is_empty() => large.child(typed).child(caret()),
            Some(hz) => {
                let hz = format!("{hz:07.0}");
                let (mhz, rest) = hz.split_at(hz.len() - 6);
                large
                    .when(editing, |d| {
                        d.child(caret()).text_color(rgb(hue().text_dim))
                    })
                    .child(format!("{mhz}.{}", &rest[..3]))
                    .child(dim(format!(".{}", &rest[3..])))
            }
            None => large
                .when(editing, |d| d.child(caret()))
                .child(dim("---.---")),
        };
        let unit = dim("MHz")
            .pl(px(tight(10.0)))
            .text_size(px(normal()))
            .font_family(look.font.clone());
        let digits = value_box(label, TYPED, editing)
            .w(px(wide(290.0)))
            .rounded_r_none()
            .overflow_hidden()
            .children(editing.then(|| self.typed_place(TYPED)))
            .child(large.child(unit))
            .on_click(Self::act(cx, Self::type_frequency));
        let arrow = row()
            .id("log places")
            .relative()
            .flex_none()
            .justify_center()
            .w(px(tight(48.0)))
            .h(px(tight(66.0)))
            .rounded_r(px(tight(11.0)))
            .bg(rgb(if open { hue().selected } else { hue().button }))
            .when(open, |d| d.text_color(rgb(hue().selected_text)))
            .cursor_pointer()
            .child(DOWN);
        let both = row()
            .id("log place")
            .flex_none()
            .child(digits)
            .child(self.sheet_button("log places", Sheet::LogPlaces, arrow, cx));
        // The list stands below the whole box.
        self.opens("log place", both)
    }

    fn mode_box(&self, mode: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.tablet.sheet == Some(Sheet::LogModes);
        let value = row()
            .h(px(wide(34.0)))
            .gap(px(tight(12.0)))
            .child(
                bold(mode)
                    .flex_1()
                    .text_size(px(letters(26.0)))
                    .line_height(px(wide(34.0)))
                    .text_color(rgb(hue().text_strong)),
            )
            .child(DOWN);
        let value = value_box("Mode", "log modes", open)
            .w(px(wide(146.0)))
            .child(value);
        self.sheet_button("log modes", Sheet::LogModes, value, cx)
    }

    /// Saved frequencies on the bands of radio amateurs.
    fn saved_places(&self) -> Vec<(f64, &'static str, String)> {
        let saved = self.memories.iter();
        saved
            .filter(|m| band_of(m.frequency).is_some())
            .map(|m| {
                let mode = match m.mode.label() {
                    "NFM" => "FM",
                    mode => mode,
                };
                (m.frequency, mode, m.name.clone())
            })
            .collect()
    }

    pub(super) fn places_sheet(&self, cx: &mut Context<Self>) -> Div {
        let place = self.quick_place().ok();
        let by_hand = self.quick_by_hand();
        let receiver = self.receiver().map(|rx| {
            let about = format!("{} {}", short(self.on_air(rx)), rx.mode.label());
            choice_line("as receiver", "As the receiver".into(), about, !by_hand).on_click(
                Self::act(cx, |s| {
                    s.quick_from_receiver();
                    s.tablet.sheet = None;
                    s.edit(LINE);
                }),
            )
        });
        let mut line = |id: ElementId, hz: f64, mode: String, about: String| {
            let here = place.as_ref().is_some_and(|p| p.0 == hz && p.1 == mode);
            choice_line(id, format!("{} {mode}", short(hz)), about, by_hand && here)
                .on_click(Self::act(cx, move |s| s.choose_place(hz, &mode)))
        };
        let recent = self.recent_places();
        let used = recent.iter().enumerate().map(|(i, (hz, mode))| {
            let mut entry = Entry::default();
            entry.set_frequency(*hz);
            line(("used", i).into(), *hz, mode.clone(), entry.band())
        });
        let used: Vec<_> = used.collect();
        // What was used is not shown twice.
        let new = |s: &(f64, &str, String)| !recent.iter().any(|r| r.0 == s.0 && r.1 == s.1);
        let saved = self.saved_places().into_iter().filter(new).enumerate();
        let saved =
            saved.map(|(i, (hz, mode, name))| line(("saved", i).into(), hz, mode.into(), name));
        let saved: Vec<_> = saved.collect();
        let part = |name: &'static str, lines: Vec<Stateful<Div>>| {
            let head = above(name).pb(px(4.0));
            (!lines.is_empty()).then(|| column().child(head).children(lines))
        };
        column()
            .child(self.sheet_head("Frequency", cx))
            .children(receiver)
            .children(part("Used in the logbook", used))
            .children(part("Saved", saved))
    }

    pub(super) fn modes_sheet(&self, cx: &mut Context<Self>) -> Div {
        let mode = self.quick_place().map_or(String::new(), |p| p.1);
        // In the logbook NFM is just FM.
        let chosen = if mode == "NFM" { "FM" } else { &mode };
        let lines = OFFERED.map(|m| {
            let id = SharedString::from(format!("log mode {m}"));
            choice_line(id, m.into(), String::new(), m == chosen).on_click(Self::act(
                cx,
                move |s| {
                    s.texts.insert(MODE, m.into());
                    s.unsaved = true;
                    s.tablet.sheet = None;
                    s.edit(LINE);
                },
            ))
        });
        column()
            .child(self.sheet_head("Mode", cx))
            .child(column().children(lines))
    }
}
