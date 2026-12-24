// SPDX-License-Identifier: MPL-2.0

//! Colors and the plain building blocks of every screen.

use gpui::{Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px, rgb, svg};

pub const FONT: &str = "Roboto";

pub const BACKGROUND: u32 = 0x121212;
pub const PANEL: u32 = 0x1e1e1e;
pub const HEAD: u32 = 0x292929;
pub const LINE: u32 = 0x343434;
pub const TEXT: u32 = 0xe4e4e4;
pub const DIM: u32 = 0xa3a3a3;
pub const VALUE: u32 = 0xc8c8c8;
pub const BUTTON: u32 = 0x333333;
pub const SELECTED: u32 = 0xd2d2d2;
pub const ROW: u32 = 0x3d3d3d;
pub const WELL: u32 = 0x0f0f0f;
pub const TRANSMIT: u32 = 0xe63c32;
/// Colors that mark the radios. Nothing else uses them.
pub const RADIOS: [u32; 4] = [0xe6c63c, 0x5fbf63, 0xe58a3c, 0xd77fb4];

pub const BOLD: FontWeight = FontWeight::BOLD;
pub const MEDIUM: FontWeight = FontWeight::MEDIUM;

pub fn icon(name: &str, size: f32, color: u32) -> gpui::Svg {
    svg()
        .path(SharedString::from(format!("icons/{name}")))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

/// A button with a background; `on` marks the chosen one of a group.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(27.0))
        .min_w(px(44.0))
        .px(px(9.0))
        .rounded(px(2.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .bg(rgb(if on { SELECTED } else { BUTTON }))
        .text_color(rgb(if on { 0x111111 } else { TEXT }))
        .when(!on, |d| d.hover(|d| d.bg(rgb(0x414141))))
        .child(label.into())
}

/// A button without a background.
pub fn flat(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(24.0))
        .px(px(7.0))
        .rounded(px(2.0))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(0x3b3b3b)))
        .child(label.into())
}

pub fn close(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(26.0))
        .h(px(24.0))
        .rounded(px(2.0))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(0x3b3b3b)))
        .child(icon("close", 14.0, DIM))
}

pub fn checkbox(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.0))
        .rounded(px(2.0))
        .border_1()
        .border_color(rgb(if on { 0xc4c4c4 } else { 0x6a6a6a }))
        .bg(rgb(if on { 0xc4c4c4 } else { 0x2c2c2c }))
        .cursor_pointer()
        .when(on, |d| d.child(icon("check", 12.0, 0x111111)))
}

/// Color of a radio.
pub fn square(color: u32, size: f32) -> Div {
    div().flex_none().size(px(size)).bg(rgb(color))
}

pub fn row() -> Div {
    div().flex().items_center()
}

pub fn column() -> Div {
    div().flex().flex_col()
}

pub fn bold(text: impl Into<SharedString>) -> Div {
    div().font_weight(BOLD).child(text.into())
}

pub fn dim(text: impl Into<SharedString>) -> Div {
    div().text_color(rgb(DIM)).child(text.into())
}

pub fn rule() -> Div {
    div().w_full().h(px(1.0)).flex_none().bg(rgb(LINE))
}
