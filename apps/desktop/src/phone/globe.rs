// SPDX-License-Identifier: MPL-2.0

//! Maps that fill the screen: one finger moves them, two make them larger, and a tap chooses what is there.

use gpui::{
    ClickEvent, Context, MouseButton, MouseDownEvent, Pixels, Point, ScrollEvent, ScrollSource,
    Stateful, TouchPhase, canvas, div, prelude::*, px, rgb,
};

use super::Page;
use crate::draw::{Brush, globe};
use crate::station::*;
use crate::streets;
use crate::theme::*;

/// A finger that is this many pixels beside a mark still means it.
const REACH: f32 = 34.0;
/// How long the wheel stays with the page it has moved.
const COMES_BY: std::time::Duration = std::time::Duration::from_millis(700);
/// Pixels for a degree at most.
const LARGEST: f32 = 60.0;
/// What can be seen between the poles, as on the other maps.
const TOP: f32 = 4.0;
const BOTTOM: f32 = 172.0;

/// What a map shows. The units are degrees, with 180° west and the north pole at 0, 0.
#[derive(Clone, Copy, Debug)]
pub struct Globe {
    /// Where somebody moved it, or nothing while it follows what it is about.
    center: Option<(f64, f64)>,
    /// Pixels for a degree, once somebody changed it.
    scale: Option<f32>,
    /// The middle by itself, and how many degrees the shorter side shows.
    usual: ((f32, f32), f32),
    /// Pixels for a degree at most.
    pub largest: f32,
    /// What can be seen at most, from the top to the bottom.
    pub edges: (f32, f32),
    /// How many pixels at the bottom are covered. The map can be moved up by so many more.
    pub covered: f32,
}

impl Default for Globe {
    fn default() -> Self {
        Self {
            center: None,
            scale: None,
            usual: ((180.0, 90.0), 70.0),
            largest: LARGEST,
            edges: (TOP, BOTTOM),
            covered: 0.0,
        }
    }
}

/// Whether the mouse was moved between pressing and letting go.
fn far(way: Point<Pixels>) -> bool {
    f32::from(way.x).hypot(f32::from(way.y)) > 4.0
}

impl Globe {
    /// The middle and the pixels for a degree in an area of this size.
    pub fn view(&self, (w, h): (f32, f32)) -> ((f64, f64), f32) {
        let (usual, degrees) = self.usual;
        // Not smaller than the whole world.
        let least = w / 360.0;
        let scale = self.scale.unwrap_or(w.min(h) / degrees);
        let scale = scale.clamp(least, self.largest.max(least));
        let (x, y) = self.center.unwrap_or((usual.0.into(), usual.1.into()));
        let half = f64::from(h / scale / 2.0);
        let top = f64::from(self.edges.0);
        let bottom = f64::from(self.edges.1 + self.covered / scale);
        let y = match bottom - top > 2.0 * half {
            true => y.clamp(top + half, bottom - half),
            false => (top + bottom) / 2.0,
        };
        ((x.rem_euclid(360.0), y), scale)
    }

    fn pan(&mut self, area: (f32, f32), (dx, dy): (f32, f32)) {
        let ((x, y), scale) = self.view(area);
        self.center = Some((x - f64::from(dx / scale), y - f64::from(dy / scale)));
        self.center = Some(self.view(area).0);
        self.scale = Some(scale);
    }

    /// Makes it larger around a place, which stays where it is. The place counts from the middle of the area.
    fn zoom(&mut self, area: (f32, f32), at: (f32, f32), factor: f32) {
        let ((x, y), scale) = self.view(area);
        self.scale = Some(scale * factor);
        let new = self.view(area).1;
        self.scale = Some(new);
        let shift = |at: f32| f64::from(at / scale - at / new);
        self.center = Some((x + shift(at.0), y + shift(at.1)));
        self.center = Some(self.view(area).0);
    }

    /// How many pixels a place is away from another one that counts from the middle of the area.
    fn away(&self, area: (f32, f32), at: (f32, f32), place: (f32, f32)) -> f32 {
        let (center, scale) = self.view(area);
        // The short way around the earth.
        let x = (f64::from(place.0) - center.0 + 180.0).rem_euclid(360.0) - 180.0;
        let y = f64::from(place.1) - center.1;
        (x as f32 * scale - at.0).hypot(y as f32 * scale - at.1)
    }
}

