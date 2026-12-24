// SPDX-License-Identifier: MPL-2.0

//! Measuring in the spectrum and the waterfall: a box drawn with the mouse, a card with what is in it, and the question
//! what kind of signal that is.

use gpui::{
    Bounds, Context, CursorStyle, Div, MouseButton, Pixels, Point, Stateful, canvas, div, fill,
    point, prelude::*, px, rgb,
};
use perfect_sdr_engine::{Examined, Finding, Progress, SignalKind};

use crate::scope::{Area, Spot};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;

/// Size of the card.
const WIDTH: f32 = 252.0;
/// So close to an edge of the box in pixels, the mouse moves the edge.
const CLOSE: f32 = 5.0;
/// Less than this far, the mouse was only clicked.
const STILL: f32 = 4.0;
/// Narrower parts are examined with this width in Hz, which leaves room for the noise beside a signal.
const NARROWEST: f64 = 600.0;

/// Which edges of the box the mouse moves; with none it draws a new one.
#[derive(Clone, Copy, PartialEq, Default)]
struct Edges {
    /// The left one if true, the right one if false.
    side: Option<bool>,
    /// The upper one if true, the lower one if false.
    end: Option<bool>,
}

struct Pull {
    device: usize,
    start: Point<Pixels>,
    from: Spot,
    edges: Edges,
    moved: bool,
}

/// The box, of which there is one at a time.
#[derive(Default)]
pub struct Measuring {
    /// The mouse draws boxes. A click still tunes.
    pub on: bool,
    /// The radio it is on, and what is marked.
    pub marked: Option<(usize, Area)>,
    pull: Option<Pull>,
}

pub fn width_text(hz: f64) -> String {
    match hz {
        hz if hz >= 999_500.0 => format!("{:.3} MHz", hz / 1e6),
        hz if hz >= 99_950.0 => format!("{:.0} kHz", hz / 1e3),
        hz if hz >= 999.5 => format!("{:.1} kHz", hz / 1e3),
        hz => format!("{hz:.0} Hz"),
    }
}

/// How well a guess fits, in words.
pub fn fit_text(fit: f32) -> &'static str {
    match fit {
        f if f >= 0.75 => "Fits well",
        f if f >= 0.4 => "Possible",
        _ => "Unsure",
    }
}

/// What the numbers of data say.
pub fn facts(finding: &Finding) -> Vec<String> {
    let mut facts = Vec::new();
    if let Some(rate) = finding.symbol_rate {
        let digits = usize::from(rate < 100.0) * 2;
        facts.push(format!("{rate:.digits$} changes per second"));
    }
    if let Some(shift) = finding.shift {
        facts.push(format!(
            "Frequencies about {} apart",
            width_text(shift as f64)
        ));
    }
    if let Some(used) = finding.used_by() {
        facts.push(format!("Used by: {used}"));
    }
    facts
}

impl Station {
    /// Switches between drawing boxes and tuning by dragging. Off takes the box away too.
    pub fn toggle_measuring(&mut self) {
        self.measuring.on = !self.measuring.on;
        if !self.measuring.on {
            self.clear_box();
        }
    }

    /// Takes the box away. False if there was none.
    pub fn clear_box(&mut self) -> bool {
        self.measuring.pull = None;
        let Some((device, _)) = self.measuring.marked.take() else {
            return false;
        };
        self.forget_examination(device);
        true
    }

    fn forget_examination(&self, device: usize) {
        if let Some(Source::Live { engine, .. }) = self.radio(device).map(|r| &r.source)
            && engine.examination().is_some()
        {
            engine.examine(None);
        }
    }

    pub fn mark(&mut self, device: usize, area: Area) {
        if self.measuring.marked.is_some_and(|m| m == (device, area)) {
            return;
        }
        // The answer belongs to the old box. A pull that is going on goes on.
        if let Some((old, _)) = self.measuring.marked.replace((device, area)) {
            self.forget_examination(old);
        }
    }

