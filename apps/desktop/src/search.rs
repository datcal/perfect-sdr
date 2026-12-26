// SPDX-License-Identifier: MPL-2.0

//! Ctrl+K, on a Mac Cmd+K: finds every function of the app by name.
//!
//! There is no list of functions to maintain. When the search opens, it builds the ribbon of every screen and tab once,
//! without showing it, and each button tells its name and what it does. It then adds the settings and every switch,
//! option and slider that programs can reach through [`crate::commands`]. So a new function is found if it is one of
//!
//! - an entry of the ribbon made with `pictures`, `choices` or `lit`,
//! - a ribbon button of its own whose click handler is [`Station::does`] instead of `act`,
//! - a row in the settings, a switch, an option, or a slider in [`SLIDERS`].
//!
//! Anything else goes into [`Station::others`].

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, ClickEvent, Context, Div, KeyDownEvent, MouseButton, MouseMoveEvent, ScrollEvent,
    Stateful, Window, div, prelude::*, px, relative, rgb,
};
use serde_json::{Value, json};

use crate::choice::At;
use crate::commands::{SLIDERS, switches};
use crate::dialogs::{Item, PAGES, items};
use crate::help;
use crate::own;
use crate::panels::CHOICES;
use crate::ribbon;
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;

/// The keys that open it, as they are called on this system.
pub const KEYS: &str = if cfg!(target_os = "macos") {
    "Cmd K"
} else {
    "Ctrl K"
};

/// Rows that are seen at once.
const ROWS: usize = 11;

/// Hits that are shown at once. On a phone the keyboard takes half of the height.
fn shown_rows() -> usize {
    either(7, ROWS)
}

/// Sliders that belong to the selected receiver or its radio, which [`SLIDERS`] leaves out.
const RECEIVER_SLIDERS: [(&str, Slider); 4] = [
    ("Volume", Slider::Volume),
    ("Squelch", Slider::Squelch),
    ("RF gain", Slider::Gain),
    ("Filter width", Slider::Width),
];

/// Groups of the ribbon that work the same whatever screen is open. The others open their screen, because there one sees
/// what they do.
const ANYWHERE: [&str; 13] = [
    "Radio",
    "Receiver",
    "Frequency",
    "Lock",
    "Record",
    "Now",
    "Mode",
    "Step, kHz",
    "Manage",
    "Sound",
    "In its own window",
    "All windows",
    "This window, F11",
];

