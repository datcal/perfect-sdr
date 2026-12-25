// SPDX-License-Identifier: MPL-2.0

//! The QO-100 screen, which takes the place of map and passes: this satellite stands still. What it shows is worked out
//! in `qo100.rs`. Sending is an example so far, and says so.

use gpui::{
    AnyElement, Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels,
    Point, ScrollEvent, ScrollSource, SharedString, Stateful, TextAlign, canvas, div, prelude::*,
    px, relative, rgb,
};

use crate::borders::{Border, Part};
use crate::choice::At;
use crate::draw::{Brush, drawing};
use crate::qo100::{self, Kind, NEAR, dish, segment};
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

/// Ends of the bar that compares a station with the beacon, in dB.
const BAR: (f32, f32) = (-20.0, 10.0);

fn head() -> Div {
    row()
        .flex_none()
        .h(px(26.0))
        .pl(px(10.0))
        .pr(px(4.0))
        .gap(px(8.0))
        .bg(rgb(hue().header))
        .whitespace_nowrap()
        .overflow_hidden()
}

fn body() -> Div {
    column().flex_none().px(px(10.0)).py(px(6.0)).gap(px(4.0))
}

fn soft(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_color(rgb(hue().text_soft))
        .child(text.into())
}

/// A frequency in groups of three digits.
pub fn grouped(hz: f64) -> String {
    let hz = hz.round() as u64;
    format!(
        "{} {:03} {:03}",
        hz / 1_000_000,
        hz / 1000 % 1000,
        hz % 1000
    )
}

/// An arrow from one point to another.
fn arrow(b: &mut Brush, from: (f32, f32), to: (f32, f32)) {
    let color = rgb(hue().text_strong);
    b.shape(&[from, to], Some(1.8), color);
    let turn = (to.1 - from.1).atan2(to.0 - from.0);
    let side = |a: f32| (to.0 - 9.0 * (turn + a).cos(), to.1 - 9.0 * (turn + a).sin());
    b.shape(&[to, side(0.42), side(-0.42)], None, color);
}

impl Station {
    pub fn qo100_screen(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut left = column().flex_1().min_w_0().child(self.panes(cx));
        let here = |m| !self.is_out(m);
        let below = [Module::CloseUp, Module::Beacon, Module::Dish];
        if self.is_on("Details") && below.into_iter().any(here) {
            let mut cells: Vec<AnyElement> = Vec::new();
            if here(Module::CloseUp) {
                cells.push(self.close_up(cx).into_any_element());
            }
            for (module, part) in [(Module::Beacon, Part::Beacon), (Module::Dish, Part::Dish)] {
                if !here(module) {
                    continue;
                }
                if !cells.is_empty() {
                    cells.push(self.border(Border::Part(part), cx).into_any_element());
                }
                let content = match module {
                    Module::Beacon => self.beacon_box(cx),
                    _ => self.dish_box(cx),
                };
                let content = match here(Module::CloseUp) {
                    true => content.flex_none().w(px(self.extent(part))),
                    false => content.flex_1().min_w_0(),
                };
                cells.push(content.into_any_element());
            }
            left = left
                .child(self.border(Border::Part(Part::Details), cx))
                .child(
                    row()
                        .items_stretch()
                        .flex_none()
                        .h(px(self.extent(Part::Details)))
                        .children(cells),
                );
        }
        let mut parts = vec![left.into_any_element()];
        if here(Module::Talk) {
            parts.push(self.border(Border::Part(Part::Talk), cx).into_any_element());
            parts.push(self.talk(cx).into_any_element());
        }
        parts
    }

