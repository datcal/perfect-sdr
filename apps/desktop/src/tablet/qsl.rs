// SPDX-License-Identifier: MPL-2.0

//! The screen for QSL cards: the contacts by the state of their card, the card itself, and the designs. What is done
//! with many cards at once is in `records.rs`.

use gpui::{AnyElement, Context, Div, Stateful, div, prelude::*, px, rgb, uniform_list};

use super::*;
use crate::card::SIZE;
use crate::phone::log::joined;
use crate::records::PILE;

/// Room for the lines and buttons below the large card.
const BELOW: f32 = 170.0;

fn line_height() -> f32 {
    sized(64.0, 50.0)
}

/// A small box to choose a line of a list.
pub fn tick(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let (line, back) = match on {
        true => (hue().selected, hue().selected),
        false => (hue().mark, hue().input),
    };
    let size = sized(24.0, 17.0);
    // Easier to hit than the box looks.
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .w(px(sized(44.0, 30.0)))
        .h_full()
        .cursor_pointer()
        .child(
            row()
                .justify_center()
                .size(px(size))
                .rounded(px(4.0))
                .border_1()
                .border_color(rgb(line))
                .bg(rgb(back))
                .when(on, |d| {
                    d.child(icon("check", size - 4.0, hue().selected_text))
                }),
        )
}

