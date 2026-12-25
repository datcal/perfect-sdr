// SPDX-License-Identifier: MPL-2.0

//! Shows that there is more than fits: bars beside long lists, and arrows at the ends of the ribbon.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    Context, Div, MouseButton, MouseDownEvent, Pixels, ScrollHandle, SharedString, Stateful, div,
    point, prelude::*, px, rgb,
};

use crate::station::*;
use crate::theme::*;

/// How far everything is scrolled, by the name of the list or the tab of the ribbon.
#[derive(Default)]
pub struct Scrolled(RefCell<HashMap<SharedString, ScrollHandle>>);

impl Scrolled {
    fn of(&self, name: impl Into<SharedString>) -> ScrollHandle {
        self.0.borrow_mut().entry(name.into()).or_default().clone()
    }
}

/// Length and place of the bar, if not everything fits.
fn bar(height: f32, hidden: f32, scrolled: f32) -> Option<(f32, f32)> {
    if hidden < 1.0 || height < 40.0 {
        return None;
    }
    let length = (height * height / (height + hidden)).max(24.0);
    let place = (scrolled / hidden).clamp(0.0, 1.0) * (height - length);
    Some((length, place))
}

impl Station {
    /// Puts a bar at the right edge of something that scrolls up and down. It can be dragged.
    pub fn scrolls(
        &self,
        name: &'static str,
        list: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let handle = self.scrolled.of(name);
        let up = -f32::from(handle.offset().y);
        let height = f32::from(handle.bounds().size.height);
        let bar = bar(height, f32::from(handle.max_offset().y), up).map(|(length, place)| {
            let press = move |this: &mut Self,
                              event: &MouseDownEvent,
                              _: &mut gpui::Window,
                              cx: &mut Context<Self>| {
                cx.stop_propagation();
                this.hold_bar(name, event.position.y);
            };
            div()
                .id("scroll bar")
                .absolute()
                // It is inside of what is scrolled, so it has to move along.
                .top(px(up + place))
                .right_0()
                .w(px(7.0))
                .h(px(length))
                .child(
                    div()
                        .ml(px(2.0))
                        .w(px(4.0))
                        .h_full()
                        .rounded(px(2.0))
                        .bg(rgb(hue().mark)),
                )
                .on_mouse_down(MouseButton::Left, cx.listener(press))
        });
        list.relative().track_scroll(&handle).children(bar)
    }

    /// Where a list was scrolled to when its bar was taken.
    pub fn scroll_place(&self, name: &'static str) -> Pixels {
        self.scrolled.of(name).offset().y
    }

    /// The bar was pulled this far.
    pub fn pull_bar(&self, name: &'static str, from: Pixels, pulled: Pixels) {
        let handle = self.scrolled.of(name);
        let hidden = f32::from(handle.max_offset().y);
        let height = f32::from(handle.bounds().size.height);
        let Some((length, _)) = bar(height, hidden, 0.0) else {
            return;
        };
        let moved = f32::from(pulled) * hidden / (height - length).max(1.0);
        let to = (f32::from(from) - moved).clamp(-hidden, 0.0);
        handle.set_offset(point(handle.offset().x, px(to)));
    }

    /// The ribbon with an arrow at each end where groups are hidden.
    pub fn with_arrows(&self, ribbon: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let name = format!("{} {}", self.screen.label(), self.tab());
        let handle = self.scrolled.of(name);
        let hidden = f32::from(handle.max_offset().x);
        let left = -f32::from(handle.offset().x);
        let arrow = |id: &'static str, sign: f32, cx: &mut Context<Self>| {
            let handle = handle.clone();
            div()
                .id(id)
                .absolute()
                .top_0()
                .h(px(85.0))
                .w(px(26.0))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .cursor_pointer()
                .bg(rgb(hue().header))
                .border_color(rgb(hue().edge))
                .hover(|d| d.bg(rgb(hue().button)))
                .child(icon(
                    if sign < 0.0 { "back" } else { "fwd" },
                    15.0,
                    hue().text,
                ))
                .on_click(Self::act(cx, move |_| {
                    let step = f32::from(handle.bounds().size.width) * 0.6;
                    let to = left + sign * step;
                    handle.set_offset(point(px(-to.clamp(0.0, hidden)), px(0.0)));
                }))
        };
        let before = (left > 1.0).then(|| arrow("ribbon back", -1.0, cx).left_0().border_r_1());
        let after =
            (left < hidden - 1.0).then(|| arrow("ribbon ahead", 1.0, cx).right_0().border_l_1());
        div()
            .relative()
            .flex_none()
            .w_full()
            .child(ribbon.w_full().track_scroll(&handle))
            .children(before)
            .children(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_is_only_there_when_needed() {
        assert_eq!(bar(400.0, 0.0, 0.0), None);
        assert_eq!(bar(400.0, 400.0, 0.0), Some((200.0, 0.0)));
        assert_eq!(bar(400.0, 400.0, 400.0), Some((200.0, 200.0)));
        // Never too small to be taken.
        assert_eq!(bar(100.0, 9900.0, 9900.0), Some((24.0, 76.0)));
    }
}