    /// The small buttons of the ribbon that lead to the parts of the transponder.
    pub fn qo100_places(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        use crate::search::Kind::Do;
        let now = self.qo100_downlink().and_then(segment);
        let whole = button("whole", "Whole", false).on_click(self.does(
            cx,
            "Show the whole transponder",
            "Go to",
            Do,
            Self::show_transponder,
        ));
        let goals = Self::qo100_goals().into_iter().map(|(name, part)| {
            let on = now.is_some_and(|n| n.from == part.from);
            button(name, name, on).on_click(self.does(
                cx,
                format!("QO-100: {name}"),
                "Go to",
                Do,
                move |s| s.go_to_segment(part),
            ))
        });
        let goals: Vec<_> = goals.collect();
        let back = self.way_back().map(|before| {
            let words = qo100::back_words(&before);
            button("back", words, true).on_click(self.does(
                cx,
                "Go back from QO-100",
                "Go to",
                Do,
                Self::leave_qo100,
            ))
        });
        back.into_iter()
            .chain(std::iter::once(whole))
            .chain(goals)
            .collect()
    }

    /// The frequency to tune to at a position in the close-up.
    fn near_at(&self, device: usize, position: Point<Pixels>, center: f64) -> Option<f64> {
        let near = self.transponder.near.borrow();
        let hz = near.frequency_at(position, center, NEAR)?.0;
        let raster = self.receiver().map_or(100.0, |r| r.mode.raster());
        let hz = hz - self.drift_at(device, hz);
        Some((hz / raster).round() * raster)
    }

