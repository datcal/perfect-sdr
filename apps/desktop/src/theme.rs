// SPDX-License-Identifier: MPL-2.0

//! The plain building blocks of every screen, in the colors and shapes of the theme.

use std::cell::Cell;

use gpui::{
    Background, Bounds, Div, ElementId, FontWeight, PathBuilder, Pixels, SharedString, Stateful,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, size, svg,
};

use crate::themes::{Buttons, Frame, Texture, blend, mix};
pub use crate::themes::{hue, theme};

pub const BOLD: FontWeight = FontWeight::BOLD;
pub const MEDIUM: FontWeight = FontWeight::MEDIUM;

/// Width of the wood at both sides of the main window.
pub const RAIL: f32 = 14.0;

/// A color with this opacity, 0 to 255.
pub fn clear(color: u32, opacity: u32) -> gpui::Rgba {
    gpui::rgba(color << 8 | opacity)
}

thread_local! {
    static PHONE: Cell<bool> = const { Cell::new(false) };
    static TABLET: Cell<bool> = const { Cell::new(false) };
    static DESK: Cell<bool> = const { Cell::new(false) };
    static ROOMY: Cell<bool> = const { Cell::new(false) };
}

/// Whether what is drawn has to fit on a phone. The window decides it before it draws, see `phone.rs`.
pub fn phone() -> bool {
    PHONE.get()
}

pub fn set_phone(on: bool) {
    PHONE.set(on);
}

/// Whether the main window has the menu on the left, on an iPad and on a computer. See `tablet.rs`.
pub fn tablet() -> bool {
    TABLET.get()
}

pub fn set_tablet(on: bool) {
    TABLET.set(on);
}

/// Whether that is on a computer, where the mouse is exact and everything can be smaller.
pub fn desk() -> bool {
    tablet() && DESK.get()
}

pub fn set_desk(on: bool) {
    DESK.set(on);
}

/// While it is there, a computer gets the larger letters and gaps of an iPad: for pages that are read, not watched.
pub struct Roomy(());

pub fn roomy() -> Roomy {
    ROOMY.set(true);
    Roomy(())
}

impl Drop for Roomy {
    fn drop(&mut self) {
        ROOMY.set(false);
    }
}

fn dense() -> bool {
    desk() && !ROOMY.get()
}

/// Whether fingers do what the mouse does elsewhere.
pub fn touch() -> bool {
    phone() || tablet() && !desk()
}

/// Heights, gaps and corners are given as they are on an iPad. This is what is left of them on a computer.
pub fn tight(size: f32) -> f32 {
    if dense() { (size * 0.75).round() } else { size }
}

/// The first on an iPad, the second on a computer.
pub fn sized(on_tablet: f32, on_desk: f32) -> f32 {
    if desk() { on_desk } else { on_tablet }
}

/// The same for widths and lines of text.
pub fn wide(size: f32) -> f32 {
    if dense() { (size * 0.88).ceil() } else { size }
}

/// The same for letters. Small ones hardly shrink.
pub fn letters(size: f32) -> f32 {
    match size {
        _ if !dense() => size,
        s if s < 15.0 => (s - 1.0).max(11.5),
        s => (s * 0.84).round(),
    }
}

/// Height of something to press. A finger needs more than a mouse.
pub fn tap(height: f32) -> f32 {
    match () {
        () if touch() => 44.0,
        () if ROOMY.get() => (height * 1.4).round(),
        () => height,
    }
}

/// The first on a phone, the second everywhere else.
pub fn either<T>(on_phone: T, elsewhere: T) -> T {
    if phone() { on_phone } else { elsewhere }
}

/// Size of most texts.
pub fn normal() -> f32 {
    let more = match () {
        () if ROOMY.get() => 3.0,
        () if touch() => 2.0,
        () => 0.0,
    };
    theme().size + more
}

/// Size of labels and scales.
pub fn small() -> f32 {
    normal()
        - if dense() || !tablet() && !phone() {
            1.0
        } else {
            2.0
        }
}