    fn edges_at(&self, device: usize, position: Point<Pixels>) -> Edges {
        let mut edges = Edges::default();
        let place = self.measuring.marked.filter(|m| m.0 == device);
        let place = place
            .zip(self.radio(device))
            .and_then(|((_, area), radio)| {
                let scope = radio.scope.borrow();
                Some(scope.place_of(&area, (radio.center, radio.span))?.0)
            });
        let Some(place) = place.filter(|p| p.dilate(px(CLOSE)).contains(&position)) else {
            return edges;
        };
        let near = |a: Pixels, b: Pixels| f32::from(a - b).abs() <= CLOSE;
        // A narrow box is moved at its right edge.
        if near(position.x, place.right()) {
            edges.side = Some(false);
        } else if near(position.x, place.left()) {
            edges.side = Some(true);
        }
        if near(position.y, place.bottom()) {
            edges.end = Some(false);
        } else if near(position.y, place.top()) {
            edges.end = Some(true);
        }
        edges
    }

    /// The mouse pointer while boxes are drawn.
    pub fn box_cursor(&self, device: usize, position: Point<Pixels>) -> Option<CursorStyle> {
        if !self.measuring.on {
            return None;
        }
        Some(match self.edges_at(device, position) {
            Edges {
                side: Some(a),
                end: Some(b),
            } if a == b => CursorStyle::ResizeUpLeftDownRight,
            Edges {
                side: Some(_),
                end: Some(_),
            } => CursorStyle::ResizeUpRightDownLeft,
            Edges { side: Some(_), .. } => CursorStyle::ResizeLeftRight,
            Edges { end: Some(_), .. } => CursorStyle::ResizeUpDown,
            _ => CursorStyle::Crosshair,
        })
    }

    /// Begins a box, or takes the one there is at an edge. False if the mouse does something else.
    pub fn grab_box(&mut self, device: usize, position: Point<Pixels>) -> bool {
        if !self.measuring.on {
            return false;
        }
        let edges = self.edges_at(device, position);
        let Some(from) = self.spot(device, position, None) else {
            return false;
        };
        self.measuring.pull = Some(Pull {
            device,
            start: position,
            from,
            edges,
            moved: false,
        });
        true
    }

    fn spot(&self, device: usize, position: Point<Pixels>, like: Option<Spot>) -> Option<Spot> {
        let radio = self.radio(device)?;
        let scope = radio.scope.borrow();
        scope.spot(position, (radio.center, radio.span), like)
    }

    pub fn pull_box(&mut self, position: Point<Pixels>) {
        let Some(pull) = &mut self.measuring.pull else {
            return;
        };
        let way = position - pull.start;
        pull.moved |= f32::from(way.x).abs().max(f32::from(way.y).abs()) >= STILL;
        let (device, from, edges, moved) = (pull.device, pull.from, pull.edges, pull.moved);
        let Some(to) = self.spot(device, position, Some(from)).filter(|_| moved) else {
            return;
        };
        let old = self.measuring.marked.filter(|m| m.0 == device).map(|m| m.1);
        let area = match old.filter(|_| edges != Edges::default()) {
            None => Area::between(from, to),
            Some(old) => {
                let mut area = old;
                match edges.side {
                    Some(true) => area.low = to.hz.min(old.high),
                    Some(false) => area.high = to.hz.max(old.low),
                    None => {}
                }
                if let (Some(rows), Some(row)) = (&mut area.rows, to.row) {
                    match edges.end {
                        // Newer rows are further up.
                        Some(true) => rows.1 = row.max(rows.0),
                        Some(false) => rows.0 = row.min(rows.1),
                        None => {}
                    }
                }
                if let (Some(levels), Some(level)) = (&mut area.levels, to.level) {
                    match edges.end {
                        Some(true) => levels.1 = level.max(levels.0),
                        Some(false) => levels.0 = level.min(levels.1),
                        None => {}
                    }
                }
                area
            }
        };
        self.mark(device, area);
    }

