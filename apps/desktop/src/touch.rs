// SPDX-License-Identifier: MPL-2.0

//! Fingers on a touchscreen.
//!
//! GPUI turns a tap into a click and a swipe into scrolling. What the mouse drags, such as a slider, has to ask for the
//! finger when it touches: that is what [`Station::finger`] is for. The on-screen keyboard types through
//! [`EntityInputHandler`], which hands everything to [`Station::key`] as if it came from a real keyboard.

use std::ops::Range;

use gpui::{
    App, Bounds, Canvas, Context, Entity, EntityInputHandler, Hitbox, HitboxBehavior, IntoElement,
    KeyDownEvent, Keystroke, LongPressEvent, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollEvent, ScrollSource, Styled, TouchDragEvent, TouchPhase,
    UTF16Selection, Window, canvas, px,
};

use crate::choice::At;

use crate::station::{SPANS, Screen, Station};

/// A finger covers more than the tip of a mouse pointer.
pub const REACH: f64 = 14.0;

impl Station {
    /// Lies over an element that can be dragged. `take` begins the drag at the place that is touched, or returns false
    /// to leave the finger to taps and scrolling.
    pub fn finger(
        cx: &mut Context<Self>,
        take: impl Fn(&mut Self, Point<Pixels>) -> bool + 'static,
    ) -> Canvas<Hitbox> {
        let station = cx.entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                    let begins = event.phase == TouchPhase::Started && phase.bubble();
                    if !begins || window.default_prevented() || !hitbox.is_hovered(window) {
                        return;
                    }
                    let taken = station.update(cx, |s, cx| {
                        cx.notify();
                        take(s, event.position)
                    });
                    if taken {
                        window.prevent_default();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Does something where a finger rests for a moment, as the right mouse button does.
    pub fn long_press(
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, Point<Pixels>) + 'static,
    ) -> Canvas<Hitbox> {
        let station = cx.entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                    let begins = event.phase == TouchPhase::Started && phase.bubble();
                    if begins && !window.default_prevented() && hitbox.is_hovered(window) {
                        station.update(cx, |s, cx| {
                            run(s, event.position);
                            cx.notify();
                        });
                        // Otherwise lifting the finger would be a tap.
                        window.prevent_default();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Lies over buttons that stay where they are while a list beside them still rolls. GPUI takes a tap then only for
    /// stopping the list, so one would have to touch the button twice.
    pub fn stays(cx: &mut Context<Self>) -> Canvas<Hitbox> {
        let station = cx.entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if !phase.bubble() || event.source != ScrollSource::Touch {
                        return;
                    }
                    let here = hitbox.is_hovered(window).then_some(event.position);
                    let still = event.delta.pixel_delta(px(18.0)) == Point::default();
                    let tapped = station.update(cx, |s, _| match event.touch_phase {
                        TouchPhase::Started if here.is_some() => {
                            s.stopped = here.filter(|_| still);
                            false
                        }
                        TouchPhase::Ended if here.is_some() => s.stopped.take().is_some() && still,
                        _ => false,
                    });
                    if let Some(position) = here.filter(|_| tapped) {
                        window.defer(cx, move |window, cx| tap(position, window, cx));
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Follows a finger that was taken, wherever it goes, and offers the keyboard while something can be typed.
    pub fn touches(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let station = cx.entity();
        let types = cfg!(target_os = "ios") && self.types();
        let show = std::mem::take(&mut self.wants_keyboard) && types;
        let focus = self.focus.clone();
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                if types {
                    let handler = gpui::ElementInputHandler::new(bounds, station.clone());
                    window.handle_input(&focus, handler, cx);
                }
                if show {
                    window.request_virtual_keyboard();
                }
                follow(station, window);
            },
        )
        .absolute()
        .size_full()
    }

    /// Whether letters go into a text.
    fn types(&self) -> bool {
        self.editing.is_some() || self.search.is_open()
    }

    fn typed(&self) -> &str {
        match self.editing {
            _ if self.search.is_open() => self.search.typed(),
            Some(field) => self.text(field),
            None => "",
        }
    }

    /// Whether touching here pulls something, so that the finger does not move the band.
    pub fn touch_scope(&mut self, device: usize, position: Point<Pixels>) -> bool {
        let Some(radio) = self.radio(device) else {
            return false;
        };
        let scope = radio.scope.borrow();
        let handle = scope.on_axis(position)
            || scope.on_level_scale(position)
            || scope.on_time_scale(position);
        drop(scope);
        // The filter is often narrower than the finger. Then a touch means the signal, not the edge.
        let edge =
            self.is_near_edge(device, position, REACH) && self.filter_pixels(device) >= 4.0 * REACH;
        if !handle && !self.measuring.on && !edge {
            return false;
        }
        self.press(device, position, 1);
        self.is_dragging()
    }

    /// How wide the filter of the selected receiver is in the picture.
    fn filter_pixels(&self, device: usize) -> f64 {
        let Some((rx, radio)) = self.receiver().zip(self.radio(device)) else {
            return 0.0;
        };
        let (low, high) = rx.edges();
        (high - low) / radio.scope.borrow().hz_per_pixel(radio.span)
    }

    /// Moves the band with the finger. Returns whether it was one, and not a wheel.
    pub fn swipe(&mut self, device: usize, event: &ScrollEvent) -> bool {
        if event.source != ScrollSource::Touch {
            return false;
        }
        if event.touch_phase == TouchPhase::Started {
            self.pinched = false;
        }
        let Some(radio) = self.radio(device).filter(|_| !self.pinched) else {
            self.swiped = None;
            return true;
        };
        let hz_per_pixel = radio.scope.borrow().hz_per_pixel(radio.span);
        let (center, least) = (radio.center, radio.rate() / 50.0);
        // Where the finger wants to be. The picture waits at the edge of what is received until the radio follows.
        let from = match self.swiped {
            Some((d, hz)) if d == device && event.touch_phase != TouchPhase::Started => hz,
            _ => center,
        };
        let moved = f32::from(event.delta.pixel_delta(px(18.0)).x);
        let wanted = from - f64::from(moved) * hz_per_pixel;
        self.swiped = (event.touch_phase != TouchPhase::Ended).then_some((device, wanted));
        if moved != 0.0 {
            self.show_center(device, wanted, least);
        }
        true
    }

    /// Two fingers around this place make the picture wider or narrower. What is between them stays there.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pub fn pinch(&mut self, place: Point<Pixels>, factor: f64) {
        if self.dialog.is_some() || self.search.is_open() || self.tablet.covers() || factor <= 0.0 {
            return;
        }
        self.pinched = true;
        if self.pinch_globe(place, factor as f32) {
            return;
        }
        if self.screen == Screen::Scan {
            self.scan.pinch(place, factor);
            return;
        }
        let shown = self.arrangement().0.into_iter().find_map(|r| {
            let at = r.scope.borrow().frequency_at(place, r.center, r.span);
            at.map(|(hz, _)| (r.device, hz))
        });
        let Some((device, hz)) = shown else { return };
        if let Some(radio) = self.radio_mut(device) {
            (radio.center, radio.span) = zoomed(radio.center, radio.span, hz, factor, radio.rate());
            radio.fit();
        }
    }

    fn press_key(&mut self, key: &str, typed: Option<&str>, cx: &mut Context<Self>) {
        let event = KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Default::default(),
                key: key.into(),
                key_char: typed.map(Into::into),
            },
            is_held: false,
            prefer_character_input: false,
        };
        self.at(At::Main, |s| s.key(&event, cx));
    }
}