    /// Spectrum and waterfall of a few stations around the receiver.
    pub fn close_up(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let title = head()
            .child(self.title("Close-up", "Close-up", cx))
            .child(soft(match self.tablet.on {
                true => "24 kHz",
                false => "24 kHz around the receiver",
            }))
            .child(div().flex_1())
            .children(self.out_button(Module::CloseUp, cx));
        let part = column()
            .id("close-up")
            .flex_1()
            .min_w_0()
            .bg(rgb(hue().panel))
            .child(title);
        let Some((rx, radio)) = self.receiver().zip(self.current()) else {
            return part;
        };
        let (low, high) = rx.edges();
        let center = rx.received() + (low + high) / 2.0;
        let mut look = self.look(radio, center, NEAR, true);
        let pointer = self.transponder.near.borrow().pointer;
        look.aim = pointer
            .and_then(|p| self.near_at(rx.device, p, center))
            .filter(|_| !self.is_on("Frequency lock"))
            .and_then(|hz| self.aim_at(rx.device, hz));
        look.persistence = false;
        look.relief = false;
        if let Some(air) = &mut look.air {
            // Its name stands above it in the large picture.
            air.limit = air.limit.map(|l| (l.0, "Beacon"));
        }
        let here = At::On(self.place());
        let (scope, device) = (self.transponder.near.clone(), radio.device);
        let hovered = scope.clone();
        let picture = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| scope.borrow_mut().paint(bounds, &look, window, cx),
        );
        part.child(
            div()
                .id("near spectrum")
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .cursor(CursorStyle::Crosshair)
                .child(picture.size_full())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        if let Some(hz) = this.near_at(device, event.position, center) {
                            this.tune_radio(device, hz);
                        }
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    this.transponder.near.borrow_mut().pointer = Some(event.position);
                    cx.notify();
                }))
                .on_hover(move |inside, window, _| {
                    if !inside {
                        hovered.borrow_mut().pointer = None;
                        window.refresh();
                    }
                })
                .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                    // A finger taps to tune. Sliding over the picture must not change the frequency.
                    if event.source == ScrollSource::Touch {
                        return;
                    }
                    let steps = this.scroll_steps(&event.delta);
                    if steps != 0.0 {
                        this.at(here, |s| s.nudge(steps));
                        cx.notify();
                    }
                })),
        )
    }

    /// How well the beacon is received and where it drifts.
    pub fn beacon_box(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.is_on(qo100::LOCK);
        let drifts = self.transponder.drifts();
        let empty = drifts.len() < 2;
        let line = |label: Div, value: String| {
            row()
                .h(px(28.0))
                .px(px(6.0))
                .justify_between()
                .whitespace_nowrap()
                .child(label.text_color(rgb(hue().text_dim)))
                .child(value)
        };
        let graph = drawing(1.0, move |b| {
            let (w, h) = b.size;
            b.scale = 1.0;
            b.rect(0.0, 0.0, w, h, rgb(theme().plot));
            for i in 1..3 {
                b.rect(w * i as f32 / 3.0, 0.0, 1.0, h, rgb(theme().grid));
            }
            let range =
                |pick: fn(f64, f64) -> f64, start| drifts.iter().map(|d| d.1).fold(start, pick);
            let (low, high) = (range(f64::min, f64::MAX), range(f64::max, f64::MIN));
            if empty {
                let words = "Fills while the beacon is locked";
                let at = (w / 2.0, h / 2.0 + 4.0);
                b.text(words, at, 12.0, TextAlign::Center, hue().text_dim, None);
                return;
            }
            // Less than this is no drift worth a hill.
            let span = (high - low).max(200.0);
            let middle = (high + low) / 2.0;
            let line: Vec<_> = drifts
                .iter()
                .map(|(ago, hz)| {
                    let y = 0.5 - (hz - middle) / span * 0.8;
                    ((1.0 - ago / 30.0) * w, y as f32 * h)
                })
                .collect();
            b.shape(&line, Some(1.4), rgb(hue().text));
            let words = format!("{:.2} kHz high", span / 1e3);
            b.text(
                &words,
                (4.0, 12.0),
                11.0,
                TextAlign::Left,
                hue().text_dim,
                None,
            );
        });
        self.scrolls(
            "beacon",
            column()
                .id("beacon")
                .when(phone(), |d| d.w_full())
                .bg(rgb(hue().panel))
                .overflow_y_scroll()
                .child(
                    head()
                        .child(self.title("Beacon", qo100::LOCK, cx))
                        .child(div().flex_1())
                        .child(
                            flat("lock", if on { "Lock is on" } else { "Lock is off" })
                                .on_click(Self::act(cx, |s| s.toggle(qo100::LOCK))),
                        )
                        .children(self.out_button(Module::Beacon, cx)),
                )
                .child(
                    body()
                        .gap_0()
                        .child(line(
                            div().child("Middle beacon"),
                            format!("{:.3} MHz", qo100::BEACON / 1e6),
                        ))
                        .children(self.beacon_lines(cx).into_iter().take(3))
                        .child(div().mt(px(4.0)).h(px(54.0)).child(graph))
                        .child(
                            row()
                                .px(px(6.0))
                                .justify_between()
                                .text_size(px(small()))
                                .text_color(rgb(hue().text_dim))
                                .child("30 min ago")
                                .child("Now"),
                        )
                        .child(
                            line(
                                self.label("LNB", qo100::LNB, cx),
                                format!("{} MHz", self.converter() / 1e6),
                            )
                            .id("lnb")
                            .cursor_pointer()
                            .on_click(Self::act(cx, |s| s.open_settings("Satellites"))),
                        ),
                ),
            cx,
        )
    }

    /// Where the dish has to look, for the place of the station.
    pub fn dish_box(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let title = head()
            .child(self.title("Dish", "Dish", cx))
            .child(soft(match self.sky.home() {
                Some(_) => format!("From grid {}", self.text("Grid locator")),
                None => String::new(),
            }))
            .child(div().flex_1())
            .children(self.out_button(Module::Dish, cx));
        let part = column()
            .id("dish")
            .when(phone(), |d| d.w_full())
            .bg(rgb(hue().panel))
            .overflow_y_scroll()
            .child(title);
        let Some(place) = self.sky.home() else {
            return part.child(
                body()
                    .items_start()
                    .gap(px(10.0))
                    .child(
                        "Enter the grid locator of your station to see where the dish has to look.",
                    )
                    .child(
                        button("My location", "My location", false)
                            .on_click(Self::act(cx, |s| s.open_settings("Station"))),
                    ),
            );
        };
        let to = dish(&place);
        let picture = drawing(300.0, move |b| {
            let dark = rgb(hue().mark);
            let text = |b: &mut Brush, name: &str, x: f32, y: f32| {
                b.text(name, (x, y), 11.0, TextAlign::Center, hue().text_soft, None);
            };
            b.circle((50.0, 48.0), 32.0, Some(1.0), dark);
            for (name, x, y) in [
                ("N", 50.0, 12.0),
                ("E", 90.0, 52.0),
                ("S", 50.0, 92.0),
                ("W", 9.0, 52.0),
            ] {
                text(b, name, x, y);
            }
            let (sin, cos) = (to.azimuth as f32).to_radians().sin_cos();
            arrow(b, (50.0, 48.0), (50.0 + 30.0 * sin, 48.0 - 30.0 * cos));

            let foot = (122.0, 72.0);
            b.shape(&[(112.0, 72.0), (186.0, 72.0)], Some(1.0), dark);
            let (sin, cos) = (to.elevation as f32).to_radians().sin_cos();
            let tip = (foot.0 + 60.0 * cos, foot.1 - 60.0 * sin);
            arrow(b, foot, tip);
            let bow: Vec<_> = (0..=20)
                .map(|i| {
                    let a = (to.elevation as f32 * i as f32 / 20.0).to_radians();
                    (foot.0 + 34.0 * a.cos(), foot.1 - 34.0 * a.sin())
                })
                .collect();
            b.shape(&bow, Some(1.0), rgb(hue().text_dim));

            b.circle((250.0, 48.0), 32.0, Some(1.0), dark);
            b.shapes(
                &[vec![(250.0, 16.0), (250.0, 80.0)]],
                Some(1.0),
                Some(3.0),
                dark,
            );
            // Counterclockwise from behind: the top goes to the left.
            let (sin, cos) = (to.skew as f32).to_radians().sin_cos();
            let end = |r: f32| (250.0 - r * sin, 48.0 - r * cos);
            b.shape(&[end(30.0), end(-30.0)], Some(2.0), rgb(hue().text_strong));
            b.circle((250.0, 48.0), 8.0, None, rgb(hue().panel));
            b.circle((250.0, 48.0), 8.0, Some(1.6), rgb(hue().text_strong));
        });
        let value = |name: &'static str, degrees: f64| {
            column()
                .flex_1()
                .items_center()
                .child(
                    div()
                        .text_size(px(16.0))
                        .line_height(px(21.0))
                        .font_weight(MEDIUM)
                        .child(format!("{degrees:.1}°")),
                )
                .child(dim(name))
        };
        let words = match to {
            _ if to.elevation <= 0.0 => {
                "QO-100 is below your horizon. It cannot be received there.".to_string()
            }
            _ if to.skew.abs() < 0.5 => "The LNB stays upright.".into(),
            _ => format!(
                "Turn the LNB {}, seen from behind the dish.",
                if to.skew > 0.0 {
                    "counterclockwise"
                } else {
                    "clockwise"
                }
            ),
        };
        part.child(
            body()
                .child(
                    div()
                        .w_full()
                        .max_w(px(420.0))
                        .mx_auto()
                        .h(px(either(138.0, 98.0)))
                        .child(picture),
                )
                .child(
                    row()
                        .child(value("Azimuth", to.azimuth))
                        .child(value("Elevation", to.elevation))
                        .child(value("LNB skew", to.skew.abs())),
                )
                .child(div().mt(px(4.0)).child(words))
                .child(
                    row()
                        .gap(px(8.0))
                        .child(
                            button("aim", qo100::AIM, self.is_on(qo100::AIM))
                                .on_click(Self::act(cx, |s| s.toggle(qo100::AIM))),
                        )
                        .children(self.info(qo100::AIM, cx)),
                )
                .child(dim(format!(
                    "{:.0} km away. Azimuth from true north.",
                    to.distance
                ))),
        )
    }

    /// The right side: receive, compare, send, log.
    pub fn talk(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let here = self.qo100_downlink();
        self.scrolls(
            "talk",
            column()
                .id("talk")
                .flex_none()
                .w(px(self.extent(Part::Talk)))
                .bg(rgb(hue().panel))
                .overflow_y_scroll()
                .child(self.listening(here, cx))
                .when(here.is_some(), |d| {
                    d.child(self.compared(cx))
                        .child(self.sending(cx))
                        .child(self.quick_log(cx))
                }),
            cx,
        )
    }

    fn listening(&self, here: Option<f64>, cx: &mut Context<Self>) -> Div {
        let title = head()
            .child(self.title("Receive", "QO-100 receive", cx))
            .child(soft(here.and_then(segment).map_or("", |p| p.usage.words())))
            .child(div().flex_1())
            .children(self.out_button(Module::Talk, cx));
        let Some(rx) = self.receiver() else {
            let add = button("add", "Add a radio", false)
                .on_click(Self::act(cx, |s| s.dialog = Some(Dialog::Radios)));
            return column().flex_none().child(title).child(
                body()
                    .items_start()
                    .child("There is no receiver.")
                    .child(add),
            );
        };
        if here.is_none() {
            let words = format!(
                "The selected receiver is on {:.3} MHz, not on the transponder. A converter (LNB) at the dish brings \
                 QO-100 to {:.3} MHz at the radio.",
                rx.frequency / 1e6,
                (qo100::BEACON - self.converter()) / 1e6,
            );
            let go =
                button("go", "Tune it to QO-100", true).on_click(Self::act(cx, Self::open_qo100));
            return column()
                .flex_none()
                .child(title)
                .child(body().items_start().gap(px(10.0)).child(words).child(go));
        }
        let kind = self.sending_kind();
        let kinds = [
            ("USB", Kind::Voice),
            ("CW", Kind::Cw),
            ("Digital", Kind::Digital),
        ]
        .map(|(name, k)| {
            button(name, name, kind == Some(k))
                .flex_1()
                .on_click(Self::act(cx, move |s| s.set_kind(k)))
        });
        let linked = self.is_on("Link send");
        let own = self.own_uplink().unwrap_or_default();
        let scale = ((self.extent(Part::Talk) - 24.0) / 292.0).clamp(0.9, 1.25);
        column().flex_none().child(title).child(
            body()
                .child(self.digits(self.selected(), scale, cx))
                .child(
                    row()
                        .h(px(28.0))
                        .gap(px(6.0))
                        .whitespace_nowrap()
                        .child(
                            self.label("Send on", "Send frequency", cx)
                                .text_color(rgb(hue().text_dim)),
                        )
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(MEDIUM)
                                .child(grouped(own)),
                        )
                        .child(div().flex_1())
                        .when(!linked, |d| {
                            d.child(
                                flat("lower", "\u{2212}100")
                                    .on_click(Self::act(cx, |s| s.send_apart(-100.0))),
                            )
                            .child(
                                flat("higher", "+100")
                                    .on_click(Self::act(cx, |s| s.send_apart(100.0))),
                            )
                        })
                        .child(
                            button("link", if linked { "Linked" } else { "Not linked" }, linked)
                                .on_click(Self::act(cx, |s| s.toggle("Link send"))),
                        ),
                )
                .child(row().id("kinds").gap(px(5.0)).children(kinds))
                .children(self.way_back().map(|before| {
                    button("back", qo100::back_words(&before), false)
                        .on_click(Self::act(cx, Self::leave_qo100))
                }))
                .child(self.slider_row("Volume", Slider::Volume, format!("{:.0}%", rx.volume), cx)),
        )
    }

    /// The station here against the beacon, which nobody may outdo.
    fn compared(&self, cx: &mut Context<Self>) -> Div {
        let (over, siren) = self.against_beacon();
        let place = |db: f32| ((db - BAR.0) / (BAR.1 - BAR.0)).clamp(0.0, 1.0);
        let loud = siren || over.is_some_and(|o| o > 0.5);
        let strong = match siren {
            true => hue().transmit,
            false => hue().text_strong,
        };
        let value = over.map_or("Nothing heard".into(), |o| {
            // Adding zero takes the sign off a zero.
            format!("{:+.0} dB", o.round() + 0.0).replace('-', "\u{2212}")
        });
        let words = match (siren, loud, over) {
            (true, ..) => "LEILA's siren sounds here: too strong.",
            (_, true, _) => "Stronger than the beacon. This station has to turn down its power.",
            (.., Some(_)) => "Not stronger than the beacon.",
            _ if self.receiver().is_some_and(|r| !self.is_audible(r)) => {
                "Not measured, because another receiver of this radio has the sound. Choose this one again to hear it."
            }
            _ => "Needs the beacon and a signal where you listen.",
        };
        let scale = [
            ("\u{2212}20", -20.0),
            ("\u{2212}10", -10.0),
            ("Beacon", 0.0),
            ("+10", 10.0),
        ];
        column()
            .flex_none()
            .child(
                head()
                    .child(self.title("Signal here", "Here against beacon", cx))
                    .child(div().flex_1())
                    .child(
                        div()
                            .pr(px(6.0))
                            .font_weight(MEDIUM)
                            .text_color(rgb(strong))
                            .child(value),
                    ),
            )
            .child(
                body()
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(12.0))
                            .bg(rgb(hue().well))
                            .children(over.map(|o| {
                                div().h_full().w(relative(place(o))).bg(rgb(if loud {
                                    strong
                                } else {
                                    hue().slider
                                }))
                            }))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(-3.0))
                                    .h(px(18.0))
                                    .w(px(2.0))
                                    .left(relative(place(0.0)))
                                    .bg(rgb(hue().text_strong)),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .h(px(16.0))
                            .text_size(px(small()))
                            .text_color(rgb(hue().text_dim))
                            .children(scale.map(|(name, db)| {
                                let mark = row().absolute().w(px(60.0));
                                match db {
                                    -20.0 => mark.left_0(),
                                    10.0 => mark.right_0().justify_end(),
                                    _ => mark
                                        .left(relative(place(db)))
                                        .ml(px(-30.0))
                                        .justify_center(),
                                }
                                .child(name)
                            })),
                    )
                    .child(
                        div()
                            .when(loud, |d| d.font_weight(MEDIUM).text_color(rgb(strong)))
                            .child(words),
                    ),
            )
    }

    /// Whether one may send here, for the transmitter of the person, and a test without one.
    fn sending(&self, cx: &mut Context<Self>) -> Div {
        let verdict = match self.qo100_send() {
            Some(Ok(_)) => "The band plan allows your mode here.",
            Some(Err(why)) => why,
            None => "The receiver is not on the transponder.",
        };
        column()
            .flex_none()
            .child(head().child(self.title("Send", "QO-100 send", cx)))
            .child(
                body()
                    .gap(px(8.0))
                    .child(verdict)
                    .child(self.speak_controls(cx))
                    .child(
                        button("hear test", "Listen to the last test", false)
                            .on_click(Self::act(cx, Self::hear_test)),
                    )
                    .child(div().text_color(rgb(hue().text_dim)).child(
                        "Nothing goes on the air. Set your own transmitter to the send frequency above.",
                    )),
            )
    }

    fn quick_log(&self, cx: &mut Context<Self>) -> Div {
        let mut field = |label: &'static str, name: &'static str| {
            column()
                .child(dim(label).line_height(px(19.0)))
                .child(self.field(name, "", cx))
        };
        let fields = [
            field("Callsign", "Call").flex_1().min_w(px(80.0)),
            field("Sent", "Sent").w(px(52.0)),
            field("Received", "Received").w(px(62.0)),
        ];
        // The same fields hold a contact that is being corrected in the logbook.
        let content = match self.changing.is_some() {
            true => row().child(
                button("logbook", "Finish the change in the logbook first", false)
                    .on_click(Self::act(cx, |s| s.show(Screen::Logbook))),
            ),
            false => row().items_end().gap(px(6.0)).children(fields).child(
                button("log", "Log", true)
                    .flex_none()
                    .on_click(Self::act(cx, Self::log_contact)),
            ),
        };
        column()
            .flex_none()
            .child(head().child(self.title("Log", "Log contact", cx)))
            .child(body().child(content))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn groups_digits() {
        assert_eq!(super::grouped(2_400_050_500.0), "2400 050 500");
        assert!(
            super::qo100::plan()
                .iter()
                .all(|p| !p.usage.words().is_empty())
        );
    }
}
