// SPDX-License-Identifier: MPL-2.0

//! What the pages of a phone are made of: titles, rows, chips and switches, all large enough for a finger.

use gpui::{
    AnyElement, Context, Div, ElementId, MouseButton, MouseDownEvent, SharedString, Stateful, div,
    prelude::*, px, relative, rgb,
};

use super::Page;
use crate::station::*;
use crate::theme::*;

/// Height of a button and of the line at the top.
pub const HIGH: f32 = 44.0;
/// Space at the left and the right of a page.
pub const SIDES: f32 = 16.0;
/// What a switch that is on shows, in every theme.
const ON: u32 = 0x4caf62;

/// The corners of buttons and cards. A theme can make them rounder, but not sharp.
fn corner() -> f32 {
    theme().button_radius.max(10.0)
}

/// A button for one thing of several, or one that stands alone.
pub fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    button(id, label, on)
        .flex_none()
        .px(px(14.0))
        .h(px(HIGH - 2.0))
        .rounded(px(corner()))
}

/// The same with a picture.
pub fn chip_icon(id: impl Into<ElementId>, picture: &'static str, on: bool) -> Stateful<Div> {
    let color = if on { hue().selected_text } else { hue().text };
    chip(id, "", on)
        .px(px(0.0))
        .child(icon(picture, 21.0, color))
}

pub fn card() -> Div {
    column()
        .flex_none()
        .mx(px(12.0))
        .p(px(14.0))
        .rounded(px(corner() + 2.0))
        .bg(rgb(hue().panel))
}

/// What the rows below have in common.
pub fn caption(text: impl Into<SharedString>) -> Div {
    dim(text)
        .flex_none()
        .px(px(SIDES))
        .pt(px(20.0))
        .pb(px(4.0))
        .text_size(px(14.0))
}

/// Words that explain something.
pub fn remark(text: impl Into<SharedString>) -> Div {
    dim(text).flex_none().px(px(SIDES)).py(px(12.0))
}

/// A line of a page that can be touched. What stands at its right comes later.
pub fn entry(id: impl Into<ElementId>) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .flex_none()
        .min_h(px(54.0))
        .px(px(SIDES))
        .gap(px(12.0))
        .border_b_1()
        .border_color(rgb(hue().line))
        .cursor_pointer()
}

/// A name with something smaller below it.
pub fn two_lines(name: impl Into<SharedString>, about: impl Into<SharedString>) -> Div {
    let about = about.into();
    column()
        .flex_1()
        .min_w_0()
        .py(px(9.0))
        .gap(px(1.0))
        .child(bold(name).truncate().text_size(px(16.0)))
        .when(!about.is_empty(), |d| {
            d.child(dim(about).text_size(px(14.0)))
        })
}

/// The value at the right of a line, and a sign that touching it opens more.
pub fn more(value: impl Into<SharedString>) -> Div {
    row()
        .flex_none()
        .max_w(relative(0.62))
        .gap(px(6.0))
        .text_color(rgb(hue().text_soft))
        .child(div().min_w_0().truncate().child(value.into()))
        .child(icon("after", 13.0, hue().text_dim))
}

/// The part of a switch that can be seen.
pub fn toggle(on: bool) -> Div {
    let back = if on { ON } else { hue().mark };
    row()
        .flex_none()
        .w(px(48.0))
        .h(px(28.0))
        .p(px(3.0))
        .rounded(px(14.0))
        .bg(rgb(back))
        .when(on, |d| d.justify_end())
        .child(div().size(px(22.0)).rounded(px(11.0)).bg(rgb(0xffffff)))
}

/// Chips side by side. They can be moved with the finger if there is no room for all.
pub fn strip(
    id: impl Into<ElementId>,
    chips: impl IntoIterator<Item = Stateful<Div>>,
) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .flex_none()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(5.0))
        .overflow_x_scroll()
        .children(chips)
}

/// Chips in lines of so many, all with the same width.
pub fn chip_grid(chips: Vec<Stateful<Div>>, columns: usize) -> AnyElement {
    let mut chips = chips.into_iter().peekable();
    let mut lines = Vec::new();
    while chips.peek().is_some() {
        let mut line: Vec<_> = chips.by_ref().take(columns).map(Some).collect();
        line.resize_with(columns, || None);
        let line = line.into_iter().map(|c| match c {
            Some(chip) => chip.flex_1().px(px(0.0)).into_any_element(),
            None => div().flex_1().into_any_element(),
        });
        lines.push(row().gap(px(7.0)).children(line));
    }
    column()
        .flex_none()
        .px(px(SIDES))
        .py(px(5.0))
        .gap(px(7.0))
        .children(lines)
        .into_any_element()
}