    /// The mouse button is up. If it was only clicked, it tunes as always.
    pub fn drop_box(&mut self) {
        if let Some(pull) = self.measuring.pull.take().filter(|p| !p.moved)
            && let Some(hz) = self.frequency_at(pull.device, pull.start)
        {
            self.tune_radio(pull.device, hz);
        }
    }

    /// Asks what the signal under the mouse is.
    pub fn identify_at(&mut self, device: usize, position: Point<Pixels>) {
        if let Some(spot) = self.spot(device, position, None) {
            // As exact as one can point at something.
            let near = self.radio(device).map_or(0.0, |r| r.span / 200.0);
            self.identify_near(device, spot.hz, near);
        }
    }

    /// Whether the past is on the screen, which cannot be listened to for this. Says so.
    fn only_past(&mut self, device: usize) -> bool {
        let past = self
            .radio(device)
            .is_some_and(|r| r.scope.borrow().past().is_some());
        if past {
            let text = "Go back to the present to identify a signal";
            self.notice = Some((text.into(), self.ticks));
        }
        past
    }

    fn identify_near(&mut self, device: usize, hz: f64, near: f64) {
        if self.only_past(device) {
            return;
        }
        let found = self
            .radio(device)
            .and_then(|r| r.scope.borrow().signal_at(hz, near));
        match found {
            Some((low, high)) => {
                let area = Area {
                    low,
                    high,
                    rows: None,
                    levels: None,
                };
                self.mark(device, area);
                self.identify();
            }
            None => self.notice = Some(("There is no signal here".into(), self.ticks)),
        }
    }

    /// Asks what is in the box, or without one what the selected receiver is tuned to.
    pub fn identify(&mut self) {
        let Some((device, area)) = self.measuring.marked else {
            if let Some((device, hz, edges)) =
                self.receiver().map(|r| (r.device, r.received(), r.edges()))
            {
                let middle = hz + (edges.0 + edges.1) / 2.0;
                self.identify_near(device, middle, (edges.1 - edges.0) / 2.0);
            }
            return;
        };
        if self.only_past(device) {
            return;
        }
        let notice = match self.radio(device).map(|r| (&r.source, r.running)) {
            // It does not stay on one part of the band for long enough.
            Some((Source::Live { .. }, true))
                if self.radio(device).is_some_and(|r| r.searching) =>
            {
                "The radio is scanning, stop the scan first"
            }
            Some((Source::Live { engine, status, .. }, true)) => {
                let (center, rate) = (status.settings.center, status.settings.sample_rate as f64);
                let half = area.width().max(NARROWEST) / 2.0;
                let low = (area.middle() - half).max(center - rate / 2.0);
                let high = (area.middle() + half).min(center + rate / 2.0);
                engine.examine(Some((low, high)));
                return;
            }
            Some((Source::Live { .. }, false)) => "The radio is stopped",
            Some(_) => "Only signals of a real radio can be identified",
            None => return,
        };
        self.notice = Some((notice.into(), self.ticks));
    }

    /// How far the question what is in the box has come.
    pub fn answer(&self) -> Option<Progress> {
        match &self.radio(self.measuring.marked?.0)?.source {
            Source::Live { engine, .. } => engine.examination().map(|e| e.progress),
            Source::Sample { .. } => None,
        }
    }