impl Station {
    /// Whether the open page is a map.
    fn has_globe(&self) -> bool {
        self.sets_place()
            || self.tablet.has_globe(self.screen)
            || self.phone.on
                && matches!(
                    self.phone.page,
                    Page::SatelliteMap | Page::ContactMap | Page::AirMap
                )
    }

    fn globe(&mut self) -> &mut Globe {
        if self.sets_place() {
            return self.tablet.place_globe();
        }
        if self.tablet.on {
            return self.tablet.globe(self.screen);
        }
        match self.phone.page {
            Page::ContactMap => &mut self.phone.contact_globe,
            Page::AirMap => &mut self.phone.air_globe,
            _ => &mut self.phone.satellite_globe,
        }
    }

    /// Size of the map, and where in it this is, counted from its middle.
    fn on_globe(&self, at: Point<Pixels>) -> Option<((f32, f32), (f32, f32))> {
        let places = self.places.borrow();
        let bounds = places.get(&Place::Globe)?;
        let (from, size) = (at - bounds.center(), bounds.size);
        Some((
            (f32::from(size.width), f32::from(size.height)),
            (f32::from(from.x), f32::from(from.y)),
        ))
    }

    /// Two fingers on the map. Returns whether there is one.
    pub fn pinch_globe(&mut self, place: Point<Pixels>, factor: f32) -> bool {
        if !self.has_globe() {
            return false;
        }
        let Some((area, at)) = self.on_globe(place) else {
            return true;
        };
        // An iPad has a spectrum beside the map.
        if self.tablet.on && (at.0.abs() * 2.0 > area.0 || at.1.abs() * 2.0 > area.1) {
            return false;
        }
        self.globe().zoom(area, at, factor);
        true
    }

    /// The mouse took the map away from here to there.
    pub fn drag_globe(&mut self, by: Point<Pixels>) {
        let Some((area, _)) = self.on_globe(Point::default()) else {
            return;
        };
        self.globe().pan(area, (f32::from(by.x), f32::from(by.y)));
    }

    fn move_globe(&mut self, event: &ScrollEvent) {
        let Some((area, at)) = self.on_globe(event.position) else {
            return;
        };
        let delta = event.delta.pixel_delta(px(18.0));
        let (x, y) = (f32::from(delta.x), f32::from(delta.y));
        // From the whole world to one house is a long way.
        let slow = if self.sets_place() { 110.0 } else { 200.0 };
        if event.source != ScrollSource::Touch {
            return self.globe().zoom(area, at, (y / slow).exp());
        }
        if event.touch_phase == TouchPhase::Started {
            self.pinched = false;
        }
        // The first of two fingers must not also move the map.
        if !self.pinched && (x, y) != (0.0, 0.0) {
            self.globe().pan(area, (x, y));
        }
    }

    /// Goes back to following what the map is about.
    pub fn center_globe(&mut self) {
        let globe = self.globe();
        (globe.center, globe.scale) = (None, None);
    }

    /// The place on the map that was clicked, or nothing if the map was only moved.
    pub fn clicked_place(&mut self, event: &ClickEvent) -> Option<(f64, f64)> {
        if matches!(event, ClickEvent::Mouse(e) if far(e.down.position - e.up.position)) {
            return None;
        }
        let (area, at) = self.on_globe(event.position())?;
        // The map stays where it is, although its middle may be the place that changes now.
        self.globe().pan(area, (0.0, 0.0));
        let ((x, y), scale) = self.globe().view(area);
        Some((
            (x + f64::from(at.0 / scale)).rem_euclid(360.0),
            y + f64::from(at.1 / scale),
        ))
    }

    /// Makes the map larger or smaller around its middle, with sharp pictures of the streets.
    pub fn zoom_globe(&mut self, larger: bool) {
        let Some((area, scale)) = self.globe_scale() else {
            return;
        };
        let zoom = streets::zoom_of(scale);
        // Quickly past the part without streets.
        let step = if streets::Streets::has(scale) { 1 } else { 2 };
        let zoom = match larger {
            true => zoom + step,
            false => zoom.saturating_sub(step),
        };
        let new = streets::scale_of(zoom);
        self.globe().zoom(area, (0.0, 0.0), new / scale);
    }

    /// Size of the map in pixels, and how many of them a degree has.
    pub fn globe_scale(&mut self) -> Option<((f32, f32), f32)> {
        let (area, _) = self.on_globe(Point::default())?;
        Some((area, self.globe().view(area).1))
    }

