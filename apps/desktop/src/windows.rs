// SPDX-License-Identifier: MPL-2.0

//! Parts of the app in windows of their own, for example a waterfall that fills a second monitor.
//!
//! A part is either in its screen or in its own window, never in both. Which ones are out, where and how large is
//! kept in the settings. All windows draw the same [`Station`]; a [`PartWindow`] only knows which part it shows.

use std::cell::Cell;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Context, DisplayId, Div, Entity, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, SharedString,
    Stateful, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, div, point,
    prelude::*, px, rgb, size,
};

use crate::borders::Part;
use crate::choice::At;
use crate::config::Place;
use crate::search::Kind;
use crate::station::*;
use crate::theme::*;

/// The app icon. Linux asks for it with every window; the others take it from the program file.
pub fn app_icon() -> Option<Arc<image::RgbaImage>> {
    static ICON: LazyLock<Option<Arc<image::RgbaImage>>> = LazyLock::new(|| {
        let png = include_bytes!("../assets/icon/linux/128.png");
        let picture = image::load_from_memory(png).ok()?;
        Some(Arc::new(picture.into_rgba8()))
    });
    ICON.clone()
}

/// Height of the bar at the top of the window.
const BAR: f32 = 32.0;
/// How long the bar stays in full screen after the mouse was moved.
const BAR_TIME: Duration = Duration::from_secs(3);

/// A part of a screen that can have its own window.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Module {
    /// Spectrum and waterfall of this device.
    Radio(usize),
    Controls,
    Receivers,
    Memories,
    Map,
    Frequencies,
    Passes,
    Picture,
    Transmit,
    Card,
    ContactMap,
    PropagationMap,
    Bands,
    Broadcast,
    Magnetic,
    Beacons,
    Panorama,
    Found,
    ScanControls,
    /// The parts of the QO-100 screen.
    CloseUp,
    Beacon,
    Dish,
    Talk,
}

impl Module {
    /// All but the radios.
    const BOXES: [Module; 22] = [
        Module::Controls,
        Module::Receivers,
        Module::Memories,
        Module::Map,
        Module::Frequencies,
        Module::Passes,
        Module::Picture,
        Module::Transmit,
        Module::Card,
        Module::ContactMap,
        Module::PropagationMap,
        Module::Bands,
        Module::Broadcast,
        Module::Magnetic,
        Module::Beacons,
        Module::Panorama,
        Module::Found,
        Module::ScanControls,
        Module::CloseUp,
        Module::Beacon,
        Module::Dish,
        Module::Talk,
    ];

    /// The parts of the Satellites screen while QO-100 is followed, without the radio.
    const QO100: [Module; 4] = [Module::CloseUp, Module::Beacon, Module::Dish, Module::Talk];

    /// Whether it shows or changes the selected receiver. The list of receivers selects by itself.
    pub fn follows_receiver(self) -> bool {
        matches!(
            self,
            Module::Controls
                | Module::Memories
                | Module::Frequencies
                | Module::Picture
                | Module::Transmit
                | Module::Broadcast
                | Module::Beacons
                | Module::Panorama
                | Module::Found
                | Module::ScanControls
                | Module::CloseUp
                | Module::Beacon
                | Module::Talk
        )
    }