/// What the function changes, to show how it stands now.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Do,
    Switch(&'static str),
    Option(&'static str, &'static str),
    /// One of [`CHOICES`], by position.
    Choice(&'static str, usize),
    /// Takes a number from 0 to 100, which is typed behind the name.
    Slider(Slider),
}

type Run = Rc<dyn Fn(&mut Station)>;

/// Name, group, key of the explanation, and what it does.
type Extra = (&'static str, &'static str, &'static str, fn(&mut Station));

#[derive(Clone)]
pub struct Function {
    pub name: String,
    /// The group of the ribbon or the page of the settings.
    pub group: String,
    /// Key of its explanation in [`help`].
    pub help: &'static str,
    /// The screen and the tab where its button is.
    home: Option<(Screen, &'static str)>,
    pub kind: Kind,
    run: Run,
}

impl Function {
    fn new(
        name: impl Into<String>,
        group: impl Into<String>,
        help: &'static str,
        kind: Kind,
        run: impl Fn(&mut Station) + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            group: group.into(),
            help,
            home: None,
            kind,
            run: Rc::new(run),
        }
    }

    /// Where a hand would find it.
    fn place(&self) -> String {
        match self.home {
            Some((screen, _)) => {
                let screen = match screen {
                    Screen::Receive if tablet() => "Listen",
                    _ => screen.label(),
                };
                match self.group == screen {
                    true => screen.into(),
                    false => format!("{screen}, {}", self.group),
                }
            }
            None => self.group.clone(),
        }
    }

    /// Whether both are the same function, which may have a button on more than one screen.
    fn same(&self, other: &Self) -> bool {
        let same_place = match self.help {
            "" => self.group == other.group,
            help => help == other.help,
        };
        self.name == other.name && self.kind == other.kind && same_place
    }

    /// How well it fits, less is better, or `None`. Every word must be somewhere.
    fn rank(&self, words: &[&str]) -> Option<usize> {
        let name = self.name.to_lowercase();
        let place = self.place().to_lowercase();
        let about = help::text(self.help).to_lowercase();
        let begins = |text: &str, word: &str| {
            text.split(|c: char| !c.is_alphanumeric())
                .any(|t| t.starts_with(word))
                || text.starts_with(word)
        };
        let mut rank = if name.starts_with(&words.join(" ")) {
            0
        } else {
            4
        };
        for word in words {
            rank += match word {
                w if begins(&name, w) => 0,
                w if begins(&place, w) => 3,
                w if name.contains(w) => 6,
                // Short pieces are in nearly every explanation.
                w if w.len() > 2 && begins(&about, w) => 20,
                _ => return None,
            };
        }
        Some(rank)
    }
}

/// The window of the search.
#[derive(Default)]
pub struct Search {
    open: bool,
    text: String,
    functions: Vec<Function>,
    /// What fits the text, the best first.
    hits: Vec<Function>,
    chosen: usize,
    /// First row that is seen.
    top: usize,
    /// How many are seen at a time.
    rows: usize,
    /// Used last, the newest first.
    recent: Vec<Function>,
    /// The window in front is to fill the screen, or no longer.
    pub full_screen: bool,
    /// Collects what the buttons of the ribbon tell while it is built.
    found: RefCell<Option<Vec<Function>>>,
}

impl Search {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// What is looked for.
    pub fn typed(&self) -> &str {
        &self.text
    }

    fn look(&mut self) {
        self.hits = find(&self.functions, &self.recent, &self.text);
        (self.chosen, self.top) = (0, 0);
    }

    fn choose(&mut self, row: usize) {
        self.chosen = row.min(self.hits.len().saturating_sub(1));
        self.top = self.top.clamp(
            (self.chosen + 1).saturating_sub(self.rows.max(1)),
            self.chosen,
        );
    }
}

/// The functions that fit the text, the best first; all of them if there is none.
fn find(functions: &[Function], recent: &[Function], text: &str) -> Vec<Function> {
    let text = text.trim().to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        let recent: Vec<Function> = recent
            .iter()
            .filter_map(|r| functions.iter().find(|f| f.same(r)).cloned())
            .collect();
        let rest = functions
            .iter()
            .filter(|f| !recent.iter().any(|r| r.same(f)));
        return recent.iter().chain(rest).cloned().collect();
    }
    let mut hits: Vec<(usize, Function)> = functions
        .iter()
        .filter_map(|f| Some((f.rank(&words)?, f.clone())))
        .collect();
    // Keeps the order of those that fit equally well.
    hits.sort_by_key(|h| h.0);
    if let [name @ .., number] = words.as_slice()
        && !name.is_empty()
        && let Some(value) = percent(number)
    {
        let set = functions.iter().filter_map(|f| match f.kind {
            Kind::Slider(slider) => Some((f.rank(name)?, f, slider)),
            _ => None,
        });
        let mut set: Vec<_> = set.collect();
        set.sort_by_key(|s| s.0);
        let set = set.into_iter().map(|(rank, f, slider)| {
            let name = format!("{}: {value}", f.name);
            let mut f = Function::new(name, f.group.clone(), f.help, Kind::Do, move |s| {
                s.set_value(slider, value)
            });
            f.home = None;
            (rank, f)
        });
        hits.splice(0..0, set);
    }
    if let Some(hz) = frequency(&text) {
        let tune = Function::new(
            format!("Tune to {} MHz", mhz(hz)),
            "Frequency",
            "Frequency",
            Kind::Do,
            move |s| s.jump(hz),
        );
        // "20" is more likely the start of "20 m".
        let after = hits.iter().take_while(|h| h.0 == 0).count();
        hits.insert(after, (0, tune));
    }
    hits.into_iter().map(|h| h.1).collect()
}

fn percent(text: &str) -> Option<f32> {
    let number = text.trim_end_matches('%').parse::<f32>().ok()?;
    (0.0..=100.0).contains(&number).then_some(number)
}

/// "145.8", "145,8 MHz", "7100 kHz" or "14230000 Hz", in Hz. Without a unit it is MHz, as everywhere in the app.
fn frequency(text: &str) -> Option<f64> {
    let text = text.to_lowercase();
    let end = text
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(end);
    let unit = match unit.trim() {
        "" | "mhz" => 1e6,
        "ghz" => 1e9,
        "khz" => 1e3,
        "hz" => 1.0,
        _ => return None,
    };
    let hz = number.replace(',', ".").parse::<f64>().ok()? * unit;
    (1e3..=1e11).contains(&hz).then_some(hz.round())
}

impl Station {
    /// The click handler of a button in the ribbon, which the search finds under this name. `help` is the key of its
    /// explanation, or empty.
    pub fn does(
        &self,
        cx: &mut Context<Self>,
        name: impl Into<String>,
        help: &'static str,
        kind: Kind,
        action: impl Fn(&mut Self) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let action: Run = Rc::new(action);
        if let Some(found) = self.search.found.borrow_mut().as_mut() {
            // What is written on a button makes sense beside its neighbors; the switch behind it has a full name.
            let name = match kind {
                Kind::Switch(key) => key.into(),
                _ => name.into(),
            };
            let mut function = Function::new(name, "", help, kind, |_| {});
            function.home = Some((self.screen, self.tab()));
            function.run = action.clone();
            found.push(function);
        }
        Self::act(cx, move |s| action(s))
    }

    /// One function for each entry of a list, for buttons that open the list.
    pub fn found_list(&self, key: &'static str, name: &str, help: &'static str) {
        let mut found = self.search.found.borrow_mut();
        let Some(found) = found.as_mut() else { return };
        let home = Some((self.screen, self.tab()));
        let entries = Self::entries(key);
        if entries.is_empty() {
            // Its entries are not known before, so the list itself opens.
            let mut function = Function::new(name, "", help, Kind::Do, move |s| {
                let place = gpui::point(px(s.window.0 / 2.0 - 75.0), px(152.0));
                s.popup = Some(Popup {
                    name: key,
                    position: place,
                });
            });
            function.home = home;
            found.push(function);
        }
        for entry in entries {
            let mut function = choice(key, name, entry, help);
            (function.home, function.group) = (home, String::new());
            found.push(function);
        }
    }

    /// The buttons built since the last group belong to this one.
    pub fn found_group(&self, name: &str) {
        if let Some(found) = self.search.found.borrow_mut().as_mut() {
            for function in found.iter_mut().rev().take_while(|f| f.group.is_empty()) {
                function.group = name.into();
            }
        }
    }

    /// Everything the app can do now, that of the present screen first.
    pub fn functions(&mut self, cx: &mut Context<Self>) -> Vec<Function> {
        *self.search.found.borrow_mut() = Some(Vec::new());
        let (screen, tabs) = (self.screen, self.tabs.clone());
        let others = Screen::ALL.into_iter().filter(|s| *s != screen);
        for other in std::iter::once(screen).chain(others) {
            self.screen = other;
            for tab in ribbon::tabs(other) {
                self.tabs.insert(other, tab);
                // Not drawn: only what the buttons tell is needed.
                drop(self.ribbon(cx));
            }
        }
        (self.screen, self.tabs) = (screen, tabs);
        let ribbon = self.search.found.take().unwrap_or_default();
        let mut all: Vec<Function> = Vec::with_capacity(ribbon.len() + 100);
        for function in ribbon.into_iter().chain(self.others()) {
            if !all.iter().any(|f| f.same(&function)) {
                all.push(function);
            }
        }
        // The same switch can have another name in the settings; its button in the ribbon is enough.
        let mut kinds = Vec::new();
        all.retain(|f| {
            let new = f.kind == Kind::Do || !kinds.contains(&f.kind);
            kinds.push(f.kind);
            new
        });
        all
    }

    /// What has no button in the ribbon.
    fn others(&self) -> Vec<Function> {
        let mut all = Vec::new();
        for screen in Screen::ALL {
            all.push(Function::new(
                screen.label(),
                "Screen",
                "",
                Kind::Do,
                move |s| s.show(screen),
            ));
        }

        // Things to do that are only beside a list, in a menu or on a key.
        let more: [Extra; 13] = [
            (
                "Sample signals",
                "Recordings",
                "Sample signals",
                Self::play_sample,
            ),
            ("Log contact", "Logbook", "Log contact", Self::start_contact),
            ("Talk through QO-100", "Satellites", "Go to", |s| {
                s.show(Screen::Satellites);
                s.open_qo100();
            }),
            ("Search the logbook", "Logbook", "", |s| {
                s.show(Screen::Logbook);
                s.edit("Search");
            }),
            ("Save to memories", "Memories", "Memories", |s| {
                s.show_with_receiver(Screen::Receive);
                s.show_memories();
                s.save_memory();
            }),
            ("Tune up", "Frequency", "Tune up or down", |s| s.nudge(1.0)),
            ("Tune down", "Frequency", "Tune up or down", |s| {
                s.nudge(-1.0)
            }),
            ("Next receiver", "Receiver", "Next receiver", |s| {
                s.select((s.selected() + 1) % s.receivers.len().max(1))
            }),
            ("Mute or unmute", "Receiver", "Mute", Self::toggle_mute),
            ("Start or stop", "Radio", "Start or stop", |s| {
                s.toggle_radio()
            }),
            ("Public radios", "Radio", "Public radios", Self::show_shared),
            ("Edit QSL card", "QSL cards", "Card editor", |s| {
                s.show(Screen::Cards);
                s.open_card_editor()
            }),
            ("Open theme folder", "Look", "Theme", |s| {
                s.open_themes = true
            }),
        ];
        all.extend(
            more.map(|(name, group, help, run)| Function::new(name, group, help, Kind::Do, run)),
        );
        if desk() {
            let run = Self::look_for_satellite;
            let (name, group) = ("Add satellite", "Satellites");
            all.push(Function::new(name, group, name, Kind::Do, run));
        }
        for (output, name) in ["both ears", "left", "right"].into_iter().enumerate() {
            let run = move |s: &mut Self| {
                if s.selected() < s.receivers.len() {
                    s.set_output(s.selected(), output);
                }
            };
            let name = format!("Out: {name}");
            all.push(Function::new(name, "Receiver", "Out", Kind::Do, run));
        }

        for radio in &self.radios {
            let device = radio.device;
            let mut add = |what: &str, run: fn(&mut Station, usize)| {
                let name = format!("{what} {}", radio.name());
                let run = move |s: &mut Self| run(s, device);
                // The address tells radios with the same name apart.
                let group = format!("Radio {}", self.address(device));
                all.push(Function::new(name, group.trim(), "", Kind::Do, run));
            };
            match radio.running {
                true => add("Stop", |s, d| s.set_running(d, false)),
                false => add("Start", |s, d| s.set_running(d, true)),
            }
            add("Disconnect", |s, d| s.disconnect(d));
            add("Zoom in on", |s, d| s.zoom(d, -1));
            add("Zoom out of", |s, d| s.zoom(d, 1));
            match self.maximized == Some(device) {
                true => add("Restore", |s, _| s.maximized = None),
                false => add("Maximize", |s, d| {
                    s.show(Screen::Receive);
                    s.maximized = Some(d);
                }),
            }
        }
        for device in 0..ADDRESSES.len() {
            let address = self.address(device);
            if !address.is_empty() && self.radio(device).is_none() {
                let run = move |s: &mut Self| s.connect(device);
                let name = format!("Connect {address}");
                all.push(Function::new(name, "Radio", "Radios", Kind::Do, run));
            }
        }
        // The first ones are buttons in the ribbon.
        let buttons = if self.memories.len() < 10 { 10 } else { 15 };
        for memory in self.memories.iter().skip(buttons) {
            let (hz, mode) = (memory.frequency, memory.mode);
            let name = format!("{}, {} MHz", memory.name, hz / 1e6);
            let run = move |s: &mut Self| s.jump_with(hz, mode);
            all.push(Function::new(name, "Memories", "", Kind::Do, run));
        }

        let own = RECEIVER_SLIDERS.map(|(name, slider)| ("Receiver, Slider", name, slider));
        let sliders = SLIDERS.map(|(name, slider)| ("Slider", name, slider));
        all.extend(own.into_iter().chain(sliders).map(|(group, name, slider)| {
            let help = match name {
                "Filter width" => "Filter",
                "Noise reduction" => "Reduction",
                "Noise blanker" => "Blanker",
                "Notch frequency" => "Notch",
                "Waterfall floor" => "Floor",
                "Waterfall contrast" => "Contrast",
                other => other,
            };
            let run = |_: &mut Self| {};
            Function::new(name, group, help, Kind::Slider(slider), run)
        }));

        for page in PAGES {
            let group = format!("Settings, {page}");
            let open = move |s: &mut Self| s.open_settings(page);
            all.push(Function::new(group.clone(), "Page", "", Kind::Do, open));
            for (name, item) in items(page, self.way(page)) {
                match item {
                    Item::Check => all.push(switch(name, name, &group)),
                    Item::Options => {
                        let key = match name {
                            "Waterfall colors" => "Colors",
                            _ => name,
                        };
                        all.extend(Self::entries(key).into_iter().map(|entry| Function {
                            group: group.clone(),
                            ..choice(key, name, entry, name)
                        }));
                    }
                    Item::Text(_) => {
                        let run = move |s: &mut Self| {
                            s.open_settings(page);
                            s.edit(name);
                        };
                        all.push(Function::new(name, &group, name, Kind::Do, run));
                    }
                    Item::State(_, deed) => {
                        if let Some((label, run)) = deed(self) {
                            let name = format!("{name}: {label}");
                            all.push(Function::new(name, &group, "", Kind::Do, run));
                        }
                    }
                    Item::Devices => {
                        all.extend(self.device_choices(name).into_iter().map(|(id, device)| {
                            let run = move |s: &mut Self| s.choose_device(name, id.clone());
                            Function::new(format!("{name}: {device}"), &group, name, Kind::Do, run)
                        }))
                    }
                    Item::Callsigns => {
                        all.extend(self.own_callsigns().into_iter().map(|own| {
                            let name = format!("Use the callsign {}", own.call());
                            let run = move |s: &mut Self| s.use_callsign(&own.id);
                            Function::new(name, &group, own::LIST, Kind::Do, run)
                        }));
                        let run = move |s: &mut Self| {
                            s.open_settings(page);
                            s.edit(own::NEW);
                        };
                        let name = "Add a callsign";
                        all.push(Function::new(name, &group, own::LIST, Kind::Do, run));
                    }
                    // The sliders are found among all the others.
                    Item::Heading
                    | Item::Info(_)
                    | Item::Slide(_)
                    | Item::Level
                    | Item::Corrections => {}
                }
            }
        }

        // Whatever programs can set and has not been found yet.
        all.extend(switches().map(|name| match name {
            "Reduction" | "Blanker" => switch(name, name, "Receiver, Noise"),
            "Notch" => switch(name, name, "Receiver"),
            _ => switch(name, name, "Switch"),
        }));
        let mut options: Vec<&'static str> = self.options.keys().copied().collect();
        options.sort_unstable();
        for key in options {
            let entries = Self::entries(key).into_iter();
            all.extend(entries.map(|entry| choice(key, key, entry, key)));
        }
        for (name, labels) in CHOICES {
            let screen = match name {
                "Picture mode" => Screen::Sstv,
                _ => Screen::Receive,
            };
            for (i, label) in labels.iter().enumerate() {
                let run = move |s: &mut Self| {
                    s.show(screen);
                    s.set_choice(name, i);
                };
                let label = format!("{name}: {label}");
                all.push(Function::new(
                    label,
                    screen.label(),
                    name,
                    Kind::Choice(name, i),
                    run,
                ));
            }
        }
        all
    }

    pub fn open_search(&mut self, cx: &mut Context<Self>) {
        (self.dialog, self.question, self.popup) = (None, None, None);
        (self.menu, self.hint, self.editing) = (None, None, None);
        self.end_change();
        self.tablet.close();
        self.entry.clear();
        self.search.functions = self.functions(cx);
        self.search.text.clear();
        self.search.look();
        self.search.open = true;
    }

    fn run_chosen(&mut self) {
        let Some(function) = self.search.hits.get(self.search.chosen).cloned() else {
            return;
        };
        if let Kind::Slider(_) = function.kind {
            // Waits for the number.
            self.search.text = format!("{} ", function.name);
            self.search.look();
            return;
        }
        self.search.open = false;
        self.search.recent.retain(|r| !r.same(&function));
        self.search.recent.insert(0, function.clone());
        self.search.recent.truncate(5);
        self.run_function(&function);
    }

    fn run_function(&mut self, function: &Function) {
        let before = self.screen;
        if let Some((screen, tab)) = function.home
            && !ANYWHERE.contains(&function.group.as_str())
        {
            if screen != before {
                self.show(screen);
            }
            self.tabs.insert(screen, tab);
        }
        // What opens another screen works with the receiver that is seen there.
        match self.screen == before {
            true => (function.run)(self),
            false => self.at(At::Main, |s| (function.run)(s)),
        }
        // These lie above every screen.
        if let Some(
            Dialog::Radios
            | Dialog::Settings
            | Dialog::Recordings
            | Dialog::Schedule
            | Dialog::Layouts
            | Dialog::Reports,
        ) = self.dialog
            && self.screen != before
        {
            self.screen = before;
        }
    }

    /// A key while the search is open.
    pub fn search_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let search = &mut self.search;
        if key.modifiers.secondary(cx) {
            match key.key.as_str() {
                "k" => search.open = false,
                "v" => {
                    let pasted = crate::station::copied(cx);
                    let pasted = pasted.unwrap_or_default();
                    search
                        .text
                        .extend(pasted.chars().filter(|c| !c.is_control()));
                    search.look();
                }
                _ => {}
            }
            return;
        }
        let (row, last) = (search.chosen, search.hits.len().saturating_sub(1));
        match key.key.as_str() {
            "escape" => search.open = false,
            "enter" => self.run_chosen(),
            "down" => search.choose(if row == last { 0 } else { row + 1 }),
            "up" => search.choose(if row == 0 { last } else { row - 1 }),
            "pagedown" => search.choose(row + search.rows),
            "pageup" => search.choose(row.saturating_sub(search.rows)),
            "backspace" => {
                search.text.pop();
                search.look();
            }
            _ => {
                let typed = key.key_char.as_deref().unwrap_or("");
                let typed: String = typed.chars().filter(|c| !c.is_control()).collect();
                if !typed.is_empty() {
                    search.text.push_str(&typed);
                    search.look();
                }
            }
        }
    }

    /// How it stands now.
    fn function_state(&self, function: &Function) -> String {
        match function.kind {
            Kind::Do => String::new(),
            Kind::Switch(key) if self.is_on(key) => "On".into(),
            Kind::Switch(_) => "Off".into(),
            Kind::Option(key, value) if self.option(key) == value => "Chosen".into(),
            Kind::Choice(name, i) if self.choice(name) == i => "Chosen".into(),
            Kind::Option(..) | Kind::Choice(..) => String::new(),
            Kind::Slider(slider) => format!("{:.0} of 100", self.value(slider)),
        }
    }

    /// The search above everything else, in the window in front.
    pub fn search_window(
        &mut self,
        front: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !front {
            return None;
        }
        if std::mem::take(&mut self.search.full_screen) {
            window.toggle_fullscreen();
        }
        // On an iPad as many as fit above the keyboard.
        let rows = match tablet() && touch() {
            true => {
                let keyboard = self.tablet.keyboard.max(self.window.1 * 0.3);
                let free = self.window.1 - keyboard - 140.0;
                ((free / tap(27.0)) as usize).clamp(3, ROWS)
            }
            false => shown_rows(),
        };
        self.search.rows = rows;
        let search = self.search.open.then_some(&self.search)?;
        let caret = (self.ticks / 22).is_multiple_of(2);
        let text = row()
            .h(px(40.0))
            .px(px(14.0))
            .text_size(px(16.0))
            .line_height(px(22.0))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(search.text.clone())
            .child(
                div()
                    .flex_none()
                    .w(px(1.0))
                    .h(px(20.0))
                    .when(caret, |d| d.bg(rgb(hue().text_strong))),
            )
            .when(search.text.is_empty(), |d| {
                d.child(dim("Function, setting or frequency").pl(px(3.0)))
            });

        let lines = search.hits.iter().enumerate().skip(search.top).take(rows);
        let lines: Vec<_> = lines
            .map(|(i, function)| {
                let on = i == search.chosen;
                let (strong, weak) = match on {
                    true => (hue().selected_text, hue().selected_text),
                    false => (hue().text, hue().text_dim),
                };
                row()
                    .id(("hit", i))
                    .flex_none()
                    .h(px(tap(27.0)))
                    .px(px(14.0))
                    .gap(px(12.0))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_color(rgb(strong))
                    .when(on, |d| d.bg(rgb(hue().selected)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(function.name.clone()),
                    )
                    .child(self.function_state(function))
                    .child(
                        div()
                            .max_w(relative(0.5))
                            .flex_none()
                            .truncate()
                            .text_color(rgb(weak))
                            .child(function.place()),
                    )
                    .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                        if this.search.chosen != i {
                            this.search.chosen = i;
                            cx.notify();
                        }
                    }))
                    .on_click(Self::act(cx, move |s| {
                        s.search.chosen = i;
                        s.run_chosen();
                    }))
            })
            .collect();

        let about = match search.hits.get(search.chosen) {
            None => "Nothing in the app has this name. Try another word.",
            Some(Function {
                kind: Kind::Slider(_),
                ..
            }) => "Type a number from 0 to 100 behind the name.",
            Some(function) => help::text(function.help),
        };
        let box_ = column()
            .id("search")
            .occlude()
            .mt(px(either(52.0, 84.0)))
            .when(tablet(), |d| {
                d.mt(self.tablet.edges.top + px(sized(20.0, 60.0)))
                    .py(px(6.0))
                    .rounded(px(tight(16.0)))
            })
            .w(px(640.0))
            .max_w(relative(0.96))
            .bg(rgb(hue().panel))
            .border_1()
            .border_color(rgb(hue().edge))
            .shadow_lg()
            .child(text)
            .child(rule())
            .child(
                column()
                    .id("hits")
                    .h(px(tap(27.0) * rows as f32))
                    .overflow_hidden()
                    .children(lines)
                    .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                        cx.stop_propagation();
                        let steps = this.scroll_steps(&event.delta) as isize;
                        let last = this.search.hits.len().saturating_sub(rows);
                        let top = this.search.top.saturating_add_signed(-steps * 3).min(last);
                        this.search.top = top;
                        this.search.chosen = this.search.chosen.clamp(top, top + rows - 1);
                        cx.notify();
                    })),
            )
            .child(rule())
            .child(
                div()
                    .h(px(64.0))
                    .px(px(14.0))
                    .py(px(5.0))
                    .overflow_hidden()
                    .text_color(rgb(hue().text_soft))
                    .child(about),
            )
            // A click inside must not reach the cover.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        let cover = Self::cover("search cover", cx, |s| s.search.open = false);
        Some(cover.flex().flex_col().items_center().child(box_))
    }

    /// The same for other programs: finds functions, or runs the one with this name.
    pub fn search_command(
        &mut self,
        text: &str,
        run: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let functions = self.functions(cx);
        if let Some(name) = run {
            let hits = find(&functions, &[], &name);
            let wanted = |f: &&Function| f.name.eq_ignore_ascii_case(name.trim());
            let function = hits.iter().find(wanted).ok_or(format!(
                "There is no function \"{name}\"; search lists the names"
            ))?;
            if let Kind::Slider(_) = function.kind {
                return Err(format!(
                    "{name} needs a value, such as \"{name} 40\" in set"
                ));
            }
            self.run_function(function);
            return Ok(Value::Null);
        }
        let hits = find(&functions, &[], text);
        let some: Vec<Value> = hits
            .iter()
            .map(|f| {
                json!({
                    "name": f.name, "place": f.place(), "about": help::text(f.help), "now": self.function_state(f),
                })
            })
            .collect();
        Ok(json!({"functions": some}))
    }
}