    /// Moves the map to a place, with so many pixels for a degree.
    pub fn show_on_globe(&mut self, place: (f64, f64), scale: f32) {
        let globe = self.globe();
        (globe.center, globe.scale) = (Some(place), Some(scale));
    }

    /// Whether somebody moved the map.
    pub fn is_globe_moved(&mut self) -> bool {
        self.globe().center.is_some()
    }

    /// The map itself. `usual` is its middle and how many degrees it shows until somebody moves it. A tap on one of the
    /// `marks` chooses it.
    pub fn globe_view(
        &mut self,
        usual: ((f32, f32), f32),
        marks: Vec<(usize, (f32, f32))>,
        choose: fn(&mut Self, usize),
        paint: impl Fn(&mut Brush) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        self.globe().usual = usual;
        let view = *self.globe();
        let places = self.places.clone();
        div()
            .id("globe")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(theme().sea))
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Globe, bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(globe(move |area| view.view(area), paint))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    if desk() {
                        this.hold_globe(event.position);
                    }
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                // While somebody moves the page, the map only comes by under the mouse.
                let moved = this.tablet.page_moved.map(|m| m.elapsed());
                if this.sets_place() && moved.is_some_and(|m| m < COMES_BY) {
                    return;
                }
                this.move_globe(event);
                if this.sets_place() {
                    // The page around the map must not move as well.
                    cx.stop_propagation();
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                // The map was moved with the mouse, and nothing on it was chosen.
                if matches!(event, ClickEvent::Mouse(e) if far(e.down.position - e.up.position)) {
                    return;
                }
                let Some((area, at)) = this.on_globe(event.position()) else {
                    return;
                };
                let globe = *this.globe();
                let near = marks
                    .iter()
                    .map(|(i, place)| (*i, globe.away(area, at, *place)))
                    .filter(|m| m.1 < REACH)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((index, _)) = near {
                    choose(this, index);
                    cx.notify();
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: (f32, f32) = (428.0, 780.0);

    #[test]
    fn a_map_can_be_moved_around_the_earth_but_not_over_the_poles() {
        let mut globe = Globe::default();
        let scale = globe.view(AREA).1;
        globe.pan(AREA, (-200.0 * scale, 0.0));
        assert!((globe.view(AREA).0.0 - 20.0).abs() < 0.1);
        globe.pan(AREA, (0.0, 10_000.0));
        let ((_, y), scale) = globe.view(AREA);
        assert!((y as f32 - AREA.1 / scale / 2.0 - TOP).abs() < 0.01);
    }

    #[test]
    fn what_is_between_the_fingers_stays_there() {
        let mut globe = Globe::default();
        let place = (190.0f32, 80.0f32);
        let ((x, y), scale) = globe.view(AREA);
        let at = ((place.0 - x as f32) * scale, (place.1 - y as f32) * scale);
        globe.zoom(AREA, at, 1.7);
        assert!(globe.away(AREA, at, place) < 0.1);
        assert!((globe.view(AREA).1 / scale - 1.7).abs() < 1e-3);
    }

    #[test]
    fn what_a_card_covers_can_be_moved_above_it() {
        let mut globe = Globe {
            covered: 200.0,
            ..Default::default()
        };
        globe.pan(AREA, (0.0, -10_000.0));
        let ((_, y), scale) = globe.view(AREA);
        assert!(((BOTTOM - y as f32) * scale - (AREA.1 / 2.0 - 200.0)).abs() < 0.1);
    }

    #[test]
    fn the_whole_world_is_the_smallest_map() {
        let mut globe = Globe::default();
        globe.zoom(AREA, (0.0, 0.0), 1e-3);
        assert_eq!(globe.view(AREA), ((180.0, 88.0), AREA.0 / 360.0));
        globe.zoom(AREA, (0.0, 0.0), 1e6);
        assert_eq!(globe.view(AREA).1, LARGEST);
    }

    #[test]
    fn finds_what_is_at_the_other_side_of_the_edge() {
        let globe = Globe {
            center: Some((359.0, 88.0)),
            ..Default::default()
        };
        let scale = globe.view(AREA).1;
        assert!((globe.away(AREA, (0.0, 0.0), (1.0, 88.0)) - 2.0 * scale).abs() < 0.1);
    }
}