    /// The name in the settings file and for MCP.
    pub fn key(self) -> String {
        match self {
            Module::Radio(device) => format!("radio {device}"),
            other => other.title().to_lowercase(),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let radio = key.strip_prefix("radio ").and_then(|n| n.parse().ok());
        match radio {
            Some(device) => (device < DEVICES.len()).then_some(Module::Radio(device)),
            None => Self::BOXES.into_iter().find(|m| m.key() == key),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Module::Radio(_) => "Radio",
            Module::Controls => "Controls",
            Module::Receivers => "Receivers",
            Module::Memories => "Memories",
            Module::Map => "Satellite map",
            Module::Frequencies => "Frequencies",
            Module::Passes => "Passes",
            Module::Picture => "Picture",
            Module::Transmit => "Transmit",
            Module::Card => "Card",
            Module::ContactMap => "Contact map",
            Module::PropagationMap => "Propagation map",
            Module::Bands => "Bands",
            Module::Broadcast => "Shortwave broadcast",
            Module::Magnetic => "Magnetic field",
            Module::Beacons => "Beacons",
            Module::Panorama => "Whole band",
            Module::Found => "Found signals",
            Module::ScanControls => "Scan controls",
            Module::CloseUp => "Close-up",
            Module::Beacon => "Beacon",
            Module::Dish => "Dish",
            Module::Talk => "Talk",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Module::Radio(_) => "spec",
            Module::Controls => "dsp",
            Module::Receivers => "rx",
            Module::Memories => "mem",
            Module::Map => "sat",
            Module::Frequencies => "tag",
            Module::Passes => "clock",
            Module::Picture => "sstv",
            Module::Transmit => "radio",
            Module::Card => "qsl",
            Module::ContactMap | Module::PropagationMap => "map",
            Module::Bands => "spec",
            Module::Broadcast => "listen",
            Module::Magnetic => "dish",
            Module::Beacons => "tx",
            Module::Panorama => "wf",
            Module::Found => "tag",
            Module::ScanControls => "dsp",
            Module::CloseUp => "zoom",
            Module::Beacon => "lock",
            Module::Dish => "dish",
            Module::Talk => "radio",
        }
    }

    /// The parts of a screen, without the radios.
    pub fn of(screen: Screen) -> &'static [Module] {
        match screen {
            Screen::Receive => &[Module::Controls, Module::Receivers, Module::Memories],
            Screen::Satellites => &[Module::Map, Module::Frequencies, Module::Passes],
            Screen::Propagation => &[
                Module::PropagationMap,
                Module::Bands,
                Module::Broadcast,
                Module::Magnetic,
                Module::Beacons,
            ],
            Screen::Scan => &[Module::Panorama, Module::Found, Module::ScanControls],
            Screen::Sstv => &[Module::Picture],
            Screen::Logbook => &[Module::Card, Module::ContactMap],
            Screen::Transmit => &[Module::Transmit],
        }
    }

    /// The screen a part belongs to, whose receiver it works with.
    pub fn screen(self) -> Screen {
        if Module::QO100.contains(&self) {
            return Screen::Satellites;
        }
        let own = |s: &Screen| Module::of(*s).contains(&self);
        Screen::ALL.into_iter().find(own).unwrap_or(Screen::Receive)
    }

    /// Size of a new window.
    fn usual(self) -> (f32, f32) {
        match self {
            Module::Radio(_) => (1100.0, 640.0),
            Module::Controls => (300.0, 760.0),
            Module::Receivers => (1000.0, 300.0),
            Module::Memories => (380.0, 620.0),
            Module::Map => (1100.0, 580.0),
            Module::Frequencies => (340.0, 460.0),
            Module::Passes => (660.0, 760.0),
            Module::Picture => (560.0, 700.0),
            Module::Transmit => (460.0, 480.0),
            Module::Card => (460.0, 460.0),
            Module::ContactMap => (640.0, 420.0),
            Module::PropagationMap => (1100.0, 600.0),
            Module::Bands => (560.0, 420.0),
            Module::Broadcast => (460.0, 320.0),
            Module::Magnetic => (620.0, 300.0),
            Module::Beacons => (620.0, 300.0),
            Module::Panorama => (1100.0, 640.0),
            Module::Found => (900.0, 420.0),
            Module::ScanControls => (320.0, 760.0),
            Module::CloseUp => (640.0, 420.0),
            Module::Beacon => (320.0, 360.0),
            Module::Dish => (380.0, 340.0),
            Module::Talk => (400.0, 780.0),
        }
    }

    /// The part a box of the screen belongs to.
    pub fn at(part: Part) -> Option<Self> {
        Some(match part {
            Part::Controls => Module::Controls,
            Part::Receivers => Module::Receivers,
            Part::Memories => Module::Memories,
            Part::Map => Module::Map,
            Part::Frequencies => Module::Frequencies,
            Part::Passes => Module::Passes,
            Part::Picture => Module::Picture,
            Part::Transmit => Module::Transmit,
            Part::Card => Module::Card,
            Part::ContactMap => Module::ContactMap,
            Part::Bands => Module::Bands,
            Part::Magnetic => Module::Magnetic,
            Part::ScanControls => Module::ScanControls,
            Part::Found => Module::Found,
            Part::Talk => Module::Talk,
            Part::Beacon => Module::Beacon,
            Part::Dish => Module::Dish,
            Part::PassMap | Part::Space | Part::Details => return None,
        })
    }
}

