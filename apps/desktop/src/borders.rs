// SPDX-License-Identifier: MPL-2.0

//! The borders between the boxes: which there are, how far they can be dragged, and what is remembered.

use gpui::{
    Context, CursorStyle, MouseButton, MouseDownEvent, Pixels, Point, SharedString, Stateful, div,
    prelude::*, px, rgb,
};

use crate::scope::SPECTRUM;
use crate::station::*;
use crate::theme::{hue, tablet};
use crate::windows::Module;

/// Height of everything above and below the boxes.
const BARS: f32 = 182.0;
/// Smallest size of a radio next to another one.
const SMALLEST: f32 = 110.0;

/// A box with a size of its own. The box on the other side of its border gets the rest.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Controls,
    Memories,
    Receivers,
    Passes,
    Map,
    PassMap,
    Frequencies,
    Picture,
    Transmit,
    Card,
    ContactMap,
    /// The column with the state of the bands.
    Bands,
    /// What is below the propagation map.
    Space,
    Magnetic,
    ScanControls,
    /// The list of found signals.
    Found,
    /// What is below the transponder of QO-100.
    Details,
    /// Receiving and sending through QO-100.
    Talk,
    Beacon,
    Dish,
}

/// What a border divides.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Border {
    Part(Part),
    /// This row of radios and the next.
    Rows(usize),
    Columns(usize),
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Part::Controls => "controls",
            Part::Memories => "memories",
            Part::Receivers => "receivers",
            Part::Passes => "passes",
            Part::Map => "map",
            Part::PassMap => "pass map",
            Part::Frequencies => "frequencies",
            Part::Picture => "picture",
            Part::Transmit => "transmit",
            Part::Card => "card",
            Part::ContactMap => "contact map",
            Part::Bands => "bands",
            Part::Space => "space",
            Part::Magnetic => "magnetic field",
            Part::ScanControls => "scan controls",
            Part::Found => "found signals",
            Part::Details => "transponder details",
            Part::Talk => "talk",
            Part::Beacon => "beacon",
            Part::Dish => "dish",
        }
    }
}

impl Border {
    /// Whether the boxes are side by side.
    fn upright(self) -> bool {
        match self {
            Border::Part(part) => !matches!(
                part,
                Part::Receivers
                    | Part::Map
                    | Part::PassMap
                    | Part::ContactMap
                    | Part::Space
                    | Part::Found
                    | Part::Details
            ),
            Border::Rows(_) => false,
            Border::Columns(_) => true,
        }
    }
}

/// A border that is being dragged: where it was taken, and the sizes at that time.
#[derive(Clone, Copy, PartialEq)]
pub struct Pull {
    pub border: Border,
    from: f32,
    before: f32,
    after: f32,
}

fn weight_name(border: Border) -> [String; 2] {
    match border {
        Border::Rows(i) => [format!("row {i}"), format!("row {}", i + 1)],
        Border::Columns(i) => [format!("column {i}"), format!("column {}", i + 1)],
        Border::Part(part) => [part.name().into(), String::new()],
    }
}

impl Station {
    /// Smallest, usual and largest size of a box in the present window.
    fn limits(&self, part: Part) -> (f32, f32, f32) {
        let (w, h) = (self.window.0, self.window.1 - BARS);
        let passes = || match self.is_out(Module::Passes) && self.inside.is_none() {
            true => 0.0,
            false => self.extent(Part::Passes),
        };
        match part {
            Part::Controls => (240.0, 286.0, (w - 480.0) / 2.0),
            Part::Memories => (260.0, 340.0, (w - 480.0) / 2.0),
            Part::Receivers => (53.0, 138.0, h - 260.0),
            Part::Passes => (460.0, 634.0, w - 560.0),
            // As high as the whole map needs it.
            Part::Map => {
                let whole = (w - passes()) * 168.0 / 360.0 + 28.0;
                (150.0, whole.min(h * 0.62), h - 150.0)
            }
            Part::PassMap => (
                100.0,
                (self.extent(Part::Passes) * 143.0 / 360.0).min(h * 0.4),
                h - 276.0,
            ),
            Part::Frequencies => (230.0, 292.0, w - passes() - 330.0),
            Part::Picture => (380.0, 520.0, w - 560.0),
            Part::Transmit => (340.0, 440.0, w - 560.0),
            Part::Card => (320.0, 400.0, w - 700.0),
            Part::ContactMap => (80.0, 228.0, h - 220.0),
            Part::Bands => (460.0, 520.0, w - 560.0),
            Part::Space => (90.0, 194.0, h - 180.0),
            Part::ScanControls => (240.0, 286.0, (w - 480.0) / 2.0),
            Part::Found => (80.0, (h * 0.36).round(), h - 180.0),
            Part::Details => (180.0, 280.0, h - 240.0),
            Part::Talk => (330.0, 372.0, w - 620.0),
            Part::Beacon => (220.0, 262.0, (w - self.extent(Part::Talk)) * 0.4),
            Part::Dish => (260.0, 316.0, (w - self.extent(Part::Talk)) * 0.4),
            Part::Magnetic => (240.0, 400.0, w - self.extent(Part::Bands) - 420.0),
        }
    }

