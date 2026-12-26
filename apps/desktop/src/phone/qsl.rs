// SPDX-License-Identifier: MPL-2.0

//! QSL cards: the contacts by the state of their card. A touch opens the contact with its card.

use gpui::{AnyElement, Context, div, prelude::*, px, rgb, uniform_list};

use super::kit::*;
use super::log::joined;
use crate::own::LOGGED_AS;
use crate::records::PILE;
use crate::station::*;
use crate::tablet::qsl::tick;
use crate::theme::*;

const LINE: f32 = 62.0;

impl Station {
    pub fn cards_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let edit =
            chip("edit card", "Edit card", false).on_click(Self::act(cx, Self::open_card_editor));
        let title = self.small_title("QSL cards", Some(edit), cx);
        let chosen = self.option(PILE);
        let own = self.own_filter().map(|(label, on, next)| {
            chip("own filter", label, on)
                .on_click(Self::act(cx, move |s| s.set_option(LOGGED_AS, next)))
        });
        let piles = Self::entries(PILE).into_iter().map(|name| {
            chip(name, name, name == chosen)
                .on_click(Self::act(cx, move |s| s.set_option(PILE, name)))
        });
        let piles = strip("piles", own.into_iter().chain(piles).collect::<Vec<_>>());
        let (count, ticked) = self.cards_at_once();
        let faint = count == 0;
        let deeds = [
            chip("save cards", format!("Save {count}"), false)
                .on_click(Self::act(cx, Self::ask_save_cards)),
            chip("print cards", format!("Print {count}"), false)
                .on_click(Self::act(cx, Self::ask_print_cards)),
            chip("cards sent", "Mark as sent", false).on_click(Self::act(cx, Self::ask_mark_cards)),
        ]
        .map(|c| c.when(faint, |d| d.opacity(0.4)));
        let clear = ticked.then(|| {
            chip("no ticks", "Clear", false).on_click(Self::act(cx, |s| s.cards.ticked.clear()))
        });
        let deeds = strip(
            "many cards",
            deeds.into_iter().chain(clear).collect::<Vec<_>>(),
        );
        let shown = self.contacts_shown();
        let none = self.none_as();
        let words = match (self.contacts.len(), shown.len(), chosen) {
            (0, ..) => Some("No contacts yet. Each contact in your logbook can get a card."),
            (_, 0, _) if none.is_some() => none.as_deref(),
            (_, 0, "To make") => Some("Every contact has its card."),
            (_, 0, _) => Some("No card is in this state."),
            _ => None,
        };
        let rows = uniform_list(
            "cards",
            shown.len(),
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _, cx| {
                    let lines = shown.get(range).unwrap_or_default();
                    lines.iter().map(|i| this.card_entry(*i, cx)).collect()
                },
            ),
        );
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(piles)
            .children(words.map(|w| remark(w.to_string())))
            .children(none.is_some().then(|| {
                // The card for a callsign that has no contact yet.
                let width = (self.window.0 - 2.0 * SIDES).min(420.0);
                let card = self.card_in(&self.card_design(), width, &crate::cards::example());
                row().flex_none().justify_center().py(px(8.0)).child(card)
            }))
            .child(rows.flex_1().min_h_0())
            .child(div().flex_none().py(px(8.0)).child(deeds))
            .into_any_element()
    }

    fn card_entry(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(c) = self.contacts.get(index) else {
            return div().h(px(LINE)).into_any_element();
        };
        let id = c.id.clone();
        entry(("card of", index))
            .h(px(LINE))
            .pl(px(4.0))
            .child(
                tick(("tick", index), self.cards.ticked.contains(&c.id)).on_click(cx.listener(
                    move |this, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.tick_card(&id);
                        cx.notify();
                    },
                )),
            )
            .child(two_lines(
                c.call.clone(),
                joined([c.date.clone(), c.name.clone()]),
            ))
            .child(
                column()
                    .flex_none()
                    .items_end()
                    .text_color(rgb(hue().text_soft))
                    .child(format!("{} {}", c.band, c.mode))
                    .child(match c.card {
                        "Make card" => String::new(),
                        state => state.into(),
                    }),
            )
            .on_click(Self::act(cx, move |s| s.open_contact(index)))
            .into_any_element()
    }
}