fn switch(key: &'static str, name: &str, group: &str) -> Function {
    let run = move |s: &mut Station| s.toggle(key);
    Function::new(name, group, key, Kind::Switch(key), run)
}

fn choice(key: &'static str, name: &str, entry: &'static str, help: &'static str) -> Function {
    let run = move |s: &mut Station| s.set_option(key, entry);
    let name = format!("{name}: {entry}");
    Function::new(name, "Option", help, Kind::Option(key, entry), run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn function(name: &str, group: &str, help: &'static str, kind: Kind) -> Function {
        Function::new(name, group, help, kind, |_| {})
    }

    fn names(text: &str) -> Vec<String> {
        let all = [
            function("Audio", "Record", "Audio", Kind::Do),
            function("Smoothing: High", "Spectrum", "Smoothing", Kind::Do),
            function("20 m", "Amateur, MHz", "", Kind::Do),
            function("Volume", "Slider", "Volume", Kind::Slider(Slider::Volume)),
            function("Close", "Manage", "Close", Kind::Do),
        ];
        let recent = [all[4].clone()];
        let hits = find(&all, &recent, text);
        hits.into_iter().map(|f| f.name).collect()
    }

    #[test]
    fn finds_functions() {
        assert_eq!(names("aud"), ["Audio"]);
        assert_eq!(names("RECORD audio"), ["Audio"]);
        assert_eq!(names("audio record"), ["Audio"]);
        assert_eq!(names("smooth high"), ["Smoothing: High"]);
        // A word of the explanation.
        assert_eq!(names("calmer"), ["Smoothing: High"]);
        assert!(names("audio nonsense").is_empty());
        // Used last, then the rest, each once.
        assert_eq!(names(" ")[0], "Close");
        assert_eq!(names("").len(), 5);
    }

    #[test]
    fn takes_numbers() {
        assert_eq!(names("145.8"), ["Tune to 145.8000 MHz"]);
        assert_eq!(names("20")[..2], ["20 m", "Tune to 20.0000 MHz"]);
        assert_eq!(names("vol 40"), ["Volume: 40"]);
        assert!(names("volume 140").is_empty());
        assert_eq!(frequency("7100 kHz"), Some(7.1e6));
        assert_eq!(frequency("145,8 MHz"), Some(145.8e6));
        assert_eq!(frequency("20 m"), None);
        assert_eq!(frequency("0"), None);
        assert_eq!(frequency("mhz"), None);
    }
}
