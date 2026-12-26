// SPDX-License-Identifier: MPL-2.0

//! The logbook: all contacts as a table, the chosen one with its card and its place on the map beside it.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb, uniform_list};

use super::*;
use crate::own::{LOGGED_AS, OF_CONTACT};
use crate::phone::log::{Line, OF_ME, by_day, day_words, joined};
use crate::records::{Contact, FileWish};
use crate::screen::mhz;
use crate::windows::{Inside, Module};

/// Height of a line of the table.
fn table_height() -> f32 {
    sized(50.0, 36.0)
}
/// Height of the line that says when somebody was last heard.
const KNOWN: f32 = 46.0;

/// Name and width of a column, and what stands there. The width only counts against that of the others.
type Column = (&'static str, f32, fn(&Station, &Contact) -> String);

const COLUMNS: [Column; 11] = [
    ("UTC", 56.0, |_, c| c.time.clone()),
    ("Call", 106.0, |_, c| c.call.clone()),
    ("Name", 84.0, |_, c| c.name.clone()),
    ("Band", 58.0, |_, c| c.band.clone()),
    ("MHz", 88.0, |_, c| c.mhz.clone()),
    ("Mode", 56.0, |_, c| c.mode.clone()),
    ("Sent / rcvd", 88.0, |_, c| {
        format!("{} / {}", c.sent, c.received)
    }),
    ("Grid", 70.0, |_, c| c.grid.clone()),
    ("km", 52.0, |s, c| {
        let far = s.km_of(c);
        far.map_or(String::new(), |km| format!("{km:.0}"))
    }),
    ("Satellite", 78.0, |_, c| c.satellite.clone()),
    ("Card", 86.0, |_, c| c.card.into()),
];

/// What a computer shows of each contact by itself.
const SHORT: [&str; 6] = ["UTC", "Call", "Name", "Band", "Mode", "Card"];

/// The columns that are left out. The contact beside the table has all of it.
fn left_out(width: f32, upright: bool, writing: bool) -> &'static [&'static str] {
    match (writing, width < wide(1250.0)) {
        (true, true) => &["MHz", "Sent / rcvd", "Satellite", "Card", "Name", "km"],
        (true, false) => &["MHz", "Sent / rcvd", "Satellite", "Card"],
        _ if upright && width < wide(900.0) => &["MHz", "Satellite", "km"],
        _ if upright => &["MHz"],
        (_, true) => &["MHz", "Satellite", "Card"],
        _ => &["Satellite"],
    }
}

