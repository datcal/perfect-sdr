// SPDX-License-Identifier: MPL-2.0

//! The tabs and buttons below the top bar. Every screen has its own.

use gpui::{
    AnyElement, Context, Div, SharedString, Stateful, canvas, div, point, prelude::*, px, rgb,
};

use crate::orbit::SATELLITES;
use crate::panels::CHOICES;
use crate::passes;
use crate::propagation::PAGES;
use crate::qo100;
use crate::records::FileWish;
use crate::search::Kind;
use crate::station::*;
use crate::theme::*;
use perfect_sdr_propagation::reports::BANDS;

pub fn tabs(screen: Screen) -> &'static [&'static str] {
    match screen {
        Screen::Receive => &[
            "Home",
            "View",
            "Layout",
            "Receivers",
            "Recording",
            "Bands",
            "Memories",
            "Transceiver",
            "Windows",
        ],
        Screen::Satellites => &["Home", "Passes", "Recording", "Data files", "Windows"],
        Screen::Propagation => &["Home", "Web pages", "Windows"],
        Screen::Logbook => &["Home", "QSL cards", "Import and sync", "Windows"],
        Screen::Scan | Screen::Sstv | Screen::Transmit => &["Home", "Windows"],
    }
}

/// Tabs that arrange several parts or windows, which a phone does not have.
pub fn for_windows(tab: &str) -> bool {
    matches!(tab, "Windows" | "Layout")
}

/// Which explanation belongs to the open tab.
fn explanation(screen: Screen, tab: &str) -> &'static str {
    match (tab, screen) {
        ("Windows", _) => "Windows tab",
        ("View", _) => "View tab",
        ("Layout", _) => "Layout tab",
        ("Receivers", _) => "Receivers tab",
        ("Recording", _) => "Recording tab",
        ("Bands", _) => "Bands tab",
        ("Memories", _) => "Memories tab",
        ("Transceiver", _) => "Transceiver tab",
        ("Passes", _) => "Passes tab",
        ("Data files", _) => "Data files tab",
        ("QSL cards", _) => "QSL cards tab",
        ("Import and sync", _) => "Import and sync tab",
        (_, Screen::Receive) => "Receive tab",
        ("Web pages", _) => "Web pages tab",
        (_, Screen::Propagation) => "Propagation tab",
        (_, Screen::Satellites) => "Satellites tab",
        (_, Screen::Scan) => "Scan tab",
        (_, Screen::Sstv) => "SSTV tab",
        (_, Screen::Logbook) => "Logbook tab",
        (_, Screen::Transmit) => "Transmit tab",
    }
}

pub const AMATEUR: [(&str, f64, Mode); 9] = [
    ("80 m", 3.7, Mode::Lsb),
    ("40 m", 7.1, Mode::Lsb),
    ("20 m", 14.2, Mode::Usb),
    ("15 m", 21.3, Mode::Usb),
    ("10 m", 28.5, Mode::Usb),
    ("6 m", 50.15, Mode::Usb),
    ("2 m", 145.5, Mode::Nfm),
    ("70 cm", 433.5, Mode::Nfm),
    ("23 cm", 1296.2, Mode::Usb),
];

pub const SERVICES: [(&str, f64, Mode); 7] = [
    ("FM", 100.0, Mode::Wfm),
    ("Air", 121.5, Mode::Am),
    ("Marine", 156.8, Mode::Nfm),
    ("Weather", 137.9, Mode::Nfm),
    ("ISS", 145.8, Mode::Nfm),
    ("ISM", 433.92, Mode::Nfm),
    ("Time", 10.0, Mode::Am),
];

/// Where SSTV is usual: shortwave in Europe and America, 2 m, and the space station when it sends pictures.
pub const PICTURES: [(&str, f64, Mode); 7] = [
    ("80 m", 3.73, Mode::Lsb),
    ("40 m", 7.165, Mode::Lsb),
    ("20 m", 14.23, Mode::Usb),
    ("15 m", 21.34, Mode::Usb),
    ("10 m", 28.68, Mode::Usb),
    ("2 m", 144.5, Mode::Nfm),
    ("ISS", 145.8, Mode::Nfm),
];