/// From the first color at the top to the second.
pub fn shade(top: u32, bottom: u32) -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgb(top), 0.0),
        linear_color_stop(rgb(bottom), 1.0),
    )
}

pub fn icon(name: &str, size: f32, color: u32) -> gpui::Svg {
    svg()
        .path(SharedString::from(format!("icons/{name}")))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

/// The light at the top of a button, in themes that have one.
pub fn lamp(on: bool) -> Option<Div> {
    (theme().buttons == Buttons::Lamp).then(|| {
        div()
            .absolute()
            .top(px(1.0))
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(14.0))
                    .h(px(2.0))
                    .bg(rgb(if on { hue().accent } else { hue().well })),
            )
    })
}

/// A button with a background; `on` marks the chosen one of a group.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let (back, text) = match on {
        true => (hue().selected, hue().selected_text),
        false => (hue().button, hue().text),
    };
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .h(px(tap(27.0)))
        .min_w(px(44.0))
        .px(px(9.0))
        .rounded(px(round_button()))
        .whitespace_nowrap()
        .cursor_pointer()
        .bg(rgb(back))
        .text_color(rgb(text))
        .when(!on, |d| d.hover(|d| d.bg(rgb(hue().button_hover))))
        .children(lamp(on))
        .child(label.into())
}

/// A button without a background.
pub fn flat(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(tap(24.0)))
        .px(px(if touch() { 12.0 } else { 7.0 }))
        .rounded(px(if tablet() {
            tight(10.0)
        } else {
            theme().radius
        }))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|d| d.bg(rgb(hue().button_hover)).text_color(rgb(hue().text)))
        .child(label.into())
}

pub fn close(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(tap(26.0)))
        .h(px(tap(24.0)))
        .rounded(px(theme().radius))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(hue().button_hover)))
        .child(icon("close", 14.0, hue().text_dim))
}

/// How round a button is. A theme may ask for more than an iPad does.
fn round_button() -> f32 {
    let radius = theme().button_radius;
    if tablet() {
        radius.max(tight(12.0))
    } else {
        radius
    }
}

/// The switch of an iPad.
fn switch(on: bool) -> Div {
    let track = if on { SWITCHED_ON } else { hue().button_lit };
    div()
        .relative()
        .flex_none()
        .w(px(wide(40.0) + tight(8.0)))
        .h(px(tight(29.0)))
        .rounded_full()
        .bg(rgb(track))
        .child(
            div()
                .absolute()
                .top(px(2.0))
                .left(px(if on {
                    wide(40.0) + tight(8.0) - tight(25.0) - 2.0
                } else {
                    2.0
                }))
                .size(px(tight(29.0) - 4.0))
                .rounded_full()
                .bg(rgb(0xffffff)),
        )
}

const SWITCHED_ON: u32 = 0x4aa657;

pub fn checkbox(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    if tablet() {
        return row()
            .id(id)
            .flex_none()
            .h(px(tight(44.0)))
            .cursor_pointer()
            .child(switch(on));
    }
    let (line, back) = match on {
        true => (hue().accent, hue().accent),
        false => (hue().mark, hue().input),
    };
    let square = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(either(22.0, 14.0)))
        .rounded(px(theme().radius.min(3.0)))
        .border_1()
        .border_color(rgb(line))
        .bg(rgb(back))
        .when(on, |d| {
            d.child(icon("check", either(18.0, 12.0), hue().accent_text))
        });
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(tap(14.0)))
        .cursor_pointer()
        .child(square)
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
    div().text_color(rgb(hue().text_dim)).child(text.into())
}

pub fn rule() -> Div {
    div().w_full().h(px(1.0)).flex_none().bg(rgb(hue().line))
}