/// A tile with a name and something smaller below it, for a grid.
pub fn tile(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    about: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let soft = if on {
        hue().selected_text
    } else {
        hue().text_dim
    };
    chip(id, "", on)
        .flex_col()
        .h(px(60.0))
        .overflow_hidden()
        // The empty label of the button takes no place.
        .line_height(px(0.0))
        .child(bold(name).flex_none().line_height(px(21.0)))
        .child(
            div()
                .flex_none()
                .text_size(px(13.0))
                .line_height(px(17.0))
                .text_color(rgb(soft))
                .child(about.into()),
        )
}

/// Two or three things of which one is chosen, as wide as the page.
pub fn segments(chips: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    let chips = chips.into_iter().map(|c| c.flex_1().px(px(4.0)));
    row()
        .flex_none()
        .mx(px(12.0))
        .my(px(5.0))
        .p(px(3.0))
        .gap(px(3.0))
        .rounded(px(corner() + 3.0))
        .bg(rgb(hue().panel))
        .children(chips)
}

/// The large buttons at the lower end of a page, where the thumb is.
pub fn large_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    chip(id, label, on)
        .flex_1()
        .h(px(50.0))
        .text_size(px(17.0))
        .font_weight(MEDIUM)
}

/// How much of something is there, 0 to 1.
pub fn bar(part: f32, color: u32) -> Div {
    div()
        .flex_none()
        .h(px(8.0))
        .rounded(px(4.0))
        .overflow_hidden()
        .bg(rgb(hue().button))
        .child(
            div()
                .h_full()
                .w(relative(part.clamp(0.0, 1.0)))
                .rounded(px(4.0))
                .bg(rgb(color)),
        )
}

impl Station {
    /// Puts large buttons below a page. While something is typed the keyboard needs their place.
    pub fn with_foot(
        &self,
        page: AnyElement,
        buttons: impl IntoIterator<Item = Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let foot = self.editing.is_none().then(|| {
            row()
                .relative()
                .flex_none()
                .px(px(12.0))
                .py(px(8.0))
                .gap(px(8.0))
                .child(Station::stays(cx))
                .children(buttons)
        });
        column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(page)
            .children(foot)
            .into_any_element()
    }

    /// One of several things to choose from in a list.
    pub fn tick_line(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        about: impl Into<SharedString>,
        on: bool,
    ) -> Stateful<Div> {
        entry(id)
            .child(two_lines(name, about))
            .children(on.then(|| icon("check", 20.0, hue().text_strong)))
    }

    pub fn plus_line(
        &self,
        name: impl Into<SharedString>,
        cx: &mut Context<Self>,
        deed: fn(&mut Self),
    ) -> AnyElement {
        let name = name.into();
        entry(name.clone())
            .child(icon("plus", 18.0, hue().text))
            .child(name)
            .on_click(Self::act(cx, deed))
            .into_any_element()
    }

    /// The name of a page that is opened from the bar at the bottom, and its buttons.
    pub fn large_title(
        &self,
        name: &'static str,
        buttons: impl IntoIterator<Item = Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .flex_none()
            .relative()
            .h(px(58.0))
            .px(px(12.0))
            .child(Station::stays(cx))
            .gap(px(8.0))
            .child(
                bold(name)
                    .flex_1()
                    .pl(px(4.0))
                    .text_size(px(28.0))
                    .line_height(px(36.0))
                    .text_color(rgb(hue().text_strong)),
            )
            .children(buttons)
    }

    /// The line above a page that was opened from another one.
    pub fn small_title(
        &self,
        name: impl Into<SharedString>,
        right: Option<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let side = || row().flex_1().flex_basis(px(0.0)).whitespace_nowrap();
        row()
            .flex_none()
            .relative()
            .h(px(50.0))
            .child(Station::stays(cx))
            .child(
                side().child(
                    row()
                        .id("page back")
                        .h(px(HIGH))
                        .pl(px(12.0))
                        .pr(px(12.0))
                        .gap(px(5.0))
                        .cursor_pointer()
                        .child(icon("before", 17.0, hue().text))
                        .child(self.page_before())
                        .on_click(Self::act(cx, Self::go_back)),
                ),
            )
            .child(
                bold(name)
                    .flex_none()
                    .max_w(relative(0.5))
                    .truncate()
                    .text_size(px(17.0)),
            )
            .child(side().justify_end().children(right))
    }

    /// A page that scrolls below its title.
    pub fn rolls(
        &self,
        name: &'static str,
        title: Div,
        content: impl IntoIterator<Item = AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(
                self.scrolls(
                    name,
                    column()
                        .id(name)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .pb(px(24.0))
                        .children(content),
                    cx,
                ),
            )
            .into_any_element()
    }

    /// A line that switches something. `key` is what it is called everywhere else.
    pub fn switch_line(
        &self,
        label: impl Into<SharedString>,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        entry(key)
            .child(self.label(label, key, cx).flex_1())
            .child(toggle(self.is_on(key)))
            .on_click(Self::act(cx, move |s| s.toggle(key)))
            .into_any_element()
    }

