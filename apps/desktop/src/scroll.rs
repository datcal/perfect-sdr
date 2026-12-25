// SPDX-License-Identifier: MPL-2.0

//! Shows that there is more than fits: bars beside long lists, and arrows at the ends of the ribbon.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    Bounds, Canvas, Context, Div, MouseButton, MouseDownEvent, Pixels, ScrollHandle, SharedString,
    Stateful, canvas, div, point, prelude::*, px, rgb,
};

use crate::station::*;
use crate::theme::*;

/// How wide a bar is with the space around it.
const WIDE: f32 = 7.0;

/// How far everything is scrolled, by the name of the list or the tab of the ribbon.
#[derive(Default)]
pub struct Scrolled(RefCell<HashMap<SharedString, ScrollHandle>>);

impl Scrolled {
    fn of(&self, name: impl Into<SharedString>) -> ScrollHandle {
        self.0.borrow_mut().entry(name.into()).or_default().clone()
    }
}

/// Where a field is in the window, and what is visible of the list around it.
#[derive(Clone, Copy)]
struct Place {
    field: &'static str,
    itself: Bounds<Pixels>,
    around: Bounds<Pixels>,
}

/// Keeps the field that is typed into above the keyboard on the screen.
#[derive(Default)]
pub struct Typing {
    /// Whether there is a keyboard on the screen.
    pub covered: bool,
    place: Rc<Cell<Option<Place>>>,
    /// The field and the height of the list it was looked for in. Only once, so that the list can still be moved.
    done: Cell<Option<(&'static str, Pixels)>>,
}

/// How far a list has to move until this line of it is inside, with a bit of space.
fn into_view(line: (f32, f32), shown: (f32, f32)) -> f32 {
    let height = shown.1 - shown.0;
    let end = line.1.min(line.0 + height);
    let left = height - (end - line.0);
    // Half of what is left puts it in the middle if there is not much room.
    let space = (left / 2.0).clamp(0.0, 26.0);
    if line.0 - space < shown.0 {
        shown.0 - line.0 + space
    } else {
        (shown.1 - end - space).min(0.0)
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
        self.show_typed(&handle);
        // The bar is inside of the list. It must not count for how long that is, and must not reach over its end: the list
        // would grow with it, and could be moved until nothing is left of it.
        let lines = (0..handle.children_count()).filter_map(|i| handle.bounds_for_item(i));
        let end = lines
            .filter(|b| b.size.width != px(WIDE))
            .fold(px(0.0), |end, b| end.max(b.bottom()));
        let hidden = (end - handle.bounds().bottom()).clamp(px(0.0), handle.max_offset().y);
        let up = (-f32::from(handle.offset().y)).clamp(0.0, hidden.into());
        let height = f32::from(handle.bounds().size.height);
        let bar = bar(height, hidden.into(), up).map(|(length, place)| {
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
                .w(px(WIDE))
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

    /// Lies in the field that is typed into, and notes where that is.
    pub fn typed_place(&self, field: &'static str) -> Canvas<()> {
        let place = self.typing.place.clone();
        canvas(
            move |itself, window, _| {
                let around = window.content_mask().bounds;
                place.set(Some(Place {
                    field,
                    itself,
                    around,
                }));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// Moves this list if the field that is typed into is in it and not in sight.
    fn show_typed(&self, list: &ScrollHandle) {
        let Some(field) = self.editing.filter(|_| self.typing.covered) else {
            self.typing.done.set(None);
            return;
        };
        let place = self.typing.place.get().filter(|p| p.field == field);
        let Some(place) = place else { return };
        let (shown, moved) = (list.bounds(), list.offset().y);
        let (inside, now) = (
            shown.intersect(&place.around) == place.around,
            Some((field, shown.size.height)),
        );
        if !inside || self.typing.done.get() == now {
            return;
        }
        self.typing.done.set(now);
        let line = (place.itself.top().into(), place.itself.bottom().into());
        let more = into_view(line, (shown.top().into(), shown.bottom().into()));
        let hidden = f32::from(list.max_offset().y);
        let to = (f32::from(moved) + more).clamp(-hidden, 0.0);
        list.set_offset(point(list.offset().x, px(to)));
    }

    /// Goes to the start of a list.
    pub fn scroll_up(&self, name: &'static str) {
        self.scrolled.of(name).set_offset(point(px(0.0), px(0.0)));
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
    fn brings_the_field_above_the_keyboard() {
        let shown = (100.0, 400.0);
        assert_eq!(into_view((200.0, 242.0), shown), 0.0);
        assert_eq!(into_view((500.0, 542.0), shown), -168.0);
        assert_eq!(into_view((40.0, 82.0), shown), 86.0);
        // In the middle if there is little room, and from its beginning if there is too little.
        assert_eq!(into_view((300.0, 342.0), (100.0, 162.0)), -190.0);
        assert_eq!(into_view((300.0, 342.0), (100.0, 130.0)), -200.0);
    }

    #[test]
    fn the_bar_is_only_there_when_needed() {
        assert_eq!(bar(400.0, 0.0, 0.0), None);
        assert_eq!(bar(400.0, 400.0, 0.0), Some((200.0, 0.0)));
        assert_eq!(bar(400.0, 400.0, 400.0), Some((200.0, 200.0)));
        // Never too small to be taken.
        assert_eq!(bar(100.0, 9900.0, 9900.0), Some((24.0, 76.0)));
    }
}
