// SPDX-License-Identifier: MPL-2.0

//! Draws the window: top bar, the screen for one job, status bar. Also the parts several screens share, and the
//! Receive screen without its controls.

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, CursorStyle, Div, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, ScrollEvent, SharedString,
    Stateful, Window, canvas, div, fill, point, prelude::*, px, relative, rgb, size,
};

use crate::borders::{Border, Part};
use crate::sample;
use crate::scope::{Look, Style};
use crate::station::*;
use crate::theme::*;
use crate::windows::{Module, screen_key};

fn khz(hz: f64) -> String {
    if hz >= 1e6 {
        format!("{} MHz", hz / 1e6)
    } else {
        format!("{} kHz", hz / 1e3)
    }
}

pub fn mhz(hz: f64) -> String {
    format!("{:.4}", hz / 1e6)
}

impl Render for Station {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        self.window = (f32::from(size.width), f32::from(size.height));
        self.take_picture(None);
        let menus = self.front.is_none();
        div()
            .id("station")
            .track_focus(&self.focus)
            .capture_any_mouse_down(
                cx.listener(|this, _: &MouseDownEvent, _, _| this.touched(None)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // Escape closes what is open first.
                let open = this.dialog.is_some() || this.menu.is_some() || this.popup.is_some();
                let busy = open || this.hint.is_some() || this.editing.is_some();
                if (busy && event.keystroke.key != "f11") || !screen_key(event, window) {
                    this.key(event, cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.moved(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.released()),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .font_family(FONT)
            .text_size(px(13.0))
            .line_height(px(18.0))
            .child(self.top_bar(cx))
            .child(self.ribbon_tabs(cx))
            .child(self.ribbon(cx))
            .child(
                row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .py(px(3.0))
                    .children(self.content(cx)),
            )
            .child(self.status_bar())
            .children(self.popup.map(|popup| self.list(popup, window, cx)))
            .children(
                self.menu
                    .filter(|_| menus)
                    .map(|menu| self.context_menu(menu, window, cx)),
            )
            .children(self.dialog.map(|dialog| self.dialog_window(dialog, cx)))
            .children(
                self.hint
                    .filter(|_| menus)
                    .map(|hint| self.explanation(hint, window, cx)),
            )
    }
}

impl Station {
    /// The parts of the present screen, from left to right.
    fn content(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        let edge =
            |part, cx: &mut Context<Self>| self.border(Border::Part(part), cx).into_any_element();
        match self.screen {
            Screen::Receive => {
                let here = |s: &Self, name, module| s.is_on(name) && !s.is_out(module);
                if here(self, "Controls", Module::Controls) {
                    parts.push(self.controls(cx).into_any_element());
                    parts.push(edge(Part::Controls, cx));
                }
                let mut middle = column().flex_1().min_w_0().child(self.panes(cx));
                if here(self, "Receivers", Module::Receivers) {
                    middle = middle
                        .child(edge(Part::Receivers, cx))
                        .child(self.table(cx));
                }
                parts.push(middle.into_any_element());
                if here(self, "Memories", Module::Memories) {
                    parts.push(edge(Part::Memories, cx));
                    parts.push(self.memory_list(cx).into_any_element());
                }
            }
            Screen::Satellites => {
                parts.push(self.satellites(cx).into_any_element());
                if !self.is_out(Module::Passes) {
                    parts.push(edge(Part::Passes, cx));
                    parts.push(self.selected_pass(cx).into_any_element());
                }
            }
            Screen::Sstv => {
                parts.push(self.panes(cx).into_any_element());
                if !self.is_out(Module::Picture) {
                    parts.push(edge(Part::Picture, cx));
                    parts.push(self.sstv(cx).into_any_element());
                }
            }
            Screen::Logbook => parts.push(self.logbook(cx).into_any_element()),
            Screen::Transmit => {
                parts.push(self.panes(cx).into_any_element());
                if !self.is_out(Module::Transmit) {
                    parts.push(edge(Part::Transmit, cx));
                    parts.push(self.transmit(cx).into_any_element());
                }
            }
        }
        parts
    }

    /// The small "i" beside a control, if they are switched on.
    pub fn info(&self, key: &'static str, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.config.help.then(|| {
            div()
                .id(SharedString::from(format!("info {key}")))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(20.0))
                .cursor_pointer()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(15.0))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(0x9b9b9b))
                        .bg(rgb(PANEL))
                        .text_size(px(11.0))
                        .line_height(px(13.0))
                        .font_weight(MEDIUM)
                        .text_color(rgb(0xdcdcdc))
                        .hover(|d| d.bg(rgb(0xdcdcdc)).text_color(rgb(0x111111)))
                        .child("i"),
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.hint = Some((key, event.position()));
                    cx.notify();
                }))
        })
    }

    /// A text with its info button.
    pub fn label(
        &self,
        text: impl Into<SharedString>,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .gap(px(3.0))
            .whitespace_nowrap()
            .child(text.into())
            .children(self.info(key, cx))
    }

    /// A headline with its info button.
    pub fn title(
        &self,
        text: impl Into<SharedString>,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        self.label(text, key, cx).font_weight(BOLD)
    }

    pub fn slider(&self, slider: Slider, cx: &mut Context<Self>) -> Stateful<Div> {
        let value = self.value(slider).clamp(0.0, 100.0) / 100.0;
        let places = self.places.clone();
        div()
            .id(SharedString::from(format!("{slider:?}")))
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(18.0))
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Slider(slider), bounds);
                    },
                    move |bounds: Bounds<Pixels>, (), window, _| {
                        let (x, y, w) = (bounds.origin.x, bounds.origin.y, bounds.size.width);
                        let bar = |from: Pixels, top: f32, width: Pixels, height: f32| Bounds {
                            origin: point(from, y + px(top)),
                            size: size(width, px(height)),
                        };
                        window.paint_quad(fill(bar(x, 7.5, w, 3.0), rgb(WELL)));
                        window.paint_quad(fill(bar(x, 7.5, w * value, 3.0), rgb(0x8d8d8d)));
                        let thumb = bar(x + (w - px(9.0)) * value, 1.5, px(9.0), 15.0);
                        window.paint_quad(fill(thumb, rgb(0xc4c4c4)).corner_radii(px(1.0)));
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.grab(slider, event.position);
                    cx.notify();
                }),
            )
    }

    /// One line of controls: name, slider, value.
    pub fn slider_row(
        &self,
        name: &'static str,
        slider: Slider,
        value: String,
        cx: &mut Context<Self>,
    ) -> Div {
        row()
            .h(px(26.0))
            .gap(px(10.0))
            .child(
                div()
                    .w(px(92.0))
                    .flex_none()
                    .child(self.label(name, name, cx)),
            )
            .child(self.slider(slider, cx))
            .child(
                row()
                    .justify_end()
                    .w(px(62.0))
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(rgb(VALUE))
                    .child(value),
            )
    }

    /// A bar for a level between 0 and 1, with a mark at the recent peak.
    pub fn meter(&self, level: f32, peak: f32, color: u32, height: f32) -> Div {
        div()
            .relative()
            .w_full()
            .h(px(height))
            .bg(rgb(0x101010))
            .child(
                div()
                    .h_full()
                    .w(relative(level.clamp(0.0, 1.0)))
                    .bg(rgb(color)),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(px(2.0))
                    .left(relative(peak.clamp(0.0, 0.995)))
                    .bg(rgb(0xffffff)),
            )
    }

    fn top_bar(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        row()
            .id("top bar")
            .items_stretch()
            .flex_none()
            .h(px(38.0))
            .pl(px(12.0))
            .pr(px(6.0))
            .gap(px(18.0))
            .child(row().child(bold("Perfect SDR")))
            .child(row().items_stretch().children(Screen::ALL.map(|screen| {
                let on = screen == self.screen;
                div()
                    .id(screen.label())
                    .flex()
                    .items_center()
                    .px(px(16.0))
                    .text_size(px(14.0))
                    .cursor_pointer()
                    .text_color(rgb(if on { 0xffffff } else { 0xb8b8b8 }))
                    .when(on, |d| d.bg(rgb(PANEL)).font_weight(BOLD))
                    .child(screen.label())
                    .on_click(Self::act(cx, move |s| s.show(screen)))
            })))
            .child(div().flex_1())
            .child(row().child(format!("{} UTC", clock())))
            .child(
                row().child(
                    flat("settings", "Settings")
                        .on_click(Self::act(cx, |s| s.open_settings("Station"))),
                ),
            )
    }

    // Radios

    pub fn panes(&self, cx: &mut Context<Self>) -> Div {
        let (radios, columns) = self.arrangement();
        let area = column().flex_1().min_w_0().min_h_0();
        if radios.is_empty() && !self.radios.is_empty() {
            let out = self.radios.iter().map(|r| Module::Radio(r.device));
            return self.away(out.filter(|m| self.is_out(*m)).collect(), cx);
        }
        if radios.is_empty() {
            return area.items_center().justify_center().bg(rgb(PANEL)).child(
                button("add", "Add a radio", false)
                    .on_click(Self::act(cx, |s| s.dialog = Some(Dialog::Radios))),
            );
        }
        // Notes the size, which is needed when the border beside it is dragged.
        let note = |column: bool, index: usize| {
            let places = self.places.clone();
            canvas(
                move |bounds, _, _| {
                    places
                        .borrow_mut()
                        .insert(Place::Pane(column, index), bounds);
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
        };
        let mut area = area;
        let heights = self.shares(Border::Rows, radios.len().div_ceil(columns));
        for (r, line) in radios.chunks(columns).enumerate() {
            let widths = self.shares(Border::Columns, line.len());
            let mut cells = row()
                .relative()
                .items_stretch()
                .flex_1()
                .flex_grow(heights[r])
                .min_h_0()
                .child(note(false, r));
            for (c, radio) in line.iter().enumerate() {
                if c > 0 {
                    // Rows have the same borders, but every element needs its own name.
                    cells = cells.child(
                        div()
                            .id(("line", r))
                            .flex()
                            .child(self.border(Border::Columns(c - 1), cx)),
                    );
                }
                let pane = self
                    .pane(radio, columns == 1, cx)
                    .relative()
                    .flex_grow(widths[c]);
                cells = cells.child(pane.child(note(true, c)));
            }
            if r > 0 {
                area = area.child(self.border(Border::Rows(r - 1), cx));
            }
            area = area.child(cells);
        }
        area
    }

    pub fn pane(&self, radio: &Radio, wide: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let device = radio.device;
        let current = self.receiver().is_some_and(|r| r.device == device);
        let own = self.inside.is_some();
        let bare = self.inside.is_some_and(|i| i.bare);
        let receive = own || self.screen == Screen::Receive;
        let maximized = receive && self.maximized == Some(device);
        // The small one below the satellite map has no room for the bars.
        let small = !own && self.screen == Screen::Satellites;
        // Narrow panes only name what must be known: that the signals are made up.
        let info = if wide {
            radio.info()
        } else if radio.is_sample() {
            "Sample".into()
        } else {
            String::new()
        };
        let head = row()
            .flex_none()
            .h(px(26.0))
            .pl(px(8.0))
            .pr(px(2.0))
            .bg(rgb(if current { ROW } else { HEAD }))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(
                row()
                    .id("name")
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .child(square(radio.color, 10.0))
                    .child(bold(radio.name()))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(0xb8b8b8))
                            .child(info),
                    )
                    .on_click(Self::act(cx, move |s| {
                        if s.receiver().is_none_or(|r| r.device != device)
                            && let Some(index) = s.receivers.iter().position(|r| r.device == device)
                        {
                            s.select(index);
                        }
                    })),
            )
            .children(self.info("Spectrum window", cx))
            .child(flat("wider", "\u{2212}").on_click(Self::act(cx, move |s| s.zoom(device, 1))))
            .child(
                row()
                    .justify_center()
                    .min_w(px(58.0))
                    .child(khz(radio.span)),
            )
            .child(flat("narrower", "+").on_click(Self::act(cx, move |s| s.zoom(device, -1))))
            .child(
                flat("run", if radio.running { "Stop" } else { "Start" })
                    .on_click(Self::act(cx, move |s| {
                        s.set_running(device, !s.radio(device).is_some_and(|r| r.running))
                    })),
            )
            .when(!own, |d| {
                d.child(
                    flat("size", if maximized { "Restore" } else { "Maximize" }).on_click(
                        Self::act(cx, move |s| {
                            s.show(Screen::Receive);
                            s.maximized = (!maximized).then_some(device);
                        }),
                    ),
                )
                .children(self.out_button(Module::Radio(device), cx))
                .child(close("disconnect").on_click(Self::act(cx, move |s| s.disconnect(device))))
            });

        let look = Look {
            center: radio.center,
            span: radio.span,
            color: radio.color,
            palette: self.config.palette,
            floor: self.value(Slider::Floor),
            contrast: self.value(Slider::Contrast),
            peak_hold: self.config.peak_hold,
            transmitting: self.transmitting && current,
            marks: self.marks(device),
            names: match self.config.names && radio.is_sample() {
                true => sample::names()
                    .into_iter()
                    .map(|(hz, name)| (hz, name.into()))
                    .collect(),
                false => Vec::new(),
            },
            unit: if radio.is_sample() { "dBm" } else { "dB" },
            band_plan: self.is_on("Band plan") && !small,
            level_scale: self.is_on("Level scale") && !small,
            range: match self.option("Level range") {
                "60 dB" => 60.0,
                "120 dB" => 120.0,
                _ => 90.0,
            },
            part: self.part(),
            style: match self.option("Style") {
                "Filled" => Style::Filled,
                "Colored" => Style::Colored,
                _ => Style::Line,
            },
            persistence: self.is_on("Persistence"),
            relief: self.is_on("3D view"),
            follow: match self.option("Smoothing") {
                "Off" => (1.0, 1.0),
                "Low" => (0.7, 0.5),
                "High" => (0.2, 0.08),
                _ => (0.5, 0.28),
            },
        };
        let pointer = radio.scope.borrow().pointer;
        let cursor = match pointer {
            Some(p) if radio.scope.borrow().on_level_scale(p) => CursorStyle::ResizeUpDown,
            Some(p) if radio.scope.borrow().on_axis(p) => CursorStyle::ResizeUpDown,
            Some(p) if self.on_edge(device, p) => CursorStyle::ResizeLeftRight,
            _ => CursorStyle::Crosshair,
        };
        let scope = radio.scope.clone();
        let hovered = radio.scope.clone();
        let spectrum = div()
            .id("spectrum")
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .cursor(cursor)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        scope.borrow_mut().paint(bounds, &look, window, cx)
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.press(device, event.position, event.click_count);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_menu(device, event.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if let Some(radio) = this.radio(device) {
                    radio.scope.borrow_mut().pointer = Some(event.position);
                    cx.notify();
                }
            }))
            .on_hover(move |inside, window, _| {
                if !inside {
                    hovered.borrow_mut().pointer = None;
                    window.refresh();
                }
            })
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                let steps = this.scroll_steps(&event.delta);
                if steps != 0.0 && this.receiver().is_some_and(|r| r.device == device) {
                    this.nudge(steps);
                    cx.notify();
                }
            }));
        div()
            .id(("radio", device))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(PANEL))
            .when(!bare, |d| d.child(head))
            .child(spectrum)
            .when(receive && !bare && self.is_on("Navigator"), |d| {
                d.child(self.navigator(radio, cx))
            })
    }

    /// A wider part of the band; the bright part is what the spectrum above shows.
    fn navigator(&self, radio: &Radio, cx: &mut Context<Self>) -> Stateful<Div> {
        let (device, center, span, color) = (radio.device, radio.center, radio.span, radio.color);
        let whole = span * AROUND;
        if (radio.around.get() - center).abs() > whole * 0.44 {
            radio.around.set(center);
        }
        let around = radio.around.get();
        let place = move |hz: f64| ((hz - around) / whole + 0.5) as f32;
        let step = [50e3, 100e3, 200e3, 500e3, 1e6, 2e6, 5e6]
            .into_iter()
            .find(|s| whole / s < 12.0)
            .unwrap_or(10e6);
        let decimals = usize::from(step < 1e6);
        let first = ((around - whole / 2.0) / step).ceil() as i64;
        let names = (first..first + 13)
            .map(|n| n as f64 * step)
            .filter(|hz| (0.025..0.975).contains(&place(*hz)))
            .map(|hz| {
                let bright = (hz - center).abs() < span / 2.0;
                div()
                    .absolute()
                    .left(relative(place(hz)))
                    .ml(px(-30.0))
                    .w(px(60.0))
                    .flex()
                    .justify_center()
                    .text_color(rgb(if bright { 0xffffff } else { DIM }))
                    .child(format!("{:.decimals$}", hz / 1e6))
            });
        let places = self.places.clone();
        div()
            .id("navigator")
            .relative()
            .flex_none()
            .h(px(24.0))
            .overflow_hidden()
            .bg(rgb(0x161616))
            .border_t_1()
            .border_color(rgb(0x000000))
            .text_size(px(12.0))
            .line_height(px(22.0))
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Navigator(device), bounds);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(relative(place(center - span / 2.0)))
                    .w(relative((1.0 / AROUND) as f32))
                    .bg(rgb(0x4a4a4a))
                    .border_l_1()
                    .border_r_1()
                    .border_color(rgb(0xd2d2d2))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w_full()
                            .h(px(3.0))
                            .bg(rgb(color)),
                    ),
            )
            .children(names)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.grab_navigator(device, event.position);
                    cx.notify();
                }),
            )
    }

    // Table of receivers

    pub fn table(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        // Number, radio, frequency, mode, width, level, volume, output, buttons.
        let line = |cells: [AnyElement; 9]| {
            let [
                number,
                radio,
                frequency,
                mode,
                width,
                level,
                volume,
                output,
                buttons,
            ] = cells;
            row()
                .w_full()
                .whitespace_nowrap()
                .child(div().w(px(42.0)).pl(px(8.0)).flex_none().child(number))
                .child(
                    div()
                        .w(px(139.0))
                        .min_w(px(60.0))
                        .overflow_hidden()
                        .child(radio),
                )
                .child(div().w(px(124.0)).min_w(px(72.0)).child(frequency))
                .child(div().w(px(69.0)).min_w(px(40.0)).child(mode))
                .child(div().w(px(84.0)).min_w(px(60.0)).child(width))
                .child(div().w(relative(0.21)).flex_none().child(level))
                .child(
                    row()
                        .w(relative(0.15))
                        .flex_none()
                        .pl(px(12.0))
                        .child(volume),
                )
                .child(div().flex_1().min_w(px(108.0)).pl(px(12.0)).child(output))
                .child(
                    row()
                        .w(px(84.0))
                        .flex_none()
                        .justify_end()
                        .pr(px(4.0))
                        .child(buttons),
                )
        };
        let head = line([
            "RX".into_any_element(),
            self.label("Radio", "Receivers table", cx)
                .into_any_element(),
            "Frequency".into_any_element(),
            "Mode".into_any_element(),
            "Width".into_any_element(),
            "Level".into_any_element(),
            "Volume".into_any_element(),
            self.label("Out", "Out", cx).into_any_element(),
            row()
                .gap(px(4.0))
                .children(self.info("Mute", cx))
                .children(self.out_button(Module::Receivers, cx))
                .into_any_element(),
        ]);
        let rows: Vec<_> = self
            .receivers
            .iter()
            .enumerate()
            .filter_map(|(i, rx)| Some((i, rx, self.radio(rx.device)?)))
            .map(|(i, rx, radio)| {
                let number = row()
                    .justify_center()
                    .size(px(18.0))
                    .bg(rgb(radio.color))
                    .text_color(rgb(0x000000))
                    .child(bold((i + 1).to_string()));
                let small = |id: &'static str, label: &'static str, on: bool| {
                    button(id, label, on)
                        .h(px(20.0))
                        .min_w(px(24.0))
                        .px(px(6.0))
                        .text_size(px(12.0))
                };
                let mute = small("mute", if rx.muted { "Muted" } else { "Mute" }, rx.muted)
                    .w(px(48.0))
                    .on_click(Self::act(cx, move |s| {
                        s.receivers[i].muted = !s.receivers[i].muted;
                        s.sync();
                    }));
                let output = row()
                    .gap(px(2.0))
                    .children([(1, "L"), (0, "Both"), (2, "R")].map(|(ear, label)| {
                        small(label, label, rx.output == ear)
                            .on_click(Self::act(cx, move |s| s.set_output(i, ear)))
                    }));
                let end = row()
                    .gap(px(4.0))
                    .child(mute)
                    .child(close("close").on_click(Self::act(cx, move |s| s.close_receiver(i))));
                line([
                    number.into_any_element(),
                    div().truncate().child(radio.name()).into_any_element(),
                    div()
                        .font_weight(MEDIUM)
                        .child(mhz(rx.frequency))
                        .into_any_element(),
                    rx.mode.label().into_any_element(),
                    format!("{} kHz", rx.width).into_any_element(),
                    self.meter(self.fraction(self.level(rx)), rx.peak, radio.color, 9.0)
                        .into_any_element(),
                    self.slider(Slider::RowVolume(i), cx).into_any_element(),
                    output.into_any_element(),
                    end.into_any_element(),
                ])
                .id(("receiver", i))
                .flex_none()
                .h(px(28.0))
                .border_t_1()
                .border_color(rgb(LINE))
                .cursor_pointer()
                .when(i == self.selected, |d| d.bg(rgb(ROW)))
                .on_click(Self::act(cx, move |s| s.select(i)))
            })
            .collect();
        div()
            .id("receivers")
            .flex()
            .flex_col()
            .flex_none()
            .h(px(self.extent(Part::Receivers)))
            .bg(rgb(PANEL))
            .overflow_y_scroll()
            .child(head.flex_none().h(px(25.0)).text_color(rgb(DIM)))
            .children(rows)
    }

    fn status_bar(&self) -> Div {
        let state = if self.transmitting {
            "Transmit preview, nothing is sent"
        } else if self.any_running() {
            "Receiving"
        } else {
            "Stopped"
        };
        let radios = self.radios.iter().map(|r| {
            row()
                .gap(px(6.0))
                .child(square(r.color, 8.0))
                .child(r.info())
        });
        row()
            .flex_none()
            .h(px(24.0))
            .gap(px(24.0))
            .px(px(12.0))
            .bg(rgb(PANEL))
            .text_size(px(12.0))
            .text_color(rgb(DIM))
            .whitespace_nowrap()
            .child(div().text_color(rgb(TEXT)).child(state))
            .children(radios)
            .children(self.audio_error.clone())
            .children(
                self.notice
                    .as_ref()
                    .map(|n| div().text_color(rgb(TEXT)).child(n.0.clone())),
            )
            .child(div().flex_1())
            .child(format!(
                "{} of 4 radios, {} of 8 receivers",
                self.radios.len(),
                self.receivers.len()
            ))
    }
}