/// Paints over the whole area of an element that is `relative`, behind what comes after it.
fn behind(paint: impl FnOnce(Bounds<Pixels>, &mut gpui::Window) + 'static) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| paint(bounds, window),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The fine upright grain of brushed metal, in themes that have it.
pub fn grain() -> Option<impl IntoElement> {
    (theme().texture == Texture::Brushed).then(|| {
        behind(|bounds, window| {
            let (light, dark) = (clear(0xffffff, 6), clear(0x000000, 26));
            for i in 0..(f32::from(bounds.size.width) / 4.0) as usize {
                // The same irregular pattern every time, so that nothing flickers.
                let wide = 1.0 + (i * 7 % 3) as f32 * 0.5;
                let line = Bounds {
                    origin: point(bounds.origin.x + px(i as f32 * 4.0), bounds.origin.y),
                    size: size(px(wide), bounds.size.height),
                };
                window.paint_quad(fill(line, if i % 2 == 0 { light } else { dark }));
            }
        })
    })
}

/// The wood at both sides of the main window, in themes that have it.
pub fn rails() -> Option<impl IntoElement> {
    (theme().frame == Frame::Wood).then(|| {
        let colors = theme().frame_colors;
        behind(move |bounds, window| {
            let steps = (RAIL * 2.0) as usize;
            for right in [false, true] {
                for i in 0..steps {
                    let at = i as f32 / 2.0;
                    // Light in the middle of a rail, dark at its edges, with uneven grain.
                    let round = (i as f32 / steps as f32 * std::f32::consts::PI).sin();
                    let grain = ((i * i * 5 + usize::from(right) * 3) % 7) as f32 / 7.0;
                    let tone = blend(&colors, 1.0 - round * (0.55 + 0.45 * grain));
                    let x = match right {
                        true => bounds.right() - px(at + 0.5),
                        false => bounds.origin.x + px(at),
                    };
                    let line = Bounds {
                        origin: point(x, bounds.origin.y),
                        size: size(px(0.5), bounds.size.height),
                    };
                    let ends = mix(tone, 0x000000, 0.25);
                    window.paint_quad(fill(line, shade(tone, ends)));
                }
                // Long flames in the wood.
                let edge = match right {
                    true => bounds.right() - px(RAIL),
                    false => bounds.origin.x,
                };
                for n in 0..3 {
                    let mut path = PathBuilder::stroke(px(0.8));
                    let middle = 3.5 + n as f32 * 3.5;
                    let height = f32::from(bounds.size.height);
                    for step in 0..=60 {
                        let part = step as f32 / 60.0;
                        let swing = (part * (7.0 + n as f32 * 2.3) + n as f32 * 1.7).sin();
                        let p = point(
                            edge + px(middle + swing * 1.6),
                            bounds.origin.y + px(part * height),
                        );
                        if step == 0 {
                            path.move_to(p)
                        } else {
                            path.line_to(p)
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, clear(colors[2], 150));
                    }
                }
            }
        })
    })
}

/// Three stripes that come in from the left, turn and leave again, in themes that have them.
pub fn stripes() -> Option<impl IntoElement> {
    (theme().frame == Frame::Stripes).then(|| {
        let colors = theme().frame_colors;
        behind(move |bounds, window| {
            let height = f32::from(bounds.size.height);
            if height < 90.0 {
                return;
            }
            // In a high window they stay as they are, in the middle.
            let half = (height / 2.0 - 14.0).min(70.0);
            let at =
                |x: f32, y: f32| point(bounds.origin.x + px(x - 10.0), bounds.center().y + px(y));
            for (i, color) in colors.into_iter().enumerate() {
                // All bends have the same middle.
                let inside = 6.0 * i as f32;
                let (radius, y) = (30.0 - inside, half - inside);
                let mut path = PathBuilder::stroke(px(6.2));
                path.move_to(at(0.0, -y));
                let turn = |step: i32| {
                    let angle = step as f32 / 16.0 * std::f32::consts::FRAC_PI_2;
                    (radius * angle.sin(), radius * angle.cos())
                };
                let middle = y - radius;
                for (x, up) in (0..=16).map(turn) {
                    path.line_to(at(34.0 + x, -middle - up));
                }
                for (x, down) in (0..=16).rev().map(turn) {
                    path.line_to(at(34.0 + x, middle + down));
                }
                path.line_to(at(0.0, y));
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(color));
                }
            }
        })
    })
}