/// The window that is being drawn, if it is not the main one.
#[derive(Clone, Copy)]
pub struct Inside {
    pub module: Module,
    /// Without its head, for full screen.
    pub bare: bool,
}

/// A window that is opening or open.
pub enum Opened {
    Soon,
    Window(WindowHandle<PartWindow>),
}

pub struct PartWindow {
    station: Entity<Station>,
    module: Module,
    focus: FocusHandle,
    /// When the mouse was moved last, and where it was.
    moved: Cell<(Instant, gpui::Point<Pixels>)>,
}

impl PartWindow {
    fn new(
        station: Entity<Station>,
        module: Module,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe(&station, |_, _, cx| cx.notify()).detach();
        let closing = station.clone();
        window.on_window_should_close(cx, move |_, cx| {
            closing.update(cx, |s, cx| {
                s.put_back(module);
                cx.notify();
            });
            true
        });
        Self {
            station,
            module,
            focus,
            moved: Cell::new((Instant::now(), Default::default())),
        }
    }
}

impl Render for PartWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let position = window.mouse_position();
        if self.moved.get().1 != position {
            self.moved.set((Instant::now(), position));
        }
        let bare = window.is_fullscreen() && self.moved.get().0.elapsed() > BAR_TIME;
        let inside = Inside {
            module: self.module,
            bare,
        };
        self.station
            .update(cx, |s, cx| s.part_window(inside, &self.focus, window, cx))
    }
}

/// F11 fills the screen, Escape leaves it again.
pub fn screen_key(event: &KeyDownEvent, window: &Window) -> bool {
    let key = event.keystroke.key.as_str();
    let hit = key == "f11" || (key == "escape" && window.is_fullscreen());
    if hit {
        window.toggle_fullscreen();
    }
    hit
}

/// The displays, in the order of their numbers for MCP.
pub fn monitors(cx: &App) -> Vec<(String, Bounds<Pixels>)> {
    let name = |d: &std::rc::Rc<dyn gpui::PlatformDisplay>| {
        d.uuid().map_or(String::new(), |id| id.to_string())
    };
    cx.displays()
        .iter()
        .map(|d| (name(d), d.bounds()))
        .collect()
}

/// Where a window is now. What the system does not tell stays as it was.
fn place_of(window: &Window, old: Place, cx: &App) -> Place {
    let mut new = old;
    new.full = window.is_fullscreen();
    let monitor = window.display(cx).and_then(|d| d.uuid().ok());
    new.monitor = monitor.map_or(new.monitor, |id| id.to_string());
    let (WindowBounds::Windowed(b) | WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b)) =
        window.window_bounds();
    // X11 tells the size of the screen here, not the one to go back to.
    if !new.full && b.size.width > px(0.0) {
        (new.x, new.y) = (b.origin.x.into(), b.origin.y.into());
        (new.width, new.height) = (b.size.width.into(), b.size.height.into());
    }
    new
}

/// Size of the main window at the first start.
const USUAL: (f32, f32) = (1440.0, 900.0);