fn follow(station: Entity<Station>, window: &mut Window) {
    window.on_mouse_event(move |event: &TouchDragEvent, phase, _, cx| {
        if !phase.bubble() {
            return;
        }
        station.update(cx, |s, cx| {
            match event.phase {
                TouchPhase::Started => return,
                TouchPhase::Moved => s.drag_to(event.position),
                TouchPhase::Ended | TouchPhase::Cancelled => s.released(),
            }
            cx.notify();
        });
    });
}

/// The app has no selection: the caret is always behind the last letter.
impl EntityInputHandler for Station {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let letters: Vec<u16> = self.typed().encode_utf16().collect();
        let end = range.end.min(letters.len());
        let start = range.start.min(end);
        *adjusted = Some(start..end);
        Some(String::from_utf16_lossy(&letters[start..end]))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.typed().encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for _ in 0..replaced(self.typed(), range) {
            self.press_key("backspace", None, cx);
        }
        match text {
            "" => {}
            "\n" => self.press_key("enter", None, cx),
            "\t" => self.press_key("tab", None, cx),
            _ => self.press_key(text, Some(text), cx),
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_text_in_range(range, text, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.typed().encode_utf16().count())
    }
}

/// A click where a finger was.
fn tap(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let down = MouseDownEvent {
        button: MouseButton::Left,
        position,
        click_count: 1,
        ..Default::default()
    };
    let up = MouseUpEvent {
        button: MouseButton::Left,
        position,
        click_count: 1,
        ..Default::default()
    };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
}

/// Middle and width of the picture after zooming around a frequency.
fn zoomed(center: f64, span: f64, around: f64, factor: f64, widest: f64) -> (f64, f64) {
    let new = (span / factor).clamp(SPANS[0].min(widest), widest);
    (around + (center - around) * new / span, new)
}

/// How many letters at the end of the text make place for new ones. The range counts in UTF-16.
fn replaced(text: &str, range: Option<Range<usize>>) -> usize {
    let Some(range) = range.filter(|r| !r.is_empty()) else {
        return 0;
    };
    let mut place = text.encode_utf16().count();
    let mut count = 0;
    for letter in text.chars().rev() {
        if place <= range.start {
            break;
        }
        place -= letter.len_utf16();
        count += 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::{replaced, zoomed};

    #[test]
    fn zooms_around_the_fingers_up_to_the_whole_band() {
        assert_eq!(zoomed(100e6, 960e3, 100.2e6, 2.0, 2.4e6), (100.1e6, 480e3));
        assert_eq!(zoomed(100e6, 960e3, 100e6, 0.1, 2.4e6), (100e6, 2.4e6));
        assert_eq!(zoomed(100e6, 60e3, 100e6, 5.0, 2.4e6), (100e6, 60e3));
    }

    #[test]
    fn takes_whole_letters_from_the_end() {
        assert_eq!(replaced("DL1ABC", None), 0);
        assert_eq!(replaced("DL1ABC", Some(6..6)), 0);
        assert_eq!(replaced("DL1ABC", Some(5..6)), 1);
        assert_eq!(replaced("DL1ABC", Some(0..6)), 6);
        // Two units in UTF-16, one letter.
        assert_eq!(replaced("73 📡", Some(3..5)), 1);
        assert_eq!(replaced("", Some(0..1)), 0);
    }
}