/// Name, icon, explanation, and what it does or switches.
pub enum Action {
    Do(fn(&mut Station)),
    Switch(&'static str),
    List(&'static str),
}
use Action::*;

pub type Entry = (&'static str, &'static str, &'static str, Action);

const RADIOS: Entry = (
    "Radios",
    "radio",
    "Radios",
    Do(|s| s.dialog = Some(Dialog::Radios)),
);
const AUDIO: Entry = ("Audio", "rec", "Audio", Switch("Record audio"));
const SPECTRUM: Entry = (
    "Spectrum",
    "rec",
    "Record spectrum",
    Switch("Record spectrum"),
);
const BROWSE: Entry = (
    "Browse",
    "folder",
    "Browse",
    Do(|s| s.open_recordings = true),
);
const BACK: Entry = (
    "Back 10 s",
    "back",
    "Rewind 10 s",
    Do(|s| {
        if s.has_receiver() {
            s.jump_back()
        }
    }),
);
const AHEAD: Entry = (
    "Ahead 10 s",
    "fwd",
    "Ahead 10 s",
    Do(|s| {
        if s.has_receiver() {
            s.jump_ahead()
        }
    }),
);
const LIVE: Entry = (
    "Live",
    "play",
    "Live",
    Do(|s| {
        if s.has_receiver() {
            s.go_live()
        }
    }),
);
const NEW: Entry = ("New RX", "plus", "New RX", Do(Station::new_receiver));

impl Station {
    /// Adds a receiver like the selected one, this far beside it.
    pub fn copy_receiver(&mut self, distance: f64) {
        let Some((device, hz, mode)) = self.receiver().map(|r| (r.device, r.frequency, r.mode))
        else {
            return;
        };
        let before = self.receivers.len();
        self.add_receiver(device, hz + distance);
        if distance == 0.0 && self.receivers.len() > before {
            self.set_mode(mode);
        }
    }

    pub fn mute_all(&mut self, muted: impl Fn(usize, usize) -> bool) {
        let selected = self.selected();
        self.receivers
            .iter_mut()
            .enumerate()
            .for_each(|(i, rx)| rx.set_muted(muted(i, selected)));
        self.sync();
    }

    pub fn arrange(&mut self, layout: Layout) {
        self.layout = layout;
        self.maximized = None;
    }

    /// One of the ready-made arrangements: controls, table, memories, radios.
    pub fn ready_made(&mut self, controls: bool, table: bool, memories: bool, layout: Layout) {
        for (name, on) in [
            ("Controls", controls),
            ("Receivers", table),
            ("Memories", memories),
        ] {
            if self.is_on(name) != on {
                self.toggle(name);
            }
        }
        self.arrange(layout);
    }

    fn my_layouts(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let names: Vec<String> = self.config.layouts.keys().cloned().collect();
        let used = names.into_iter().map(|name| {
            let top = icon("mine", 21.0, hue().text).into_any_element();
            self.large(format!("layout {name}"), top, name.clone(), false)
                .on_click(self.does(cx, name.clone(), "", Kind::Do, move |s| {
                    let result = s.use_layout(&name);
                    s.tell(result);
                }))
                .into_any_element()
        });
        let mut buttons: Vec<_> = used.collect();
        let save: Entry = ("Save layout", "save", "Save layout", Do(Self::show_layouts));
        buttons.push(self.picture(save, cx).into_any_element());
        let buttons = row().items_stretch().gap(px(2.0)).children(buttons);
        self.group("My layouts", buttons, cx)
    }

    /// Names of elements must be unique inside the closest parent with an id, or they take each other's clicks.
    pub fn group(&self, name: &'static str, content: Div, cx: &mut Context<Self>) -> Stateful<Div> {
        self.found_group(name);
        if phone() {
            return column()
                .id(SharedString::from(format!("group {name}")))
                .flex_none()
                .gap(px(6.0))
                .px(px(12.0))
                .pt(px(8.0))
                .pb(px(12.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(self.label(name, name, cx).text_color(rgb(hue().text_dim)))
                .child(content.flex_wrap());
        }
        column()
            .id(SharedString::from(format!("group {name}")))
            .flex_none()
            .justify_between()
            .pt(px(6.0))
            .pb(px(4.0))
            .px(px(8.0))
            .border_r_1()
            .border_color(rgb(hue().line))
            .child(content.h(px(58.0)))
            .child(
                self.label(name, name, cx)
                    .justify_center()
                    .h(px(16.0))
                    .text_size(px(small()))
                    .text_color(rgb(hue().text_dim)),
            )
    }

    /// A large button with a picture or a short text above its name.
    pub fn large(
        &self,
        id: impl Into<SharedString>,
        top: AnyElement,
        name: impl Into<SharedString>,
        on: bool,
    ) -> Stateful<Div> {
        div()
            .id(id.into())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .min_w(px(either(78.0, 66.0)))
            .h(px(58.0))
            .px(px(5.0))
            .rounded(px(theme().radius))
            .whitespace_nowrap()
            .cursor_pointer()
            .relative()
            .children(lamp(on))
            .when(on, |d| d.bg(rgb(hue().button_lit)))
            .when(!on, |d| d.hover(|d| d.bg(rgb(hue().button))))
            .child(top)
            .child(name.into())
    }

    fn picture(&self, (name, picture, help, action): Entry, cx: &mut Context<Self>) -> Div {
        self.lit((name, picture, help, action), false, cx)
    }

    fn lit(&self, (name, picture, help, action): Entry, lit: bool, cx: &mut Context<Self>) -> Div {
        let on = lit || matches!(action, Switch(key) if self.is_on(key));
        let top = icon(picture, 21.0, hue().text).into_any_element();
        let label = if matches!(action, List(_)) {
            format!("{name} \u{25be}")
        } else {
            name.to_string()
        };
        let button = self.large(help, top, label, on);
        let button = match action {
            Do(run) => button.on_click(self.does(cx, name, help, Kind::Do, run)),
            Switch(key) => {
                button
                    .on_click(self.does(cx, name, help, Kind::Switch(key), move |s| s.toggle(key)))
            }
            List(key) => {
                self.found_list(key, name, help);
                let places = self.places.clone();
                let place = canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(Place::Opener(key), bounds);
                    },
                    |_, (), _, _| {},
                );
                button
                    .relative()
                    .child(place.absolute().top_0().left_0().size_full())
                    .on_click(Self::act(cx, move |s| {
                        let place = s.places.borrow().get(&Place::Opener(key)).copied();
                        s.popup = place.map(|p| Popup {
                            name: key,
                            position: point(p.left(), p.bottom() + px(2.0)),
                        });
                    }))
            }
        };
        div()
            .relative()
            .child(button)
            .children(self.info(help, cx).map(|i| i.absolute().top_0().right_0()))
    }

    /// Listens to the past of the radio.
    fn rewind_group(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let buttons = [(BACK, false), (AHEAD, false), (LIVE, self.is_live())];
        let buttons = buttons.map(|(entry, lit)| self.lit(entry, lit, cx));
        self.group(
            "Rewind",
            row().items_stretch().gap(px(2.0)).children(buttons),
            cx,
        )
    }

    pub fn pictures(
        &self,
        name: &'static str,
        entries: Vec<Entry>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let buttons: Vec<_> = entries.into_iter().map(|e| self.picture(e, cx)).collect();
        self.group(
            name,
            row().items_stretch().gap(px(2.0)).children(buttons),
            cx,
        )
    }

    fn signal_group(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let measure: Entry = (
            "Measure",
            "ruler",
            "Measure",
            Do(|s| {
                if s.has_receiver() {
                    s.toggle_measuring()
                }
            }),
        );
        let identify: Entry = (
            "Identify",
            "what",
            "Identify",
            Do(|s| {
                if s.has_receiver() {
                    s.identify()
                }
            }),
        );
        let buttons = [
            self.lit(measure, self.measuring.on, cx),
            self.picture(identify, cx),
        ];
        let buttons = row().items_stretch().gap(px(2.0)).children(buttons);
        self.group("Inspect", buttons, cx)
    }

    /// Small buttons in two rows, filled column by column.
    fn small(
        &self,
        name: &'static str,
        buttons: Vec<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if phone() {
            return self.group(name, row().gap(px(4.0)).children(buttons), cx);
        }
        let mut columns = Vec::new();
        let mut buttons = buttons.into_iter().peekable();
        while buttons.peek().is_some() {
            columns.push(column().gap(px(4.0)).children(buttons.by_ref().take(2)));
        }
        self.group(name, row().items_start().gap(px(4.0)).children(columns), cx)
    }

    pub fn choices(
        &self,
        name: &'static str,
        key: &'static str,
        options: &[&'static str],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let chosen = self.option(key);
        let buttons = options
            .iter()
            .map(|&o| {
                let (label, kind) = (format!("{key}: {o}"), Kind::Option(key, o));
                button(o, o, chosen == o)
                    .on_click(self.does(cx, label, key, kind, move |s| s.set_option(key, o)))
            })
            .collect();
        self.small(name, buttons, cx)
    }

    fn modes(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mode = self.receiver().map(|r| r.mode).or(self.test_mode());
        let buttons = Mode::ALL.map(|m| {
            button(m.label(), m.label(), mode == Some(m)).on_click(self.does(
                cx,
                format!("Mode: {}", m.label()),
                "Mode",
                Kind::Do,
                move |s| s.set_mode(m),
            ))
        });
        self.small("Mode", buttons.into(), cx)
    }

    fn steps(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let buttons = [0.1, 1.0, 2.5, 5.0, 12.5, 25.0].map(|khz: f64| {
            let name = SharedString::from(khz.to_string());
            button(name.clone(), name, self.step == khz * 1e3).on_click(self.does(
                cx,
                format!("Step: {khz} kHz"),
                "Step, kHz",
                Kind::Do,
                move |s| s.step = khz * 1e3,
            ))
        });
        self.small("Step, kHz", buttons.into(), cx)
    }

    /// A button that tunes: the frequency in large letters above a name.
    fn station_button(
        &self,
        id: String,
        hz: f64,
        name: &str,
        mode: Mode,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self
            .receiver()
            .is_some_and(|r| (r.frequency - hz).abs() < 500.0);
        let top = bold(format!("{}", hz / 1e6))
            .text_size(px(15.0))
            .line_height(px(21.0))
            .into_any_element();
        self.large(id, top, name.to_string(), on)
            .on_click(self.does(
                cx,
                format!("{name}, {} MHz", hz / 1e6),
                "",
                Kind::Do,
                move |s| {
                    if s.has_radio() {
                        s.jump_with(hz, mode)
                    }
                },
            ))
    }

    /// The same buttons as beside the picture.
    fn choices_of(&self, name: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = self.choice(name);
        let labels = CHOICES
            .iter()
            .find(|c| c.0 == name)
            .map_or(&[][..], |c| c.1);
        let buttons = labels.iter().enumerate().map(|(i, &label)| {
            let full = format!("{name}: {label}");
            button(label, label, i == chosen).on_click(self.does(
                cx,
                full,
                name,
                Kind::Choice(name, i),
                move |s| s.set_choice(name, i),
            ))
        });
        self.small(name, buttons.collect(), cx)
    }

    fn bands(
        &self,
        name: &'static str,
        bands: &[(&'static str, f64, Mode)],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let buttons: Vec<_> = bands
            .iter()
            .map(|b| self.station_button(b.0.into(), (b.1 * 1e6f64).round(), b.0, b.2, cx))
            .collect();
        self.group(
            name,
            row().items_stretch().gap(px(2.0)).children(buttons),
            cx,
        )
    }

    /// Five of the memories, in the order of the list; the first free place stores the current frequency.
    fn slot_group(
        &self,
        name: &'static str,
        first: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut buttons: Vec<AnyElement> = Vec::new();
        for i in first..first + 5 {
            match self.memories.get(i) {
                Some(m) => buttons.push(
                    self.station_button(format!("slot {i}"), m.frequency, &m.name, m.mode, cx)
                        .into_any_element(),
                ),
                None => {
                    let save = self.large(
                        "save here",
                        icon("save", 21.0, hue().text).into_any_element(),
                        "Save here",
                        false,
                    );
                    buttons.push(
                        save.on_click(Self::act(cx, Self::save_memory))
                            .into_any_element(),
                    );
                    break;
                }
            }
        }
        self.group(
            name,
            row().items_stretch().gap(px(2.0)).children(buttons),
            cx,
        )
    }

    pub fn ribbon_tabs(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (screen, open) = (self.screen, self.tab());
        let buttons: Vec<_> = tabs(screen)
            .iter()
            .map(|&tab| {
                let on = tab == open;
                div()
                    .id(tab)
                    .flex()
                    .items_center()
                    .h_full()
                    .px(px(13.0))
                    .pt(px(3.0))
                    .border_b_2()
                    .border_color(rgb(if on { hue().accent } else { hue().panel }))
                    .text_color(rgb(if on {
                        hue().text_strong
                    } else {
                        hue().text_dim
                    }))
                    .cursor_pointer()
                    .child(tab)
                    .on_click(Self::act(cx, move |s| {
                        s.tabs.insert(screen, tab);
                    }))
            })
            .collect();
        row()
            .id("ribbon tabs")
            .flex_none()
            .h(px(28.0))
            .pl(px(4.0))
            .bg(rgb(hue().panel))
            .children(buttons)
            .children(self.info(explanation(screen, open), cx))
            .child(div().flex_1())
            .child(self.receiver_choice(cx))
    }

    /// Which receiver, and so which radio, everything on the screen belongs to. It is at the same place on every screen and
    /// in the windows of the parts, so that nothing takes a radio that nobody chose.
    pub fn receiver_choice(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        // All buttons have to fit, on the main window beside the tabs, so they say less if there are many. The colors tell
        // the radios apart.
        let taken = if self.inside.is_some() { 100.0 } else { 730.0 };
        let room = (self.window.0 - taken) / self.receivers.len().max(1) as f32;
        let buttons: Vec<_> = self
            .receivers
            .iter()
            .enumerate()
            .map(|(i, rx)| {
                let radio = self.radio(rx.device);
                // Of several receivers on one radio only one is heard, which may be that of another screen.
                let others = self.receivers.iter().filter(|r| r.device == rx.device);
                let plays = others.count() > 1 && self.is_audible(rx);
                let speaker = match i == self.selected() {
                    true => hue().selected_text,
                    false => hue().text,
                };
                let mut text = (i + 1).to_string();
                if room > 100.0 || i == self.selected() {
                    text += &format!("  {:.3}", (rx.frequency + self.shown_offset(rx)) / 1e6);
                }
                if room > 142.0 {
                    text += &format!(" {}", rx.mode.label());
                }
                if let Some(radio) = radio.filter(|_| room > 270.0 && self.radios.len() > 1) {
                    text += &format!("  {}", radio.name());
                }
                button(("use receiver", i), text, i == self.selected())
                    .flex_none()
                    .h(px(tap(22.0)))
                    .gap(px(6.0))
                    .children(radio.map(|r| square(r.color(), 9.0)))
                    .children(plays.then(|| icon("sound", 13.0, speaker)))
                    .on_click(Self::act(cx, move |s| {
                        if i < s.receivers.len() {
                            s.select(i);
                        }
                    }))
            })
            .collect();
        let label = if self.receivers.is_empty() {
            "No receiver"
        } else {
            "Receiver"
        };
        row()
            .id("receiver choice")
            .min_w_0()
            .h_full()
            .gap(px(4.0))
            .px(px(10.0))
            .overflow_x_scroll()
            .whitespace_nowrap()
            .child(self.label(label, "Choose receiver", cx).flex_none())
            .children(buttons)
    }

    /// The groups of the open tab.
    pub fn ribbon_groups(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        match self.screen {
            _ if self.tab() == "Windows" => self.windows_ribbon(cx),
            Screen::Receive => self.receive_ribbon(cx),
            Screen::Satellites => self.satellite_ribbon(cx),
            Screen::Propagation => self.propagation_ribbon(cx),
            Screen::Scan => self.scan_ribbon(cx),
            Screen::Logbook => self.logbook_ribbon(cx),
            Screen::Sstv => vec![
                self.pictures("Receiver", vec![RADIOS], cx),
                self.modes(cx),
                self.pictures("Record", vec![AUDIO], cx),
                self.choices_of("Picture mode", cx),
                self.bands("Where pictures are sent, MHz", &PICTURES, cx),
                self.pictures(
                    "Pictures",
                    vec![
                        (
                            "Save picture",
                            "save",
                            "SSTV picture",
                            Do(Self::save_this_picture),
                        ),
                        BROWSE,
                    ],
                    cx,
                ),
            ],
            Screen::Transmit => vec![
                self.pictures("Receiver", vec![RADIOS], cx),
                self.group(
                    "Test",
                    row().items_stretch().gap(px(2.0)).children([
                        self.lit(
                            ("Speak", "tx", "Speak a test", Do(Self::toggle_speaking)),
                            self.is_speaking(),
                            cx,
                        ),
                        self.lit(
                            ("Morse", "key", "Morse text", Do(Self::send_morse)),
                            false,
                            cx,
                        ),
                        self.lit(
                            ("Listen", "play", "Last test", Do(Self::hear_test)),
                            false,
                            cx,
                        ),
                    ]),
                    cx,
                ),
                self.choices(
                    "Morse speed",
                    "Morse speed",
                    &["12 wpm", "20 wpm", "16 wpm", "25 wpm"],
                    cx,
                ),
                self.pictures(
                    "Set up",
                    vec![(
                        "Microphone",
                        "dsp",
                        "Microphone",
                        Do(|s| s.open_settings("Transmit")),
                    )],
                    cx,
                ),
                self.modes(cx),
                self.steps(cx),
            ],
        }
    }

    pub fn ribbon(&self, cx: &mut Context<Self>) -> Div {
        let groups = self.ribbon_groups(cx);
        // Wider than the window with many receivers.
        let ribbon = row()
            .id("ribbon")
            .items_stretch()
            .flex_none()
            .h(px(86.0))
            .overflow_x_scroll()
            .relative()
            .bg(rgb(hue().panel))
            .children(grain())
            .border_b_1()
            .border_color(rgb(hue().edge))
            .children(groups);
        self.with_arrows(ribbon, cx)
    }

    fn receive_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        match self.tab() {
            "View" => vec![
                self.pictures(
                    "Show",
                    vec![
                        ("Controls", "dsp", "Controls", Switch("Controls")),
                        ("Receivers", "rx", "Receivers", Switch("Receivers")),
                        ("Memories", "mem", "Memories", Switch("Memories")),
                    ],
                    cx,
                ),
                self.pictures(
                    "Spectrum",
                    vec![
                        ("Band plan", "plan", "Band plan", Switch("Band plan")),
                        ("Peak hold", "spec", "Peak hold", Switch("Peak hold")),
                        (
                            "Signal names",
                            "tag",
                            "Signal names",
                            Switch("Signal names"),
                        ),
                        ("Persistence", "loop", "Persistence", Switch("Persistence")),
                        ("Smoothing", "smooth", "Smoothing", List("Smoothing")),
                        ("Level range", "range", "Level range", List("Level range")),
                    ],
                    cx,
                ),
                self.pictures(
                    "Waterfall",
                    vec![
                        ("3D", "stack", "3D view", Switch("3D view")),
                        ("Colors", "color", "Colors", List("Colors")),
                        ("Speed", "speed", "Speed", List("Speed")),
                        ("Resolution", "zoom", "Resolution", List("Resolution")),
                        ("Window", "win", "Window", List("Window")),
                    ],
                    cx,
                ),
                self.pictures(
                    "Look",
                    vec![
                        ("Theme", "theme", "Theme", List("Theme")),
                        (
                            "Signal display",
                            "spec",
                            "Signal display",
                            List("Signal display"),
                        ),
                    ],
                    cx,
                ),
                self.pictures(
                    "Edges",
                    vec![
                        ("Level scale", "scale", "Level scale", Switch("Level scale")),
                        ("Navigator", "nav", "Navigator", Switch("Navigator")),
                    ],
                    cx,
                ),
            ],
            "Layout" => {
                let all: [(Entry, Layout); 4] = [
                    (
                        (
                            "Stacked",
                            "stack",
                            "Stacked",
                            Do(|s| s.arrange(Layout::Stacked)),
                        ),
                        Layout::Stacked,
                    ),
                    (
                        (
                            "Side by side",
                            "side",
                            "Side by side",
                            Do(|s| s.arrange(Layout::SideBySide)),
                        ),
                        Layout::SideBySide,
                    ),
                    (
                        ("One", "one", "One", Do(|s| s.arrange(Layout::One))),
                        Layout::One,
                    ),
                    (
                        ("Grid", "grid", "Grid", Do(|s| s.arrange(Layout::Grid))),
                        Layout::Grid,
                    ),
                ];
                let buttons = all.map(|(entry, layout)| {
                    self.lit(entry, self.layout == layout && self.maximized.is_none(), cx)
                });
                vec![
                    self.group(
                        "Arrange",
                        row().items_stretch().gap(px(2.0)).children(buttons),
                        cx,
                    ),
                    self.pictures(
                        "Ready-made",
                        vec![
                            (
                                "Standard",
                                "rx",
                                "Standard",
                                Do(|s| s.ready_made(true, true, false, Layout::Stacked)),
                            ),
                            (
                                "Spectrum only",
                                "spec",
                                "Spectrum only",
                                Do(|s| s.ready_made(false, false, false, Layout::Stacked)),
                            ),
                            (
                                "With memories",
                                "mem",
                                "With memories",
                                Do(|s| s.ready_made(true, false, true, Layout::Stacked)),
                            ),
                            (
                                "Compare",
                                "side",
                                "Compare",
                                Do(|s| s.ready_made(false, true, false, Layout::SideBySide)),
                            ),
                        ],
                        cx,
                    ),
                    self.my_layouts(cx),
                ]
            }
            "Receivers" => {
                let receivers: Vec<_> = self
                    .receivers
                    .iter()
                    .enumerate()
                    .map(|(i, rx)| {
                        let top = bold(format!("{:.3}", rx.frequency / 1e6))
                            .text_size(px(15.0))
                            .line_height(px(21.0))
                            .into_any_element();
                        self.large(
                            format!("receiver {i}"),
                            top,
                            format!("{}, {}", i + 1, rx.mode.label()),
                            i == self.selected(),
                        )
                        .on_click(self.does(
                            cx,
                            format!("Select receiver {}", i + 1),
                            "",
                            Kind::Do,
                            move |s| s.select(i),
                        ))
                    })
                    .collect();
                vec![
                    self.pictures(
                        "Manage",
                        vec![
                            NEW,
                            (
                                "Copy",
                                "copy",
                                "Copy",
                                Do(|s| {
                                    if s.has_receiver() {
                                        s.copy_receiver(0.0)
                                    }
                                }),
                            ),
                            ("Close", "cross", "Close", Do(Self::close_selected)),
                            (
                                "Close others",
                                "cross",
                                "Close others",
                                Do(|s| {
                                    if s.has_receiver() && s.receivers.len() > 1 {
                                        let kept = s.receivers.swap_remove(s.selected());
                                        s.receivers = vec![kept];
                                        s.select(0);
                                    }
                                }),
                            ),
                        ],
                        cx,
                    ),
                    self.modes(cx),
                    self.pictures(
                        "Sound",
                        vec![
                            (
                                "Mute all",
                                "mute",
                                "Mute all",
                                Do(|s| {
                                    if s.has_receiver() {
                                        s.mute_all(|_, _| true)
                                    }
                                }),
                            ),
                            (
                                "Mute others",
                                "mute",
                                "Mute others",
                                Do(|s| {
                                    if s.has_receiver() {
                                        s.mute_all(|i, selected| i != selected)
                                    }
                                }),
                            ),
                            (
                                "Unmute all",
                                "sound",
                                "Unmute all",
                                Do(|s| {
                                    if s.has_receiver() {
                                        s.mute_all(|_, _| false)
                                    }
                                }),
                            ),
                        ],
                        cx,
                    ),
                    self.group(
                        "Select receiver",
                        row()
                            .items_stretch()
                            .gap(px(2.0))
                            .when(receivers.is_empty(), |d| {
                                d.child(row().px(px(6.0)).child(dim("No receiver yet")))
                            })
                            .children(receivers),
                        cx,
                    ),
                ]
            }
            "Recording" => vec![
                self.pictures("Record", vec![AUDIO, SPECTRUM, BROWSE], cx),
                self.rewind_group(cx),
                self.pictures(
                    "Play back",
                    vec![
                        ("Open", "folder", "Open", Do(Self::show_recordings)),
                        ("Back 10 s", "back", "Back 10 s", Do(Self::play_back)),
                        match self.is_playing() {
                            true => ("Pause", "pause", "Play", Do(Self::toggle_playing)),
                            false => ("Play", "play", "Play", Do(Self::toggle_playing)),
                        },
                        (
                            "Forward 10 s",
                            "fwd",
                            "Forward 10 s",
                            Do(Self::play_forward),
                        ),
                        ("Repeat", "loop", "Repeat", Switch("Repeat")),
                    ],
                    cx,
                ),
                self.pictures(
                    "By itself",
                    vec![("Schedule", "cal", "Schedule", Do(Self::show_schedule))],
                    cx,
                ),
            ],
            "Transceiver" => self.transceiver_ribbon(cx),
            "Bands" => vec![
                self.bands("Amateur, MHz", &AMATEUR, cx),
                self.bands("Services, MHz", &SERVICES, cx),
            ],
            "Memories" => {
                let mut groups = vec![
                    self.slot_group("1 to 5", 0, cx),
                    self.slot_group("6 to 10", 5, cx),
                ];
                if self.memories.len() >= 10 {
                    groups.push(self.slot_group("11 to 15", 10, cx));
                }
                groups.push(self.pictures(
                    "All memories",
                    vec![("List", "mem", "List", Switch("Memories"))],
                    cx,
                ));
                groups
            }
            _ => {
                let run: Entry = if self.any_running() {
                    (
                        "Stop all",
                        "stop",
                        "Stop all",
                        Do(|s| {
                            if s.has_radio() {
                                s.toggle_all()
                            }
                        }),
                    )
                } else {
                    (
                        "Start all",
                        "play",
                        "Start all",
                        Do(|s| {
                            if s.has_radio() {
                                s.toggle_all()
                            }
                        }),
                    )
                };
                let mut groups = vec![
                    self.pictures(
                        "Radio",
                        vec![
                            RADIOS,
                            run,
                            ("Bandwidth", "spec", "Bandwidth", List("Bandwidth")),
                            (
                                "Calibrate",
                                "dsp",
                                "Calibrate",
                                Do(|s| s.open_settings("Radios")),
                            ),
                        ],
                        cx,
                    ),
                    self.pictures(
                        "Frequency",
                        vec![
                            ("Previous", "prev", "Previous", Do(Self::previous_frequency)),
                            ("History", "hist", "History", List("History")),
                        ],
                        cx,
                    ),
                    self.pictures("Receiver", vec![NEW], cx),
                    self.steps(cx),
                    self.pictures(
                        "Lock",
                        vec![
                            (
                                "Frequency",
                                "lock",
                                "Frequency lock",
                                Switch("Frequency lock"),
                            ),
                            ("Center", "center", "Center", Switch("Center lock")),
                        ],
                        cx,
                    ),
                    self.pictures("Record", vec![AUDIO, SPECTRUM], cx),
                    self.rewind_group(cx),
                    self.signal_group(cx),
                ];
                // Pictures of the window can only be taken on Linux so far.
                if cfg!(target_os = "linux") {
                    groups.push(self.pictures(
                        "Extras",
                        vec![("Screenshot", "shot", "Screenshot", Do(|s| s.photo = true))],
                        cx,
                    ));
                }
                groups
            }
        }
    }

    fn satellite_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        match self.tab() {
            "Passes" => vec![
                self.choices(
                    "Hours ahead",
                    "Hours ahead",
                    &["2 h", "4 h", "3 h", "6 h"],
                    cx,
                ),
                self.choices(
                    "Lowest pass",
                    "Lowest pass",
                    &["0°", "20°", "10°", "40°"],
                    cx,
                ),
                self.choices(
                    "Satellites shown",
                    "Satellites shown",
                    &["All", "Amateur", "Weather"],
                    cx,
                ),
                self.pictures(
                    "Remind",
                    vec![(
                        "Reminder",
                        "bell",
                        "Reminder",
                        List("Remind me before a pass"),
                    )],
                    cx,
                ),
                self.pictures(
                    "Station",
                    vec![(
                        "My location",
                        "home",
                        "My location",
                        Do(|s| s.open_settings("Station")),
                    )],
                    cx,
                ),
            ],
            "Recording" => vec![
                self.pictures(
                    "Passes",
                    vec![
                        ("Every pass", "cal", passes::EVERY, Switch(passes::EVERY)),
                        (
                            "Record as",
                            "rec",
                            passes::RECORD_AS,
                            List(passes::RECORD_AS),
                        ),
                    ],
                    cx,
                ),
                self.pictures("Now", vec![AUDIO, SPECTRUM, BROWSE], cx),
                self.pictures(
                    "Decode",
                    vec![("SSTV", "sstv", "SSTV", Do(|s| s.show(Screen::Sstv)))],
                    cx,
                ),
            ],
            "Data files" => vec![
                self.pictures(
                    "Satellite lists",
                    vec![
                        (
                            "Amateur",
                            "data",
                            "Amateur",
                            Switch("List of amateur satellites"),
                        ),
                        ("CubeSats", "data", "CubeSats", Switch("List of CubeSats")),
                        (
                            "Weather",
                            "data",
                            "Weather",
                            Switch("List of weather satellites"),
                        ),
                        (
                            "Stations",
                            "data",
                            "Stations",
                            Switch("List of space stations"),
                        ),
                    ],
                    cx,
                ),
                self.pictures(
                    "Orbit data",
                    vec![
                        ("Update", "loop", "Update", Do(|s| s.update_orbits())),
                        (
                            "Options",
                            "dsp",
                            "Options",
                            Do(|s| s.open_settings("Satellites")),
                        ),
                    ],
                    cx,
                ),
            ],
            _ => {
                let mut wanted = self.satellites_wanted();
                // The one that is always there goes first.
                wanted.sort_by_key(|i| !qo100::is_it(*i));
                let satellites: Vec<_> = wanted
                    .into_iter()
                    .map(|i| {
                        let satellite = &SATELLITES[i];
                        self.large(
                            satellite.name,
                            icon("sat", 21.0, hue().text).into_any_element(),
                            satellite.name,
                            i == self.tracked,
                        )
                        .on_click(self.does(
                            cx,
                            format!("Track {}", satellite.name),
                            "Track",
                            Kind::Do,
                            move |s| s.track(i),
                        ))
                    })
                    .collect();
                let track = self.group(
                    "Track satellite",
                    row().items_stretch().gap(px(2.0)).children(satellites),
                    cx,
                );
                if self.shows_qo100() {
                    return vec![
                        track,
                        self.pictures(
                            "Frequency",
                            vec![
                                ("Beacon lock", "lock", qo100::LOCK, Switch(qo100::LOCK)),
                                ("Link send", "loop", "Link send", Switch("Link send")),
                            ],
                            cx,
                        ),
                        self.small("Go to", self.qo100_places(cx), cx),
                        self.pictures(
                            "Show",
                            vec![
                                ("Band plan", "plan", "Band plan", Switch("Band plan")),
                                (
                                    "Beacon level",
                                    "range",
                                    "Beacon level",
                                    Switch("Beacon level"),
                                ),
                                ("Details", "dsp", "Details", Switch("Details")),
                            ],
                            cx,
                        ),
                        self.pictures(
                            "Dish",
                            vec![
                                (qo100::AIM, "sound", qo100::AIM, Switch(qo100::AIM)),
                                (
                                    "LNB",
                                    "dish",
                                    qo100::LNB,
                                    Do(|s| {
                                        s.open_settings("Satellites");
                                        s.edit(qo100::LNB);
                                    }),
                                ),
                            ],
                            cx,
                        ),
                    ];
                }
                vec![
                    track,
                    self.pictures(
                        "Radio follows",
                        vec![
                            ("Doppler", "spec", "Doppler", Switch("Doppler")),
                            ("Receive", "in", "Receive", Switch("Follow receive")),
                            ("Send", "out", "Send", Switch("Follow send")),
                        ],
                        cx,
                    ),
                    self.pictures(
                        "On the map",
                        vec![
                            ("Footprint", "foot", "Footprint", Switch("Footprint")),
                            ("Sky plot", "dish", "Sky plot", Switch("Sky plot")),
                            ("Names", "tag", "Names", Switch("Names")),
                            ("Night", "moon", "Night", Switch("Night")),
                        ],
                        cx,
                    ),
                    self.pictures(
                        "Show",
                        vec![("Signal", "spec", "Signal", Switch("Signal"))],
                        cx,
                    ),
                ]
            }
        }
    }

    fn propagation_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        if self.tab() == "Web pages" {
            let groups = [
                ("Conditions", 0..4),
                ("Who is heard", 4..7),
                ("Read", 7..PAGES.len()),
            ];
            return groups
                .into_iter()
                .map(|(name, range)| {
                    let buttons: Vec<_> = PAGES[range]
                        .iter()
                        .map(|page| {
                            let top = icon("own", 21.0, hue().text).into_any_element();
                            self.large(page.0, top, page.0, false).on_click(self.does(
                                cx,
                                page.0,
                                "Web pages tab",
                                Kind::Do,
                                move |s| s.propagation.open = Some(page.1),
                            ))
                        })
                        .collect();
                    self.group(
                        name,
                        row().items_stretch().gap(px(2.0)).children(buttons),
                        cx,
                    )
                })
                .collect();
        }
        let chosen = self.option("Map band");
        let bands: Vec<_> = BANDS
            .iter()
            .map(|band| {
                let name = band.name;
                let top = div()
                    .font_weight(MEDIUM)
                    .text_size(px(15.0))
                    .line_height(px(21.0))
                    .child(name.trim_end_matches(" m"))
                    .into_any_element();
                self.large(name, top, "m", name == chosen)
                    .min_w(px(46.0))
                    .on_click(self.does(
                        cx,
                        format!("Map band: {name}"),
                        "Map band",
                        Kind::Option("Map band", name),
                        move |s| s.set_option("Map band", name),
                    ))
            })
            .collect();
        vec![
            self.group(
                "Map band",
                row().items_stretch().gap(px(2.0)).children(bands),
                cx,
            ),
            self.pictures(
                "On the map",
                vec![
                    ("Heard paths", "win", "Heard paths", Switch("Heard paths")),
                    ("Beacons", "tx", "Beacons", Switch("Beacons")),
                    ("Night", "moon", "Night", Switch("Night")),
                    ("Names", "tag", "Names", Switch("Names")),
                ],
                cx,
            ),
            self.pictures(
                "Data",
                vec![
                    ("Refresh", "loop", "Refresh", Do(|s| s.update_propagation())),
                    (
                        "My location",
                        "home",
                        "My location",
                        Do(|s| s.open_settings("Station")),
                    ),
                ],
                cx,
            ),
        ]
    }

    fn logbook_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        match self.tab() {
            "QSL cards" => vec![
                self.choices(
                    "Card state",
                    "Card state",
                    &["All", "Make card", "Sent", "Received"],
                    cx,
                ),
                self.pictures(
                    "Waiting cards",
                    vec![
                        ("Save all", "save", "Save all", Do(Self::ask_save_cards)),
                        ("Print", "print", "Print", Do(Self::ask_print_cards)),
                    ],
                    cx,
                ),
                self.pictures(
                    "Station",
                    vec![(
                        "My details",
                        "home",
                        "My details",
                        Do(|s| s.open_settings("Station")),
                    )],
                    cx,
                ),
            ],
            "Import and sync" => vec![
                self.pictures(
                    "ADIF file",
                    vec![
                        (
                            "Import",
                            "in",
                            "Import",
                            Do(|s| s.file_wish = Some(FileWish::Import)),
                        ),
                        (
                            "Export",
                            "out",
                            "Export",
                            Do(|s| s.file_wish = Some(FileWish::Export)),
                        ),
                    ],
                    cx,
                ),
                self.pictures(
                    "Keep in sync",
                    vec![
                        ("Sync", "cloud", "Sync", Do(|s| s.open_settings("Sync"))),
                        ("Backup", "data", "Backup", Do(Self::save_backup)),
                    ],
                    cx,
                ),
            ],
            _ => vec![
                self.pictures(
                    "Contacts",
                    vec![
                        (
                            "New contact",
                            "plus",
                            "New contact",
                            Do(|s| {
                                if s.changing.is_some() {
                                    s.clear_form();
                                }
                                s.edit("Call");
                            }),
                        ),
                        ("Change", "edit", "Change", Do(Self::change_contact)),
                        ("Delete", "trash", "Delete", Do(Self::ask_delete_contact)),
                    ],
                    cx,
                ),
                self.choices("Band", "Band", &["All", "HF", "2 m", "70 cm", "Other"], cx),
                self.choices(
                    "Contact mode",
                    "Contact mode",
                    &["All", "FM", "SSB", "CW"],
                    cx,
                ),
                self.pictures(
                    "Show",
                    vec![
                        ("Card", "qsl", "Card", Switch("Card")),
                        ("Contact map", "map", "Contact map", Switch("Contact map")),
                    ],
                    cx,
                ),
            ],
        }
    }
}