/// Where the main window opens: where it was, if that is still on a monitor, or in the middle.
pub fn main_window(kept: Option<&Place>, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let middle = |width: f32, height: f32| Bounds::centered(None, size(px(width), px(height)), cx);
    let Some(place) = kept else {
        return (WindowBounds::Windowed(middle(USUAL.0, USUAL.1)), None);
    };
    let bounds = Bounds {
        origin: point(px(place.x), px(place.y)),
        size: size(px(place.width), px(place.height)),
    };
    // Its title has to be within reach.
    let title = point(bounds.center().x, bounds.origin.y + px(10.0));
    let display = cx
        .displays()
        .into_iter()
        .find(|d| d.bounds().contains(&title));
    let bounds = match display {
        Some(_) => bounds,
        None => middle(place.width, place.height),
    };
    let bounds = if place.full {
        WindowBounds::Fullscreen(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    (bounds, display.map(|d| d.id()))
}

impl Station {
    /// Whether the part is missing in its screen because it has a window.
    pub fn is_out(&self, module: Module) -> bool {
        self.config.windows.contains_key(&module.key())
    }

    /// Whether there is anything to show. A radio must be connected.
    pub fn exists(&self, module: Module) -> bool {
        match module {
            Module::Radio(device) => self.radio(device).is_some(),
            _ => true,
        }
    }

    pub fn window_title(&self, module: Module) -> String {
        match module {
            Module::Radio(device) => self
                .radio(device)
                .map_or_else(|| module.title().into(), |r| r.name().to_string()),
            _ => module.title().into(),
        }
    }

    /// Gives the part its own window. It opens a moment later, see [`Station::arrange_windows`].
    pub fn take_out(&mut self, module: Module) {
        if self.is_out(module) {
            return;
        }
        let (width, height) = module.usual();
        // Not exactly above each other.
        let step = 40.0 * (self.config.windows.len() % 8 + 1) as f32;
        let place = Place {
            x: step,
            y: step,
            width,
            height,
            full: false,
            monitor: String::new(),
        };
        self.config.windows.insert(module.key(), place);
        if module == Module::Radio(self.maximized.unwrap_or(usize::MAX)) {
            self.maximized = None;
        }
        self.menu = None;
        self.hint = None;
        self.save();
    }

    pub fn put_back(&mut self, module: Module) {
        self.config.windows.remove(&module.key());
        if self.front == Some(module) {
            self.touched(None);
        }
        self.save();
    }

    /// Opens the window again in another place.
    pub fn place_window(&mut self, module: Module, full: bool, monitor: Option<String>) {
        self.take_out(module);
        if let Some(place) = self.config.windows.get_mut(&module.key()) {
            place.full = full;
            if let Some(monitor) = monitor {
                place.monitor = monitor;
            }
        }
        self.again.insert(module);
        self.save();
    }

    /// Opens and closes windows until they are those in the settings.
    pub fn arrange_windows(&mut self, cx: &mut Context<Self>) {
        // A second window would cover the whole screen of an iPad, without a way back.
        if cfg!(target_os = "ios") {
            if !self.config.windows.is_empty() {
                self.config.windows.clear();
                self.again.clear();
                self.touched(None);
                self.save();
                self.notice = Some(("There is room for one window only here".into(), self.ticks));
            }
            return;
        }
        let wanted: Vec<Module> = self
            .config
            .windows
            .keys()
            .filter_map(|key| Module::from_key(key))
            .filter(|m| self.exists(*m))
            .collect();
        let again = std::mem::take(&mut self.again);
        let (mut closing, mut kept) = (Vec::new(), std::collections::HashMap::new());
        for (module, opened) in self.windows.drain() {
            match opened {
                Opened::Window(handle) if !wanted.contains(&module) || again.contains(&module) => {
                    closing.push(handle)
                }
                opened => {
                    if matches!(opened, Opened::Soon) && again.contains(&module) {
                        self.again.insert(module);
                    }
                    kept.insert(module, opened);
                }
            }
        }
        self.windows = kept;
        for handle in closing {
            // Fails if the window was closed by hand.
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        for module in wanted {
            if !self.windows.contains_key(&module) {
                self.windows.insert(module, Opened::Soon);
                self.open(module, cx);
            }
        }
    }

    fn open(&self, module: Module, cx: &mut Context<Self>) {
        let place = self.config.windows[&module.key()].clone();
        let bounds = Bounds {
            origin: point(px(place.x), px(place.y)),
            size: size(px(place.width), px(place.height)),
        };
        let display = cx.displays().into_iter().find(|d| {
            d.uuid()
                .is_ok_and(|id| !place.monitor.is_empty() && id.to_string() == place.monitor)
        });
        let options = WindowOptions {
            window_bounds: Some(if place.full {
                WindowBounds::Fullscreen(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            }),
            display_id: display.map(|d| d.id()),
            window_min_size: Some(size(px(240.0), px(160.0))),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("{} - Perfect SDR", self.window_title(module)).into()),
                ..Default::default()
            }),
            app_id: Some("perfect-sdr".into()),
            icon: app_icon(),
            ..Default::default()
        };
        let station = cx.entity();
        let opening = cx.open_window(options, move |window, cx| {
            cx.new(|cx| PartWindow::new(station, module, window, cx))
        });
        cx.spawn(async move |this, cx| {
            let result = opening.await;
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(handle) => {
                        s.windows.insert(module, Opened::Window(handle));
                    }
                    Err(e) => {
                        s.windows.remove(&module);
                        s.put_back(module);
                        s.complain("app", format!("Cannot open a window: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The window that was clicked last has the menus. Those of another one close.
    pub fn touched(&mut self, module: Option<Module>) {
        if module.is_none() {
            // Somebody uses it the way it is.
            self.opens_full = false;
        }
        if self.front != module {
            self.front = module;
            self.menu = None;
            self.hint = None;
            self.popup = None;
        }
    }

    /// Runs something while sizes are those of another window.
    pub fn within<T>(
        &mut self,
        inside: Inside,
        window: &Window,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let area = window.viewport_size();
        self.within_area(inside, (f32::from(area.width), f32::from(area.height)), run)
    }

    /// The same for a part that has this much room.
    pub fn within_area<T>(
        &mut self,
        inside: Inside,
        area: (f32, f32),
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let main = std::mem::replace(&mut self.window, area);
        self.inside = Some(inside);
        let result = self.at(At::On(inside.module.screen()), run);
        self.inside = None;
        self.window = main;
        result
    }

    /// Width or height a part has in its own window.
    pub fn extent_inside(&self, part: Part) -> Option<f32> {
        let inside = self.inside.filter(|i| Module::at(part) == Some(i.module))?;
        let (w, h) = self.window;
        let h = if inside.bare { h } else { h - BAR };
        Some(match part {
            Part::Receivers | Part::Map | Part::ContactMap => h,
            // It can be scrolled.
            Part::Picture | Part::Card if phone() && h > w => w,
            // As large as they fit with what is below the picture.
            Part::Picture => ((h - 250.0) / 0.775 + 24.0).clamp(320.0, w.max(320.0)),
            Part::Card => ((h - 170.0) / 0.643 + 24.0).clamp(320.0, w.max(320.0)),
            _ => w,
        })
    }

    /// Notes where the window is, to open it there the next time.
    fn note_window(&mut self, module: Module, window: &Window, cx: &App) {
        // Its place was just changed, and the window is about to go there.
        if self.again.contains(&module) {
            return;
        }
        if let Some(place) = self.config.windows.get_mut(&module.key()) {
            *place = place_of(window, place.clone(), cx);
        }
    }

    /// The same for the main window.
    pub fn note_main_window(&mut self, window: &Window, cx: &App) {
        let old = self.config.main.take().unwrap_or(Place {
            x: 0.0,
            y: 0.0,
            width: USUAL.0,
            height: USUAL.1,
            full: false,
            monitor: String::new(),
        });
        if self.opens_full && !window.is_fullscreen() {
            self.config.main = Some(old);
            return;
        }
        self.opens_full = false;
        self.config.main = Some(place_of(window, old, cx));
    }

    fn part_window(
        &mut self,
        inside: Inside,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let module = inside.module;
        self.note_window(module, window, cx);
        self.take_picture(Some(module));
        set_phone(false);
        let (content, choice) = self.within(inside, window, |s| {
            let choice = !inside.bare && module.follows_receiver();
            let choice = choice.then(|| s.receiver_choice(cx));
            (s.part_content(module, cx), choice)
        });
        let menus = self.front == Some(module);
        let search = self.search_window(menus, window, cx);
        div()
            .id("part window")
            .track_focus(focus)
            .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, _, _| {
                this.touched(Some(module));
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let menu = this.menu.is_some() || this.hint.is_some() || this.search.is_open();
                if menu || !screen_key(event, window) {
                    this.at(At::On(module.screen()), |s| s.key(event, cx));
                }
            }))
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    this.within(inside, window, |s| s.moved(event, cx));
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.released()),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(hue().panel))
            .text_color(rgb(hue().text))
            .font_family(theme().font.clone())
            .text_size(px(normal()))
            .line_height(px(18.0))
            .when(!inside.bare, |d| {
                d.child(self.window_bar(module, window.is_fullscreen(), cx))
                    .children(choice.map(|c| row().flex_none().h(px(30.0)).child(c)))
            })
            .child(
                row()
                    .items_stretch()
                    .justify_center()
                    .flex_1()
                    .min_h_0()
                    .child(content),
            )
            .children(
                self.menu
                    .filter(|_| menus)
                    .map(|menu| self.context_menu(menu, window, cx)),
            )
            .children(
                self.hint
                    .filter(|_| menus)
                    .map(|hint| self.explanation(hint, window, cx)),
            )
            .children(search)
            .into_any_element()
    }

    pub fn part_content(&mut self, module: Module, cx: &mut Context<Self>) -> AnyElement {
        match module {
            Module::Radio(device) => match self.radio(device) {
                Some(radio) => self.pane(radio, true, cx).into_any_element(),
                None => dim("Not connected").into_any_element(),
            },
            Module::Controls => self.controls(cx).into_any_element(),
            Module::Receivers => self.table(cx).flex_1().into_any_element(),
            Module::Memories => self.memory_list(cx).into_any_element(),
            Module::Map => self.live_map(cx).flex_1().min_w_0().into_any_element(),
            Module::Frequencies => self.frequencies(cx).into_any_element(),
            Module::Passes => self.selected_pass(cx).into_any_element(),
            Module::Picture => self.sstv(cx).into_any_element(),
            Module::Transmit => self.transmit(cx).into_any_element(),
            Module::Card => {
                let width = px(self.extent(Part::Card));
                let card = self.contact_card(cx);
                column().w(width).child(card).into_any_element()
            }
            Module::ContactMap => self.contact_map(cx).flex_1().min_w_0().into_any_element(),
            Module::PropagationMap => self.propagation_map(cx).into_any_element(),
            Module::Bands => self.band_table(cx).flex_1().into_any_element(),
            Module::Broadcast => self.broadcast_bands(cx).into_any_element(),
            Module::Magnetic => self.magnetic_field(cx).flex_1().into_any_element(),
            Module::Beacons => self.beacon_table(cx).into_any_element(),
            Module::Panorama => self.panorama(cx).into_any_element(),
            Module::Found => self.found_table(cx).flex_1().into_any_element(),
            Module::ScanControls => self.scan_controls(cx).flex_1().into_any_element(),
            Module::CloseUp => self.close_up(cx).into_any_element(),
            Module::Beacon => self.beacon_box(cx).into_any_element(),
            Module::Dish => self.dish_box(cx).into_any_element(),
            Module::Talk => self.talk(cx).into_any_element(),
        }
    }

    fn window_bar(&self, module: Module, full: bool, cx: &mut Context<Self>) -> Div {
        row()
            .flex_none()
            .h(px(BAR))
            .gap(px(5.0))
            .px(px(6.0))
            .bg(rgb(hue().header))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(bold(self.window_title(module)).pl(px(4.0)))
            .child(
                div().flex_1().min_w_0().truncate().pl(px(8.0)).children(
                    self.notice
                        .as_ref()
                        .map(|n| SharedString::from(n.0.clone())),
                ),
            )
            .child(
                button(
                    "full",
                    if full {
                        "Leave full screen"
                    } else {
                        "Full screen"
                    },
                    false,
                )
                .h(px(23.0))
                .on_click(|_, window, _| window.toggle_fullscreen()),
            )
            .child(
                button("back", "Put back", false)
                    .h(px(23.0))
                    .on_click(Self::act(cx, move |s| s.put_back(module))),
            )
    }

    /// The small button on a part that gives it its own window. The window itself has "Put back" instead.
    pub fn out_button(&self, module: Module, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        (self.inside.is_none() && !self.tablet.on).then(|| {
            div()
                .id(SharedString::from(format!("out {}", module.key())))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(24.0))
                .h(px(20.0))
                .rounded(px(theme().radius))
                .cursor_pointer()
                .bg(rgb(hue().button))
                .hover(|d| d.bg(rgb(hue().button_hover)))
                .child(icon("own", 14.0, hue().text))
                .on_click(Self::act(cx, move |s| s.take_out(module)))
        })
    }

    /// What is left in a screen when its part is somewhere else.
    pub fn away(&self, modules: Vec<Module>, cx: &mut Context<Self>) -> Div {
        column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .bg(rgb(hue().panel))
            .child(dim("Shown in another window"))
            .child(
                button("put back", "Put back", false).on_click(Self::act(cx, move |s| {
                    modules.iter().for_each(|m| s.put_back(*m))
                })),
            )
    }

    fn parts(&self) -> &'static [Module] {
        match self.shows_qo100() {
            true => &Module::QO100,
            false => Module::of(self.screen),
        }
    }

    /// The parts that can have a window right now, those of the present screen first.
    pub fn modules(&self) -> Vec<Module> {
        let radios = self.radios.iter().map(|r| Module::Radio(r.device));
        let own = self.parts();
        let others = Module::BOXES.into_iter().filter(|m| !own.contains(m));
        radios.chain(own.iter().copied()).chain(others).collect()
    }

    /// The tab "Windows": a button for each part of the screen.
    pub fn put_all_back(&mut self) {
        let out: Vec<_> = self
            .modules()
            .into_iter()
            .filter(|m| self.is_out(*m))
            .collect();
        if out.is_empty() {
            self.say("Everything is in the main window already");
        }
        out.into_iter().for_each(|m| self.put_back(m));
    }

    pub fn windows_ribbon(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let own = self.parts();
        let buttons: Vec<_> = self
            .modules()
            .into_iter()
            .filter(|m| own.contains(m) || matches!(m, Module::Radio(_)))
            .map(|m| {
                let color = match m {
                    Module::Radio(device) => self.radio(device).map_or(hue().text, |r| r.color()),
                    _ => hue().text,
                };
                let out = self.is_out(m);
                let name = match out {
                    true => format!("Put back {}", self.window_title(m)),
                    false => format!("{} in its own window", self.window_title(m)),
                };
                self.large(
                    m.key(),
                    icon(m.icon(), 21.0, color).into_any_element(),
                    self.window_title(m),
                    out,
                )
                .on_click(self.does(
                    cx,
                    name,
                    "In its own window",
                    Kind::Do,
                    move |s| {
                        if out { s.put_back(m) } else { s.take_out(m) }
                    },
                ))
            })
            .collect();
        let line =
            |buttons: Vec<Stateful<Div>>| row().items_stretch().gap(px(2.0)).children(buttons);
        let buttons = self.group("In its own window", line(buttons), cx);
        let all = self.large(
            "all back",
            icon("grid", 21.0, hue().text).into_any_element(),
            "Put all back",
            false,
        );
        let all = all.on_click(self.does(cx, "Put all back", "", Kind::Do, Self::put_all_back));
        let all = self.group("All windows", line(vec![all]), cx);
        let full = self.large(
            "main full",
            icon("full", 21.0, hue().text).into_any_element(),
            "Full screen",
            false,
        );
        let full = full.on_click(self.does(cx, "Full screen", "", Kind::Do, |s| {
            s.search.full_screen = true
        }));
        vec![
            buttons,
            all,
            self.group("This window, F11", line(vec![full]), cx),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_again() {
        let radios = (0..DEVICES.len()).map(Module::Radio);
        for module in Module::BOXES.into_iter().chain(radios) {
            assert_eq!(Module::from_key(&module.key()), Some(module));
        }
        assert_eq!(Module::from_key("radio 99"), None);
        assert_eq!(Module::from_key("radio"), None);
        let all = Screen::ALL.into_iter().flat_map(Module::of);
        let all = all.chain(&Module::QO100);
        assert_eq!(all.count(), Module::BOXES.len());
    }
}