impl Station {
    pub(super) fn qsl_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let upright = self.is_upright();
        let head = self
            .head(Some("QSL cards"), cx)
            .child(self.log_search(true, cx).w(px(wide(240.0))))
            .children(self.own_pill(cx))
            .child(div().flex_1())
            .child(
                pictured("edit card", "edit", "Edit card", false)
                    .on_click(Self::act(cx, Self::open_card_editor)),
            );
        let gap = tight(10.0);
        let room = self.window.0 - RAIL - 2.0 * tight(12.0);
        let narrow = self.window.0 < 1300.0;
        let designs = match (upright, narrow) {
            (true, _) => wide(200.0),
            (_, true) => 210.0,
            _ => 270.0,
        };
        let list = if narrow { 310.0 } else { 380.0 };
        let beside = if upright { 0.0 } else { list + gap };
        let width = room - designs - gap - beside - 2.0 * tight(14.0);
        let high = match upright {
            true => self.window.1 * 0.5,
            false => self.window.1 - head_height() - tight(40.0),
        };
        // As large as it fits with what stands below it.
        let width = width.min((high - tight(BELOW)) * SIZE.0 / SIZE.1);
        let chosen = self.card_design();
        let card = self.large_card(width.max(200.0).floor(), cx);
        let designs = self.design_list(&chosen, designs, cx);
        let list = self.card_list(cx);
        let above = div()
            .flex()
            .min_h_0()
            .gap(px(gap))
            .child(card.flex_1().min_w_0())
            .child(designs);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(gap));
        let body = match upright {
            true => body
                .flex_col()
                .child(above.flex_none().h(px(high)))
                .child(list.flex_1()),
            false => body
                .child(list.flex_none().w(px(if narrow { 310.0 } else { 380.0 })))
                .child(above.flex_1().min_w_0()),
        };
        vec![head.into_any_element(), body.into_any_element()]
    }

    /// The contacts whose cards are in the chosen state, and what can be done with many of them.
    fn card_list(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.contacts_shown();
        let none = self.none_as();
        let empty = match (self.contacts.len(), shown.len(), self.option(PILE)) {
            (0, ..) => Some("No contacts yet. Each contact in your logbook can get a card."),
            (_, 0, _) if !self.text("Search").trim().is_empty() => {
                Some("No contact here fits the search.")
            }
            (_, 0, _) if none.is_some() => none.as_deref(),
            (_, 0, "To make") => Some("Every contact has its card."),
            (_, 0, _) => Some("No card is in this state."),
            _ => None,
        };
        let count = shown.len();
        let rows = uniform_list(
            "cards",
            count,
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    let lines = shown.get(range).unwrap_or_default();
                    lines.iter().map(|i| this.card_line(*i, cx)).collect()
                },
            ),
        );
        card()
            .min_h_0()
            .gap(px(tight(8.0)))
            .child(self.option_segments(PILE, cx))
            .children(empty.map(|e| dim(e.to_string()).p(px(tight(6.0)))))
            .child(rows.flex_1().min_h_0())
            .child(self.many_cards(cx))
    }

    fn card_line(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(c) = self.contacts.get(index) else {
            return div().h(px(line_height())).into_any_element();
        };
        let id = c.id.clone();
        let through = match c.satellite.as_str() {
            "" => c.band.clone(),
            satellite => satellite.into(),
        };
        let state = match c.card {
            "Make card" => "",
            state => state,
        };
        let about = joined([c.date.clone(), through, c.mode.clone()]);
        row()
            .id(("card of", index))
            .w_full()
            .h(px(line_height()))
            .pr(px(tight(10.0)))
            .border_b_1()
            .border_color(rgb(hue().line))
            .cursor_pointer()
            .when(index == self.contact, |d| {
                d.bg(rgb(hue().button)).rounded(px(tight(10.0)))
            })
            .child(
                tick(("tick", index), self.cards.ticked.contains(&c.id)).on_click(cx.listener(
                    move |this, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.tick_card(&id);
                        cx.notify();
                    },
                )),
            )
            .child(two_lines(c.call.clone(), about).flex_1())
            .child(dim(state).text_size(px(small())))
            .on_click(Self::act(cx, move |s| {
                s.contact = index;
                s.editing = None;
            }))
            .into_any_element()
    }

    /// Buttons for all cards that wait, or for those that are ticked.
    fn many_cards(&self, cx: &mut Context<Self>) -> Div {
        let (count, ticked) = self.cards_at_once();
        let words = match (ticked, count) {
            (true, 1) => "1 card chosen".to_string(),
            (true, n) => format!("{n} cards chosen"),
            (_, 0) => "Tick contacts to do something with several cards.".into(),
            (_, 1) => "1 card in this list is to be made".into(),
            (_, n) => format!("{n} cards in this list are to be made"),
        };
        let button = |id: &'static str, picture, name: &'static str| {
            chip(id, "", false)
                .justify_center()
                .gap(px(tight(7.0)))
                .child(icon(picture, wide(17.0), hue().text))
                .child(name)
                .when(count == 0, |d| d.opacity(0.4))
        };
        let buttons = [
            button("save cards", "save", "Save").on_click(Self::act(cx, Self::ask_save_cards)),
            button("print cards", "print", "Print").on_click(Self::act(cx, Self::ask_print_cards)),
            button("cards sent", "check", "Mark sent")
                .on_click(Self::act(cx, Self::ask_mark_cards)),
        ];
        column()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(
                row()
                    .min_h(px(tight(32.0)))
                    .gap(px(tight(6.0)))
                    .child(dim(words).flex_1().text_size(px(small())))
                    .children(ticked.then(|| {
                        chip("no ticks", "Clear", false)
                            .on_click(Self::act(cx, |s| s.cards.ticked.clear()))
                    }))
                    .children(self.info("Many cards", cx)),
            )
            .child(columns(3, buttons))
    }

    /// The card of the chosen contact, and what one does with it.
    fn large_card(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let contact = self.contacts.get(self.contact).cloned();
        let known = contact.is_some();
        let c = contact.unwrap_or_else(crate::cards::example);
        let picture = self.card_in(&self.card_design(), width, &c);
        let frame = card()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(tight(12.0)))
            .child(picture);
        if !known {
            let words = match self.has_several_callsigns() {
                true => format!(
                    "The card of {}. Log a contact and its card is shown here.",
                    self.text("Callsign").trim()
                ),
                false => "An example. Log a contact and its card is shown here.".into(),
            };
            return frame.child(dim(words));
        }
        let who = joined([c.name.clone(), c.grid.clone(), self.how_far(&c)]);
        let (sent, received) = (c.card_sent, c.card == "Received");
        let (id, same) = (c.id.clone(), c.id.clone());
        let button = |id: &'static str, picture, name: &'static str| {
            chip(id, "", false)
                .gap(px(tight(7.0)))
                .child(icon(picture, wide(17.0), hue().text))
                .child(name)
        };
        let deeds = wrap([
            button("save card", "save", "Save as picture")
                .on_click(Self::act(cx, Self::save_selected_card)),
            button("print card", "print", "Print").on_click(cx.listener(
                |this, _: &gpui::ClickEvent, _, cx| {
                    this.print_selected_card(cx);
                    cx.notify();
                },
            )),
            chip("sent", "Card sent", sent).on_click(Self::act(cx, move |s| {
                s.alter(&id, |c, today| c.set_card_sent(!sent, today))
            })),
            chip("received", "Card received", received).on_click(Self::act(cx, move |s| {
                s.alter(&same, |c, today| c.set_card_received(!received, today))
            })),
        ]);
        frame.child(
            column()
                .flex_none()
                .w(px(width))
                .gap(px(tight(10.0)))
                .child(
                    row()
                        .gap(px(tight(10.0)))
                        .child(headline(c.call.clone()).flex_none())
                        .child(dim(who).flex_1().truncate())
                        .children(self.info("Card actions", cx)),
                )
                .child(deeds),
        )
    }
}