    /// Tunes to the signal that was found, with the mode and the filter for it.
    pub fn listen_to_found(&mut self) {
        let (Some(Progress::Found(found)), Some((device, _))) =
            (self.answer(), self.measuring.marked)
        else {
            return;
        };
        let Some(mode) = found.finding.mode().map(Mode::from_engine) else {
            return;
        };
        let carrier = (found.carrier / 10.0).round() * 10.0;
        self.tune_radio(device, carrier);
        if self.receiver().is_none_or(|r| r.frequency != carrier) {
            return;
        }
        self.set_mode(mode);
        let needed = found.finding.width as f64 / 1e3 * 1.15;
        if let Some(rx) = self.receivers.get_mut(self.selected)
            && matches!(mode, Mode::Am | Mode::Nfm)
            && needed > rx.width
        {
            rx.width = (needed * 2.0).ceil().min(mode.widest() * 2.0) / 2.0;
        }
        self.sync();
    }

    /// The box and its card, above the spectrum and the waterfall of a radio.
    pub fn measured(&self, radio: &Radio, cx: &mut Context<Self>) -> Option<Div> {
        let (device, area) = self.measuring.marked?;
        if device != radio.device {
            return None;
        }
        let view = (radio.center, radio.span);
        let scope = radio.scope.clone();
        let drawing = canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let Some((marked, beside)) = scope.borrow().place_of(&area, view) else {
                    return;
                };
                let line = hue().text_strong;
                window.paint_quad(fill(marked, clear(line, 0x1c)));
                window.paint_quad(fill(beside, clear(line, 0x0c)));
                let mut edge = |x: Pixels, y: Pixels, w: Pixels, h: Pixels, opacity: u32| {
                    let bounds = Bounds::new(point(x, y), gpui::size(w, h));
                    window.paint_quad(fill(bounds, clear(line, opacity)));
                };
                let one = px(1.0);
                for (b, opacity) in [(marked, 0xe0), (beside, 0x50)] {
                    edge(b.left(), b.top(), one, b.size.height, opacity);
                    edge(b.right() - one, b.top(), one, b.size.height, opacity);
                }
                edge(marked.left(), marked.top(), marked.size.width, one, 0xe0);
                edge(
                    marked.left(),
                    marked.bottom() - one,
                    marked.size.width,
                    one,
                    0xe0,
                );
            },
        );
        let bounds = radio.scope.borrow().bounds;
        let place = radio.scope.borrow().place_of(&area, view);
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        // Beside the box, so that both can be seen, and low, where the waterfall is oldest.
        let left = place.map_or(0.0, |p| f32::from(p.0.left() - bounds.left()));
        let right = place.map_or(0.0, |p| f32::from(p.0.right() - bounds.left()));
        let x = match (right + 10.0 + WIDTH < w, left > WIDTH + 10.0) {
            (true, _) => right + 10.0,
            (_, true) => left - WIDTH - 10.0,
            _ => (w - WIDTH - 10.0).max(0.0),
        };
        let card = self.measure_card(radio, &area, cx);
        Some(
            div()
                .absolute()
                .size_full()
                .top_0()
                .left_0()
                .overflow_hidden()
                .child(drawing.absolute().size_full())
                .child(
                    card.absolute()
                        .left(px(x))
                        .bottom(px(8.0))
                        .max_h(px((h - 16.0).max(60.0))),
                ),
        )
    }

    fn measure_card(&self, radio: &Radio, area: &Area, cx: &mut Context<Self>) -> Stateful<Div> {
        let unit = if radio.is_sample() { "dBm" } else { "dB" };
        let line = |name: &'static str, value: String| {
            row()
                .justify_between()
                .gap(px(8.0))
                .child(dim(name))
                .child(value)
        };
        let scope = radio.scope.borrow();
        let mut lines = vec![
            line("Middle", format!("{} MHz", mhz(area.middle()))),
            line("Width of the box", width_text(area.width())),
        ];
        if let Some(time) = scope.duration(area) {
            lines.push(line("Duration", format!("{:.2} s", time.as_secs_f32())));
        }
        if let Some((low, high)) = area.levels {
            lines.push(line("Height of the box", format!("{:.0} dB", high - low)));
        }
        match scope.measure(area) {
            Some(m) => {
                if let Some((width, _)) = m.signal {
                    lines.push(line("Width of the signal", width_text(width)));
                }
                lines.push(line(
                    "Strongest",
                    format!("{:.0} {unit}, {} MHz", m.peak, mhz(m.peak_at)),
                ));
                lines.push(line(
                    "Above the noise",
                    format!("{:.0} dB", m.peak - m.noise),
                ));
            }
            None => lines.push(row().child(dim("No longer in the waterfall"))),
        }
        drop(scope);
        let content = column()
            .id("measured")
            .occlude()
            .w(px(WIDTH))
            .overflow_y_scroll()
            .px(px(10.0))
            .pt(px(4.0))
            .pb(px(9.0))
            .bg(rgb(hue().popup))
            .border_1()
            .border_color(rgb(hue().edge))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .flex_none()
                    .child(bold("Measurement"))
                    .children(self.info("Measure", cx))
                    .child(div().flex_1())
                    .child(
                        close("close measurement")
                            .mr(px(-7.0))
                            .on_click(Self::act(cx, |s| _ = s.clear_box())),
                    ),
            )
            .children(lines)
            .child(rule().my(px(6.0)));
        let ask = |label: &'static str, cx: &mut Context<Self>| {
            button("identify", label, false)
                .flex_1()
                .on_click(Self::act(cx, |s| s.identify()))
        };
        match self.answer() {
            None => content.child(row().child(ask("What is this signal?", cx))),
            Some(Progress::Listening(false)) => content.child(dim("Listening for 3 seconds…")),
            Some(Progress::Listening(true)) => content.child(dim("Waiting for the signal…")),
            Some(Progress::Nothing) => content
                .child(div().pb(px(6.0)).child("No signal came in the box"))
                .child(row().child(ask("Try again", cx))),
            Some(Progress::Interrupted) => content
                .child(
                    div()
                        .pb(px(6.0))
                        .child("The radio does not receive this now"),
                )
                .child(row().child(ask("Try again", cx))),
            Some(Progress::Found(found)) => {
                let mode = found.finding.mode().map(Mode::from_engine);
                content.child(Self::found(&found)).child(
                    row()
                        .gap(px(6.0))
                        .pt(px(6.0))
                        .children(mode.map(|m| {
                            button("listen", format!("Listen in {}", m.label()), false)
                                .flex_1()
                                .on_click(Self::act(cx, |s| s.listen_to_found()))
                        }))
                        .child(ask("Again", cx)),
                )
            }
        }
    }

    fn found(found: &Examined) -> Div {
        let finding = &found.finding;
        let Some(best) = finding.guesses.first() else {
            let weak = finding.snr_db < perfect_sdr_engine::LEAST_SNR;
            return column()
                .child(bold(if weak {
                    "Too weak to tell"
                } else {
                    "Unknown kind"
                }))
                .child(dim(format!("{} wide", width_text(finding.width as f64))));
        };
        let others: Vec<_> = finding.guesses[1..]
            .iter()
            .map(|g| g.kind.label())
            .collect();
        column()
            .child(
                row()
                    .justify_between()
                    .gap(px(8.0))
                    .child(bold(best.kind.label()))
                    .child(dim(fit_text(best.fit)).flex_none()),
            )
            .children(facts(finding).into_iter().map(|f| div().child(f)))
            .children(
                (best.kind == SignalKind::Carrier).then(|| dim("Or AM or FM while nobody speaks")),
            )
            .children((!others.is_empty()).then(|| dim(format!("Or: {}", others.join(", ")))))
            .child(dim(format!(
                "{} wide at {} MHz",
                width_text(finding.width as f64),
                mhz(found.frequency)
            )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_widths_as_they_are_read() {
        let texts = [120.4, 999.6, 12_520.0, 200_400.0, 1_536_000.0].map(width_text);
        assert_eq!(
            texts,
            ["120 Hz", "1.0 kHz", "12.5 kHz", "200 kHz", "1.536 MHz"]
        );
    }
}