impl Station {
    pub(super) fn logbook_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.tablet.contact_map {
            return vec![self.whole_map(cx)];
        }
        // Other parts of the app begin a contact by going into its first field, or change one.
        if self.changing.is_some() || self.editing.is_some_and(|f| FORM.contains(&f)) {
            self.tablet.writing = true;
        }
        let writing = self.tablet.writing;
        let upright = self.is_upright();
        let head = match desk() {
            true => self.log_desk_head(cx),
            false => self.log_head(cx),
        };
        let quick = (!writing).then(|| self.quick_card(cx));
        let table = self.log_table(cx);
        let beside = match writing {
            true => self.write_card(cx).into_any_element(),
            false if desk() && !upright => self.contact_desk(cx),
            false => self.contact_beside(cx),
        };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .when(upright, |d| match writing {
                // The keyboard takes the lower half.
                true => d.flex_col_reverse(),
                false => d.flex_col(),
            })
            .child(table)
            .child(beside);
        let mut page = vec![head.into_any_element()];
        page.extend(quick.map(IntoElement::into_any_element));
        page.push(body.into_any_element());
        page
    }

    pub(super) fn log_search(&self, narrow: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let editing = self.editing == Some("Search");
        let typed = self.text("Search").to_string();
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
        let empty = if narrow {
            "Search"
        } else {
            "Search call, name, grid"
        };
        row()
            .id("Search")
            .relative()
            .flex_shrink(1.0)
            .w(px(wide(300.0)))
            .min_w(px(wide(90.0)))
            .h(px(tight(44.0)))
            .px(px(tight(14.0)))
            .gap(px(tight(8.0)))
            .rounded(px(tight(12.0)))
            .bg(rgb(hue().header))
            .overflow_hidden()
            .cursor_pointer()
            .when(editing, |d| {
                d.border_1().border_color(rgb(hue().text_strong))
            })
            .children(editing.then(|| self.typed_place("Search")))
            .child(icon("zoom", wide(19.0), hue().text_dim))
            .child(match typed.is_empty() && !editing {
                true => dim(empty),
                false => div().child(typed.clone()),
            })
            .child(
                div()
                    .flex_none()
                    .w(px(2.0))
                    .h(px(tight(19.0)))
                    .ml(px(tight(-6.0)))
                    .when(caret, |d| d.bg(rgb(hue().text_strong))),
            )
            .child(div().flex_1())
            .when(!typed.is_empty(), |d| {
                d.child(close("clear search").on_click(Self::act(cx, |s| {
                    s.texts.insert("Search", String::new());
                })))
            })
            .on_click(Self::act(cx, |s| {
                s.tablet.writing = false;
                s.edit("Search")
            }))
    }

    /// Shows only the contacts of the callsign in use, or all.
    pub(super) fn own_pill(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (label, on, next) = self.own_filter()?;
        let button = pill("own filter", label, on);
        Some(button.on_click(Self::act(cx, move |s| s.set_option(LOGGED_AS, next))))
    }

    /// The card for a callsign that has no contact yet.
    pub(super) fn first_card(&self, width: f32) -> Option<Div> {
        self.none_as()?;
        let card = self.card_in(&self.card_design(), width, &crate::cards::example());
        let call = self.text("Callsign").trim();
        let words = dim(format!("The card of {call} looks like this."));
        Some(column().gap(px(tight(8.0))).child(card).child(words))
    }

    fn log_head(&self, cx: &mut Context<Self>) -> Div {
        let room = self.window.0;
        let (narrow, close) = (room < wide(1250.0), room < wide(900.0));
        let search = self.log_search(narrow, cx);
        let mut filter = |name: &'static str, key: &'static str| {
            let chosen = self.option(key);
            let label = match (narrow, chosen) {
                (true, "All") => format!("{name} {DOWN}"),
                (true, chosen) => format!("{chosen} {DOWN}"),
                (false, chosen) => format!("{name}: {chosen} {DOWN}"),
            };
            self.list_button(key, pill(key, label, narrow && chosen != "All"), cx)
                .when(close, |d| d.px(px(10.0)))
        };
        let mut filters = vec![
            filter("Band", "Band"),
            filter("Mode", "Contact mode"),
            filter("Card", "Card state"),
        ];
        if self.logs_several() {
            filters.push(filter("As", LOGGED_AS));
        }
        self.head(Some("Logbook"), cx)
            .child(search)
            .child(div().flex_1())
            .children(filters)
            .child(pill("map", "Map", false).on_click(Self::act(cx, |s| {
                s.tablet.contact_map = true;
                s.editing = None;
            })))
            .child(self.sheet_button(
                "log more",
                Sheet::LogMore,
                round(
                    "log more",
                    "more",
                    self.tablet.sheet == Some(Sheet::LogMore),
                ),
                cx,
            ))
    }

    fn log_cells(&self, cell: impl Fn(&Column) -> Div) -> Div {
        let out = left_out(self.window.0, self.is_upright(), self.tablet.writing);
        let short = desk() && !self.is_on(ALL_COLUMNS);
        let cells = COLUMNS
            .iter()
            .filter(move |c| !out.contains(&c.0) && (!short || SHORT.contains(&c.0)));
        row()
            .w_full()
            .px(px(tight(10.0)))
            .gap(px(tight(8.0)))
            .whitespace_nowrap()
            .children(cells.map(|c| {
                cell(c)
                    .flex_grow(c.1)
                    .flex_basis(px(c.1 * 0.6))
                    .min_w_0()
                    .truncate()
            }))
    }

    fn log_table(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.contacts_shown();
        let none = self.none_as();
        let empty = match (self.contacts.len(), shown.len()) {
            (0, _) => Some(match desk() {
                true => {
                    "No contacts yet. Write the first one, or import an ADIF file from another logbook under More."
                }
                false => {
                    "No contacts yet. Write the first one, or import an ADIF file from another logbook under the three dots."
                }
            }),
            (_, 0) if none.is_some() => none.as_deref(),
            (_, 0) if self.tablet.writing && self.text("Search").trim().is_empty() => {
                Some("No earlier contact with this callsign.")
            }
            (_, 0) => Some("No contact fits the search and what is chosen above."),
            _ => None,
        };
        let problem = self.records.problem();
        let lines = by_day(&shown, &self.contacts);
        let rows = uniform_list(
            "contacts",
            lines.len(),
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    let lines = lines.get(range).unwrap_or_default();
                    lines.iter().map(|l| this.table_line(*l, cx)).collect()
                },
            ),
        );
        let head = self
            .log_cells(|c| div().child(c.0))
            .flex_none()
            .h(px(tight(38.0)))
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim));
        card()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .px(px(tight(8.0)))
            .py(px(tight(4.0)))
            .gap(px(0.0))
            .child(head)
            .children(problem.map(|p| dim(p).px(px(tight(10.0))).py(px(tight(8.0)))))
            .children(empty.map(|e| dim(e.to_string()).px(px(tight(10.0))).py(px(tight(8.0)))))
            .child(rows.flex_1().min_h_0())
    }

    fn table_line(&self, line: Line, cx: &mut Context<Self>) -> AnyElement {
        let (Line::Day(i) | Line::Contact(i)) = line;
        let Some(c) = self.contacts.get(i) else {
            return div().h(px(table_height())).into_any_element();
        };
        if line == Line::Day(i) {
            return row()
                .w_full()
                .h(px(table_height()))
                .items_end()
                .px(px(tight(10.0)))
                .pb(px(tight(8.0)))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(dim(day_words(&c.date, now())))
                .into_any_element();
        }
        self.log_cells(|(name, _, words)| {
            let cell = div().child(words(self, c));
            match *name {
                "Call" => cell.font_weight(BOLD).text_color(rgb(hue().text_strong)),
                "Card" if c.card != "Make card" => cell.text_color(rgb(hue().text_dim)),
                _ => cell,
            }
        })
        .id(("contact", i))
        .h(px(table_height()))
        .border_b_1()
        .border_color(rgb(hue().line))
        .cursor_pointer()
        .when(i == self.contact, |d| {
            d.bg(rgb(hue().button)).rounded(px(tight(10.0)))
        })
        .on_click(Self::act(cx, move |s| {
            s.contact = i;
            // A contact that is being corrected stays what it is.
            if s.changing.is_none() {
                s.tablet.writing = false;
                s.editing = None;
            }
        }))
        .into_any_element()
    }

    /// The card of the chosen contact with everything one does with it, and its place on the map.
    fn contact_beside(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let upright = self.is_upright();
        let frame =
            div()
                .flex()
                .flex_none()
                .min_h_0()
                .gap(px(tight(10.0)))
                .map(|d| match upright {
                    true => d.w_full().h(px(tight(492.0))),
                    false => d.flex_col().w(px(wide(388.0))),
                });
        let Some(c) = self.contacts.get(self.contact).cloned() else {
            return frame
                .child(
                    card().flex_1().child(
                        self.first_card(wide(388.0) - 2.0 * tight(14.0))
                            .unwrap_or_else(|| dim("The chosen contact is shown here.")),
                    ),
                )
                .into_any_element();
        };
        let inside = Inside {
            module: Module::Card,
            bare: true,
        };
        // The card is drawn 12 pixels away from each side.
        let width = wide(if upright { 392.0 } else { 360.0 }) + 24.0;
        let picture = self.within_area(inside, (width, width * 2.0), |s| s.card_picture(&c));
        let designs = self.design_chips(cx);
        let (sent, received) = (c.card_sent, c.card == "Received");
        let (id, same) = (c.id.clone(), c.id.clone());
        let buttons = [
            chip("save card", "", false)
                .h(px(tight(44.0)))
                .gap(px(tight(8.0)))
                .child(icon("save", wide(19.0), hue().text))
                .child("Save as picture")
                .on_click(Self::act(cx, Self::save_selected_card)),
            chip("print card", "", false)
                .h(px(tight(44.0)))
                .gap(px(tight(8.0)))
                .child(icon("print", wide(19.0), hue().text))
                .child("Print")
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.print_selected_card(cx);
                    cx.notify();
                })),
        ];
        let card = card()
            .id("card")
            .flex_none()
            .when(upright, |d| d.w(px(wide(420.0))))
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .child(headline(c.call.clone()))
                    .child(chip("change", "Change", false).on_click(Self::act(cx, |s| {
                        s.change_contact();
                        s.tablet.writing = true;
                    }))),
            )
            .child(div().relative().flex_none().child(picture).child(corners(
                10.0,
                hue().panel,
                None,
            )))
            .child(designs)
            .child(columns(2, buttons))
            .child(
                row()
                    .flex_none()
                    .gap(px(tight(10.0)))
                    .child(self.label("Card sent", "Card actions", cx).flex_1())
                    .child(checkbox("sent", sent).on_click(Self::act(cx, move |s| {
                        s.alter(&id, |c, today| c.set_card_sent(!sent, today))
                    })))
                    .child(div().pl(px(tight(12.0))).child("Received"))
                    .child(
                        checkbox("received", received).on_click(Self::act(cx, move |s| {
                            s.alter(&same, |c, today| c.set_card_received(!received, today))
                        })),
                    ),
            );
        let who = joined([c.name.clone(), c.grid.clone(), self.how_far(&c)]);
        let map = self.contact_globe(cx).0;
        let map = column()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(map)
            .child(rounded_off(tight(14.0), None))
            .child(
                chip("open map", "", false)
                    .absolute()
                    .left(px(tight(10.0)))
                    .bottom(px(tight(10.0)))
                    .bg(clear(hue().panel, 0xe6))
                    .child(if who.is_empty() {
                        "No grid".into()
                    } else {
                        who
                    })
                    .child(dim(MORE).pl(px(tight(8.0))))
                    .on_click(Self::act(cx, |s| s.tablet.contact_map = true)),
            );
        frame.child(card).child(map).into_any_element()
    }

    /// The fields of a new contact, or of one that is corrected.
    fn write_card(&self, cx: &mut Context<Self>) -> Div {
        let changing = self.changing.is_some();
        let there = self.form_fields();
        let editing = self.editing == Some("Call");
        let caret = editing && (self.ticks / 22).is_multiple_of(2);
        let head = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                headline(if changing {
                    "Change contact"
                } else {
                    "New contact"
                })
                .flex_1(),
            )
            .children(self.info("New contact", cx))
            .child(
                chip("cancel", "Cancel", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.clear_form();
                        s.editing = None;
                        s.tablet.writing = false;
                    })),
            )
            .child(
                chip("save", "Save", true)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.log_contact();
                        if s.changing.is_none() && s.text("Call").is_empty() {
                            s.editing = None;
                            s.tablet.writing = false;
                        }
                    })),
            );
        let call = column()
            .id("Call")
            .relative()
            .flex_none()
            .justify_center()
            .min_h(px(tight(62.0)))
            .px(px(tight(13.0)))
            .py(px(tight(6.0)))
            .rounded(px(tight(11.0)))
            .border_2()
            .border_color(rgb(if editing {
                hue().text_strong
            } else {
                hue().input_line
            }))
            .bg(rgb(hue().input))
            .cursor_pointer()
            .children(editing.then(|| self.typed_place("Call")))
            .child(
                dim("Callsign")
                    .text_size(px(letters(12.0)))
                    .line_height(px(wide(15.0))),
            )
            .child(
                row()
                    .h(px(tight(34.0)))
                    .overflow_hidden()
                    .child(
                        bold(self.text("Call").to_string())
                            .text_size(px(letters(27.0)))
                            .line_height(px(wide(34.0)))
                            .text_color(rgb(hue().text_strong)),
                    )
                    .child(
                        div()
                            .w(px(2.0))
                            .h(px(tight(27.0)))
                            .when(caret, |d| d.bg(rgb(hue().text_strong))),
                    ),
            )
            .on_click(Self::act(cx, |s| s.edit("Call")));
        let given = |label: &'static str, value: String| {
            column()
                .id(label)
                .min_h(px(tight(54.0)))
                .justify_center()
                .px(px(tight(13.0)))
                .rounded(px(tight(11.0)))
                .bg(rgb(hue().header))
                .child(
                    dim(label)
                        .text_size(px(letters(12.0)))
                        .line_height(px(wide(15.0))),
                )
                .child(div().truncate().child(value))
        };
        let field = |name: &'static str, empty: &'static str, cx: &mut Context<Self>| {
            self.named_field(name, name, empty, cx)
        };
        // What is not typed comes from the radio and the clock.
        let mut rest = Vec::new();
        if there.contains(&"MHz") {
            rest.push(field("MHz", "145.500", cx));
            rest.push(field("Mode", "FM", cx));
        } else if let Some(rx) = self.receiver() {
            let place = format!("{}, {}", mhz(self.on_air(rx)), rx.mode.label());
            rest.push(given("From the radio", place));
        }
        if there.contains(&"Date") {
            rest.push(field("Date", "Year-month-day", cx));
            rest.push(field("UTC", "16:52", cx));
        } else {
            rest.push(given("Time", format!("Now, {} UTC", &clock()[..5])));
        }
        let known = (!changing).then(|| self.known_line(cx)).flatten();
        let first = row()
            .items_stretch()
            .gap(px(tight(10.0)))
            .child(field("Sent", "", cx).flex_1())
            .child(field("Received", "", cx).flex_1())
            .child(
                field("Name", "", cx)
                    .flex_grow(2.0)
                    .flex_basis(px(wide(10.0))),
            );
        let upright = self.is_upright();
        let narrow = self.window.0 < wide(1250.0);
        let fields = column()
            .id("write contact")
            .pr(px(tight(12.0)))
            .min_h_0()
            .gap(px(tight(10.0)))
            .overflow_y_scroll()
            .child(call)
            // Its place is kept free, so that the fields stay where they are while one types.
            .when(!changing, |d| {
                d.child(
                    row()
                        .flex_none()
                        .h(px(tight(KNOWN)))
                        .overflow_hidden()
                        .children(known),
                )
            })
            .child(first)
            .child(columns(
                2,
                [
                    field("Grid", "Such as JO40", cx),
                    field("Satellite", "None", cx),
                ],
            ))
            .child(field("Comment", "", cx))
            .child(columns(2, rest))
            .children(self.own_choice(cx));
        // Save stays in sight however far the fields are scrolled.
        card()
            .flex_none()
            .map(|d| match upright {
                true => d.w_full().max_h(px(tight(480.0))),
                false => d.w(px(if narrow { 520.0 } else { 560.0 })),
            })
            .child(head)
            .child(self.scrolls("write contact", fields, cx))
    }

    /// The own callsign of the contact in the fields, if there are several.
    fn own_choice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let all = self.form_callsigns();
        let chips = all.iter().map(|(call, on)| {
            let chosen = call.clone();
            let id = SharedString::from(format!("own {call}"));
            chip(id, call.clone(), *on)
                .on_click(Self::act(cx, move |s| s.choose_form_callsign(&chosen)))
        });
        let chips: Vec<_> = chips.collect();
        let label = self
            .label(OF_ME, OF_CONTACT, cx)
            .text_size(px(small()))
            .text_color(rgb(hue().text_dim));
        (!all.is_empty()).then(|| {
            column()
                .flex_none()
                .gap(px(tight(6.0)))
                .child(label)
                .child(wrap(chips))
        })
    }

    /// All contacts on a map that fills the screen.
    fn whole_map(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (map, (who, about)) = self.contact_globe(cx);
        let mut choose = |id: &'static str, key: &'static str| {
            let chosen = Some(self.option(key));
            let all = Self::entries(key).into_iter().map(|o| (o, o));
            Self::segments(id, all, chosen, cx, move |s, o| s.set_option(key, o)).occlude()
        };
        let filters = [choose("bands", "Band"), choose("modes", "Contact mode")];
        let narrow = self.window.0 < wide(1250.0);
        column()
            .relative()
            .flex_1()
            .min_h_0()
            .child(map)
            .child(
                row()
                    .absolute()
                    .left(px(tight(14.0)))
                    .top(px(tight(12.0)))
                    .gap(px(tight(8.0)))
                    .items_start()
                    .child(
                        pill("back to the log", "\u{2039} Logbook", false)
                            .occlude()
                            .on_click(Self::act(cx, |s| s.tablet.contact_map = false)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(tight(8.0)))
                            .when(narrow, |d| d.flex_col().items_start())
                            .children(filters),
                    ),
            )
            .child(
                round("center", "center", false)
                    .absolute()
                    .right(px(tight(14.0)))
                    .bottom(px(tight(14.0)))
                    .occlude()
                    .on_click(Self::act(cx, Self::center_globe)),
            )
            .child(
                row()
                    .absolute()
                    .occlude()
                    .left(px(tight(14.0)))
                    .bottom(px(tight(14.0)))
                    .w(px(wide(440.0)))
                    .p(px(tight(14.0)))
                    .gap(px(tight(10.0)))
                    .rounded(px(tight(14.0)))
                    .bg(clear(hue().panel, 0xf0))
                    .child(two_lines(who, about))
                    .child(
                        chip("open", "Open", false)
                            .h(px(tight(44.0)))
                            .on_click(Self::act(cx, |s| s.tablet.contact_map = false)),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn log_sheet(&self, cx: &mut Context<Self>) -> Div {
        let deed =
            |picture: &'static str, name: String, run: fn(&mut Self), cx: &mut Context<Self>| {
                line()
                    .id(picture)
                    .cursor_pointer()
                    .child(icon(picture, wide(20.0), hue().text))
                    .child(name)
                    .on_click(Self::act(cx, move |s| {
                        s.tablet.sheet = None;
                        run(s)
                    }))
            };
        let call = self.contacts.get(self.contact).map(|c| c.call.clone());
        let count = format!(
            "{} of {} contacts are shown",
            self.contacts_shown().len(),
            self.contacts.len()
        );
        column()
            .child(
                column()
                    .child(deed(
                        "in",
                        "Import ADIF file".into(),
                        |s| s.file_wish = Some(FileWish::Import),
                        cx,
                    ))
                    .child(deed(
                        "out",
                        match self.only_logged_as() {
                            Some(call) => format!("Export ADIF file of {call}"),
                            None => "Export ADIF file".into(),
                        },
                        |s| s.file_wish = Some(FileWish::Export),
                        cx,
                    ))
                    .child(deed(
                        "qsl",
                        "QSL cards".into(),
                        |s| s.show(Screen::Cards),
                        cx,
                    ))
                    .child(deed(
                        "cloud",
                        format!("Sync now, {}", self.sync_short().0),
                        Self::press_sync,
                        cx,
                    ))
                    .child(deed(
                        "data",
                        "Back up the logbook".into(),
                        Self::save_backup,
                        cx,
                    ))
                    .children(call.map(|c| {
                        deed("trash", format!("Delete {c}"), Self::ask_delete_contact, cx)
                            .text_color(rgb(hue().transmit_text))
                    })),
            )
            .child(dim(count).text_size(px(small())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_table_leaves_out_columns_that_exist() {
        for (width, upright, writing) in [
            (1366.0, false, false),
            (1366.0, false, true),
            (1194.0, false, false),
            (1194.0, false, true),
            (1024.0, true, false),
            (834.0, true, false),
        ] {
            let out = left_out(width, upright, writing);
            assert!(out.iter().all(|o| COLUMNS.iter().any(|c| c.0 == *o)));
            assert!(!out.contains(&"Call"));
        }
    }
}