    /// The choices for one option below its name.
    pub fn option_line(
        &self,
        label: &'static str,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chosen = self.option(key);
        let chips: Vec<_> = Self::entries(key)
            .into_iter()
            .map(|o| chip(o, o, o == chosen).on_click(Self::act(cx, move |s| s.set_option(key, o))))
            .collect();
        column()
            .flex_none()
            .pt(px(9.0))
            .pb(px(6.0))
            .border_b_1()
            .border_color(rgb(hue().line))
            .child(div().px(px(SIDES)).child(self.label(label, key, cx)))
            // So many could not be seen side by side, and perhaps not the chosen one either.
            .child(match chips.len() {
                8.. => chip_grid(chips, 4),
                _ => strip(key, chips).into_any_element(),
            })
            .into_any_element()
    }

    /// A line that does something or opens another page.
    pub fn deed_line(
        &self,
        name: &'static str,
        value: impl Into<SharedString>,
        cx: &mut Context<Self>,
        deed: fn(&mut Self),
    ) -> AnyElement {
        entry(name)
            .child(div().flex_none().child(name))
            .child(div().flex_1())
            .child(more(value))
            .on_click(Self::act(cx, deed))
            .into_any_element()
    }

    /// The same for a page of the phone.
    pub(super) fn page_line(
        &self,
        name: &'static str,
        value: impl Into<SharedString>,
        page: Page,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        entry(name)
            .child(div().flex_none().child(name))
            .child(div().flex_1())
            .child(more(value))
            .on_click(Self::act(cx, move |s| s.open_page(page)))
            .into_any_element()
    }

    /// Name and value, nothing to touch.
    pub fn fact_line(
        &self,
        name: impl Into<SharedString>,
        help: &'static str,
        value: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        entry(help)
            .cursor_default()
            .child(self.label(name, help, cx).flex_1())
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(hue().text_soft))
                    .child(value.into()),
            )
            .into_any_element()
    }

    /// A line of a form: its name, and at the right what is typed.
    pub fn typing_line(
        &self,
        label: &'static str,
        name: &'static str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let editing = self.editing == Some(name);
        let text = self.text(name).to_string();
        let blank = text.is_empty() && !editing;
        entry(name)
            .relative()
            .children(editing.then(|| self.typed_place(name)))
            .when(editing, |d| d.border_color(rgb(hue().text_strong)))
            .child(dim(label).flex_none())
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .justify_end()
                    .text_size(px(16.0))
                    .child(match blank {
                        true => div().text_color(rgb(hue().text_faint)).child(empty),
                        false => div().child(text),
                    })
                    .child(self.caret(editing, 18.0)),
            )
            .on_click(Self::act(cx, move |s| s.edit(name)))
    }

    /// The caret behind a text. It blinks twice in a bit more than two seconds.
    pub fn caret(&self, editing: bool, height: f32) -> Div {
        let shown = editing && (self.ticks / 22).is_multiple_of(2);
        div()
            .flex_none()
            .ml(px(1.0))
            .w(px(1.5))
            .h(px(height))
            .when(shown, |d| d.bg(rgb(hue().text_strong)))
    }

    /// Lies over the lower part of the screen, so that what it changes stays in sight.
    pub fn sheet(
        &self,
        insets: gpui::Edges<gpui::Pixels>,
        title: impl Into<SharedString>,
        extra: Option<Stateful<Div>>,
        content: impl IntoIterator<Item = AnyElement>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let done = |s: &mut Self| s.close_sheet();
        let corner = px(corner() + 6.0);
        let sheet = column()
            .id("sheet")
            .occlude()
            .w_full()
            .max_w(px(560.0))
            .max_h(relative(0.62))
            .when(self.window.0 > self.window.1, |d| d.max_h(relative(0.94)))
            .pb(insets.bottom)
            .rounded_tl(corner)
            .rounded_tr(corner)
            .bg(rgb(hue().panel))
            .border_t_1()
            .border_color(rgb(hue().line))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                cx.stop_propagation()
            })
            .child(
                row()
                    .flex_none()
                    .relative()
                    .h(px(50.0))
                    .pl(px(SIDES))
                    .pr(px(4.0))
                    .child(Station::stays(cx))
                    .child(
                        bold(title)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(17.0)),
                    )
                    .children(extra)
                    .child(flat("done", "Done").on_click(Self::act(cx, done))),
            )
            .child(
                self.scrolls(
                    "sheet content",
                    column()
                        .id("sheet content")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .pb(px(14.0))
                        .children(content),
                    cx,
                ),
            );
        Self::cover("sheet cover", cx, done)
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .child(sheet)
    }

    /// A slider with its name and value, for a sheet.
    pub fn sheet_slider(
        &self,
        name: &'static str,
        slider: Slider,
        value: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_none()
            .px(px(SIDES))
            .py(px(5.0))
            .child(self.slider_row(name, slider, value, cx))
            .into_any_element()
    }
}