    /// Width or height of a box.
    pub fn extent(&self, part: Part) -> f32 {
        if let Some(size) = self.extent_inside(part) {
            return size.round();
        }
        let (least, usual, most) = self.limits(part);
        let size = self.config.sizes.get(part.name()).copied().unwrap_or(usual);
        size.min(most).max(least).round()
    }

    /// Part of a pane's height that the spectrum takes.
    pub fn part(&self) -> f32 {
        self.config
            .sizes
            .get("spectrum")
            .map_or(SPECTRUM, |p| p.clamp(0.12, 0.85))
    }

    /// Shares of the space for `count` rows or columns of radios. They add up to `count`.
    pub fn shares(&self, border: fn(usize) -> Border, count: usize) -> Vec<f32> {
        let shares: Vec<f32> = (0..count)
            .map(|i| self.weight(&weight_name(border(i))[0]))
            .collect();
        let sum: f32 = shares.iter().sum();
        shares.into_iter().map(|s| s / sum * count as f32).collect()
    }

    fn weight(&self, name: &str) -> f32 {
        self.config
            .sizes
            .get(name)
            .map_or(1.0, |w| w.clamp(0.02, 50.0))
    }

    /// The border as an element: a thin gap that can be taken a little beside it too.
    pub fn border(&self, border: Border, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let upright = border.upright();
        let held = self.pulled() == Some(border);
        let (gap, beside, wide) = match tablet() {
            true => (10.0, 0.0, 10.0),
            false => (3.0, 4.0, 7.0),
        };
        let grip = div()
            .id("grip")
            .absolute()
            .when(upright, |d| {
                d.top_0()
                    .h_full()
                    .left(px(-beside))
                    .w(px(wide))
                    .cursor(CursorStyle::ResizeLeftRight)
            })
            .when(!upright, |d| {
                d.left_0()
                    .w_full()
                    .top(px(-beside))
                    .h(px(wide))
                    .cursor(CursorStyle::ResizeUpDown)
            })
            .when(!tablet(), |d| d.hover(|d| d.bg(rgb(hue().mark))))
            .when(held, |d| d.bg(rgb(hue().accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        this.usual_size(border);
                    } else {
                        this.take_border(border, event.position);
                    }
                    cx.notify();
                }),
            )
            .child(Self::finger(cx, move |s, position| {
                s.take_border(border, position);
                true
            }));
        div()
            .id(SharedString::from(format!("border {border:?}")))
            .relative()
            .flex_none()
            .when(upright, |d| d.w(px(gap)))
            .when(!upright, |d| d.h(px(gap)))
            .child(grip)
    }

    fn usual_size(&mut self, border: Border) {
        for name in weight_name(border) {
            self.config.sizes.remove(&name);
        }
        self.save();
    }

    fn take_border(&mut self, border: Border, position: Point<Pixels>) {
        let (before, after) = match border {
            Border::Part(part) => (self.extent(part), 0.0),
            Border::Rows(i) | Border::Columns(i) => {
                let upright = border.upright();
                let places = self.places.borrow();
                let size = |i| {
                    places.get(&Place::Pane(upright, i)).map_or(0.0, |p| {
                        f32::from(if upright { p.size.width } else { p.size.height })
                    })
                };
                (size(i), size(i + 1))
            }
        };
        let from = f32::from(if border.upright() {
            position.x
        } else {
            position.y
        });
        self.pull(Pull {
            border,
            from,
            before,
            after,
        });
    }

    pub fn move_border(&mut self, pull: Pull, position: Point<Pixels>) {
        let Pull {
            border,
            from,
            before,
            after,
        } = pull;
        let moved = f32::from(if border.upright() {
            position.x
        } else {
            position.y
        }) - from;
        let [first, second] = weight_name(border);
        match border {
            Border::Part(part) => {
                // These lie left of or above their border.
                let leads = matches!(
                    part,
                    Part::Controls
                        | Part::ScanControls
                        | Part::Frequencies
                        | Part::Map
                        | Part::PassMap
                        | Part::Magnetic
                );
                let (least, _, most) = self.limits(part);
                let size = if leads {
                    before + moved
                } else {
                    before - moved
                };
                self.config.sizes.insert(first, size.min(most).max(least));
            }
            Border::Rows(_) | Border::Columns(_) => {
                let both = before + after;
                if both <= 0.0 {
                    return;
                }
                let least = SMALLEST.min(both / 3.0);
                let part = (before + moved).clamp(least, both - least) / both;
                let weight = self.weight(&first) + self.weight(&second);
                self.config.sizes.insert(first, weight * part);
                self.config.sizes.insert(second, weight * (1.0 - part));
            }
        }
    }
}
