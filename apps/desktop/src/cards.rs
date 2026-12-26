// SPDX-License-Identifier: MPL-2.0

//! The QSL cards on the screen, and what the card editor does with a design. How a card is drawn is in `card.rs`, how the
//! editor looks in `tablet/card_editor.rs`.

mod share;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, Div, ImageSource, KeyDownEvent, Pixels, Point, RenderImage, div,
    img, prelude::*, px, rgb,
};
use image::{Frame, RgbaImage};

use crate::borders::Part as Border;
use crate::card::{self, Align, Area, Art, Design, Facts, Kind, Part, SIZE, Shape, Text};
use crate::records::{Ask, Contact};
use crate::station::*;
use crate::themes;

/// The option with the name of the design.
pub const DESIGN: &str = "Card design";
/// What is typed in the editor. It is in the design, not in the settings.
pub const NAME: &str = "Name of the card design";
pub const WORDS: &str = "Text on the card";
pub const COLOR: &str = "Color on the card";
pub const TYPED: [&str; 3] = [NAME, WORDS, COLOR];
/// The own station on the card, beside callsign and grid locator, with an example.
pub const OWN: [(&str, &str, &str); 4] = [
    ("Operator name", "my_name", "Deniz"),
    ("City and country", "my_place", "Istanbul, Turkey"),
    ("Power on cards", "my_power", "100 W"),
    ("Antenna on cards", "my_antenna", "Dipole"),
];

/// So many steps can be taken back.
const STEPS: usize = 200;
/// Pictures of cards that are kept, those that were shown last.
const KEPT: usize = 32;
/// Distance in units of the card at which something that is moved jumps to a line.
const NEAR: f32 = 9.0;
/// Free edge that the designs keep.
const EDGE: f32 = 60.0;

/// The largest picture that is read; larger ones are hardly photos.
const LARGEST: u64 = 100 << 20;

type Places = Rc<Vec<Option<Area>>>;

/// The picture of one card. An older one stays until the new one is drawn.
struct Slot {
    /// The design can be renamed while its picture is drawn.
    id: u64,
    name: String,
    dots: u32,
    wanted: (Arc<Design>, Facts),
    drawn: Option<(Arc<Design>, Facts)>,
    busy: bool,
    image: Option<Arc<RenderImage>>,
    places: Places,
    /// Counts up, the highest was shown last.
    used: u64,
}

impl Slot {
    fn is_current(&self) -> bool {
        self.drawn.as_ref().is_some_and(|(design, facts)| {
            Arc::ptr_eq(design, &self.wanted.0) && *facts == self.wanted.1
        })
    }
}

/// What is held in the editor.
#[derive(Clone)]
struct Grab {
    /// Where it was taken, in units of the card.
    from: (f32, f32),
    /// How it was then.
    part: Part,
    area: Area,
    resizes: bool,
}

#[derive(Default)]
pub struct Cards {
    /// The editor fills the window.
    pub open: bool,
    /// Place of the selected part in the design.
    pub selected: Option<usize>,
    /// Which color of the selected part, or of the card, is being changed.
    pub paint: usize,
    /// The page beside the card on a phone.
    pub page: usize,
    /// Where the card is in the window.
    pub area: Rc<Cell<Bounds<Pixels>>>,
    /// Lines that what is moved keeps to at the moment.
    pub guides: (Option<f32>, Option<f32>),
    /// Asks for a new picture for this part, or for one more part.
    pub picture_for: Option<usize>,
    /// Opens the folder with the own designs.
    pub open_folder: bool,
    grab: Option<Grab>,
    undo: Vec<Arc<Design>>,
    redo: Vec<Arc<Design>>,
    /// What changed last, so that typing a word is one step.
    step: Option<(&'static str, Option<usize>)>,
    /// The design has to be written to its file.
    unsaved: bool,
    /// The designs here and on the other devices may differ.
    pub changed: bool,
    /// Contacts whose cards are chosen to do something with all of them.
    pub ticked: BTreeSet<String>,
    slots: RefCell<Vec<Slot>>,
    count: Cell<u64>,
}

fn upper_first(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_uppercase().collect::<String>());
    first.unwrap_or_default() + letters.as_str()
}

/// A contact to show the designs with while the logbook is empty.
pub fn example() -> Contact {
    Contact {
        date: "2026-12-25".into(),
        time: "16:52".into(),
        call: "Q1ABC".into(),
        grid: "JO40".into(),
        band: "2 m".into(),
        mhz: "145.950".into(),
        mode: "FM".into(),
        sent: "59".into(),
        ..Contact::default()
    }
}

/// The names of the colors of a part, with the colors.
pub fn paints(design: &Design, selected: Option<usize>) -> Vec<(&'static str, u32)> {
    let Some(part) = selected.and_then(|i| design.parts.get(i)) else {
        return vec![("Background", design.background)];
    };
    match &part.kind {
        Kind::Text(t) => std::iter::once(("Text", t.color))
            .chain(t.outline.map(|o| ("Shadow", o)))
            .collect(),
        Kind::Box(b) => vec![("Color", b.color)],
        Kind::Picture(_) => Vec::new(),
        Kind::Art(art, colors) => {
            let names: &[&str] = match art {
                Art::Map => &["Path", "Land", "Sea", "Lines"],
                Art::Morse => &["Code", "Letters"],
                Art::Earth => &["In sight", "Land", "Stations", "Earth"],
            };
            names.iter().copied().zip(colors.iter().copied()).collect()
        }
    }
}

/// What a part is called in the list of parts.
pub fn part_name(part: &Part) -> String {
    match &part.kind {
        Kind::Text(t) => {
            let mut text = t.text.clone();
            for (field, name) in card::FIELDS {
                text = text.replace(&format!("{{{field}}}"), name);
            }
            text
        }
        Kind::Box(b) if b.line.is_some() => "Frame".into(),
        Kind::Box(_) if part.size.0.min(part.size.1) < 12.0 => "Line".into(),
        Kind::Box(_) => "Area".into(),
        Kind::Picture(_) => "Picture".into(),
        Kind::Art(Art::Map, _) => "World map".into(),
        Kind::Art(Art::Morse, _) => "Callsign in Morse code".into(),
        Kind::Art(Art::Earth, _) => "Earth with satellite".into(),
    }
}

impl Station {
    // On the screen

    pub fn card_design(&self) -> Arc<Design> {
        card::find(self.option(DESIGN))
    }

    /// What the card for this contact says.
    pub fn card_facts(&self, c: &Contact) -> Facts {
        let own = self.station_of(c);
        let call = own.call().to_uppercase();
        let call = if call.is_empty() { "YOURCALL" } else { &call };
        let mut fields = vec![
            ("my_callsign", call.to_string()),
            ("my_locator", own.grid().to_string()),
        ];
        fields.extend(OWN.map(|(name, field, _)| {
            // The name is that of the person, whatever the callsign.
            let text = match name == OWN[0].0 {
                true => self.text(name).trim(),
                false => own.get(name),
            };
            (field, text.to_string())
        }));
        Facts::new(c, &fields, self.home_of(c))
    }

    /// The contact that the editor and the settings show.
    pub fn card_contact(&self) -> Contact {
        let chosen = self.contacts.get(self.contact).or(self.contacts.first());
        chosen.cloned().unwrap_or_else(example)
    }

    pub fn card_picture(&self, c: &Contact) -> Div {
        let width = self.extent(Border::Card) - 24.0;
        self.card_in(&self.card_design(), width, c)
    }

    /// The card in this design, so many pixels wide.
    pub fn card_in(&self, design: &Arc<Design>, width: f32, c: &Contact) -> Div {
        self.card_with(design, width, self.card_facts(c)).0
    }

    /// The card with these facts, and where its parts are.
    pub fn card_with(&self, design: &Arc<Design>, width: f32, facts: Facts) -> (Div, Places) {
        // Twice as many dots as pixels, for screens that have them.
        let dots = ((width * 2.0).round() as u32).clamp(40, 2 * SIZE.0 as u32);
        let cards = &self.cards;
        cards.count.set(cards.count.get() + 1);
        let mut slots = cards.slots.borrow_mut();
        let wanted = (design.clone(), facts);
        let same = |s: &Slot| s.dots == dots && s.name == design.name;
        let index = slots.iter().position(same).unwrap_or_else(|| {
            slots.push(Slot {
                id: cards.count.get(),
                name: design.name.clone(),
                dots,
                wanted: wanted.clone(),
                drawn: None,
                busy: false,
                image: None,
                places: Places::default(),
                used: 0,
            });
            slots.len() - 1
        });
        let slot = &mut slots[index];
        slot.wanted = wanted;
        slot.used = cards.count.get();
        let picture = slot
            .image
            .clone()
            .map(|image| img(ImageSource::Render(image)).size_full());
        let frame = div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px((width * SIZE.1 / SIZE.0).round()))
            .overflow_hidden()
            .bg(rgb(design.background))
            .children(picture);
        (frame, slot.places.clone())
    }

    /// Draws what the screen asked for, beside the window. Runs all the time.
    pub fn follow_cards(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.cards.open_folder)
            && let Some(folder) = card::folder()
        {
            match std::fs::create_dir_all(&folder) {
                Ok(()) => crate::files::show(&folder, cx),
                Err(e) => self.complain("files", format!("{}: {e}", folder.display())),
            }
        }
        if self.cards.grab.is_none() && self.ticks.is_multiple_of(40) {
            self.save_design();
        }
        let mut slots = self.cards.slots.borrow_mut();
        if slots.len() > KEPT.max(2 * card::designs().len()) {
            let oldest = slots.iter().enumerate().filter(|s| !s.1.busy);
            if let Some((i, _)) = oldest.min_by_key(|s| s.1.used) {
                let old = slots.swap_remove(i);
                if let Some(image) = old.image {
                    cx.drop_image(image, None);
                }
            }
        }
        for slot in slots.iter_mut().filter(|s| !s.busy && !s.is_current()) {
            slot.busy = true;
            let (id, dots) = (slot.id, slot.dots);
            let (design, facts) = slot.wanted.clone();
            let work = cx.background_executor().spawn(async move {
                let drawn = design.draw(&facts, dots);
                (drawn, design, facts)
            });
            cx.spawn(async move |this, cx| {
                let (drawn, design, facts) = work.await;
                let _ = this.update(cx, |this, cx| {
                    let mut slots = this.cards.slots.borrow_mut();
                    let slot = slots.iter_mut().find(|s| s.id == id);
                    let Some(slot) = slot else { return };
                    slot.busy = false;
                    slot.drawn = Some((design, facts));
                    match drawn {
                        Ok(drawn) => {
                            let (w, h) = (drawn.pixels.width(), drawn.pixels.height());
                            let mut pixels = drawn.pixels.take();
                            // GPUI wants blue first.
                            pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
                            let image = RgbaImage::from_raw(w, h, pixels);
                            let image =
                                image.map(|i| Arc::new(RenderImage::new(vec![Frame::new(i)])));
                            if let Some(old) = std::mem::replace(&mut slot.image, image) {
                                cx.drop_image(old, None);
                            }
                            slot.places = Rc::new(drawn.places);
                        }
                        Err(e) => log::warn!(target: "card", "{}: {e}", slot.name),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // Designs

    pub fn choose_card(&mut self, name: &str) {
        self.set_option(DESIGN, themes::keep(name));
    }

    /// Another design is about to be used.
    pub fn leave_design(&mut self) {
        self.save_design();
        let cards = &mut self.cards;
        (cards.selected, cards.step, cards.paint) = (None, None, 0);
        cards.undo.clear();
        cards.redo.clear();
    }

    pub fn open_card_editor(&mut self) {
        self.cards.open = true;
        self.cards.changed = true;
        self.cards.selected = None;
        self.cards.paint = 0;
        self.tablet.close();
        self.popup = None;
        self.menu = None;
        self.dialog = None;
        // Files that were changed or added by hand. Problems are told, the others can be used.
        if let Some(first) = self.reload_cards().first() {
            self.say(format!("Card design {first}"));
        }
        self.fill_card_fields();
    }

    pub fn close_card_editor(&mut self) {
        self.save_design();
        self.cards.open = false;
        self.cards.selected = None;
        self.cards.grab = None;
        self.editing = None;
    }

    pub fn reload_cards(&mut self) -> Vec<String> {
        self.save_design();
        let before = card::designs();
        let problems = card::reload();
        // What did not change keeps its pictures.
        for old in before {
            if *card::find(&old.name) == *old {
                card::put(&old.name.clone(), old);
            }
        }
        for problem in &problems {
            log::warn!(target: "card", "{problem}");
        }
        problems
    }

    /// Writes an own design that was changed to its file.
    pub fn save_design(&mut self) {
        if !std::mem::take(&mut self.cards.unsaved) {
            return;
        }
        self.cards.changed = true;
        if let Err(e) = self.write_design(Design::clone(&self.card_design())) {
            self.complain("files", e);
        }
    }

    fn write_design(&mut self, mut design: Design) -> Result<(), String> {
        let folder = card::folder().ok_or("There is no home folder")?;
        let before = design.path.clone();
        design.save(&folder)?;
        if design.path != before {
            card::put(&design.name.clone(), Arc::new(design));
        }
        Ok(())
    }

    /// Takes a new or changed design, for example from an assistant, and uses it.
    pub fn take_design(&mut self, mut design: Design) -> Result<(), String> {
        if design.is_built_in() {
            return Err(format!(
                "{} comes with the app and stays as it is. Give the design another name",
                design.name
            ));
        }
        self.save_design();
        let old = card::designs().into_iter().find(|d| d.name == design.name);
        design.path = old.and_then(|d| d.path.clone());
        design.save(&card::folder().ok_or("There is no home folder")?)?;
        let name = design.name.clone();
        card::put(&name, Arc::new(design));
        self.cards.changed = true;
        self.choose_card(&name);
        Ok(())
    }

    fn free_name(wanted: &str) -> String {
        let designs = card::designs();
        // Two names can have the same file.
        let file = |name: &str| crate::files::clean(name).to_lowercase();
        let free = |name: &String| designs.iter().all(|d| file(&d.name) != file(name));
        let numbered = (2..).map(|n| format!("{wanted} {n}"));
        std::iter::once(wanted.to_string())
            .chain(numbered)
            .find(free)
            .expect("there is always a next number")
    }

    /// The name for an own copy of this design.
    fn copy_name(design: &Design) -> String {
        match design.is_built_in() {
            true => Self::free_name(&format!("My {}", design.name.to_lowercase())),
            false => Self::free_name(&design.name),
        }
    }

    /// Makes an own copy of the chosen design.
    pub fn copy_design(&mut self) {
        let mut design = Design::clone(&self.card_design());
        design.name = Self::copy_name(&design);
        design.path = None;
        let result = self.take_design(design);
        if let Err(e) = result {
            self.say(e);
        }
    }

    pub fn rename_design(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        let mut design = Design::clone(&self.card_design());
        if design.name == name {
            return Ok(());
        }
        card::check_name(name).map_err(|e| upper_first(&e))?;
        if design.is_built_in() {
            return Err("A design that comes with the app keeps its name".into());
        }
        let old = std::mem::replace(&mut design.name, name.to_string());
        // Only capital letters may differ from the old name.
        if name.to_lowercase() != old.to_lowercase() && Self::free_name(name) != name {
            return Err(format!("There is already a card design named {name}"));
        }
        design.save(&card::folder().ok_or("There is no home folder")?)?;
        self.cards.unsaved = false;
        card::put(&old, Arc::new(design));
        if share::key(&old) != share::key(name) {
            self.forget_design(&old);
        }
        self.cards.changed = true;
        self.rename_pictures(&old, name);
        self.options.insert(DESIGN, themes::keep(name));
        self.unsaved = true;
        Ok(())
    }

    pub fn ask_delete_design(&mut self) {
        let design = self.card_design();
        if !design.is_built_in() {
            self.ask(Ask::DeleteCardDesign(design.name.clone()));
        }
    }

    pub fn delete_design(&mut self, name: &str) -> Result<String, String> {
        let designs = card::designs();
        let design = designs.iter().find(|d| d.name == name);
        let design = design.ok_or(format!("There is no card design named {name}"))?;
        if design.is_built_in() {
            return Err("A design that comes with the app cannot be deleted".into());
        }
        if self.card_design().name == name {
            self.cards.unsaved = false;
            self.choose_card(&designs[0].name);
        }
        if let Some(path) = &design.path {
            std::fs::remove_file(path).map_err(|e| format!("Cannot delete {name}: {e}"))?;
        }
        card::remove(name);
        self.forget_design(name);
        Ok(format!("{name} is deleted"))
    }

    // Changing the design

    /// Changes the chosen design. One that comes with the app is copied first. `what` names the kind of change: the same
    /// one again belongs to the same step.
    fn change_design(&mut self, what: &'static str, change: impl FnOnce(&mut Design)) {
        let old = self.card_design();
        let mut new = Design::clone(&old);
        change(&mut new);
        if new == *old {
            return;
        }
        let goes_on = ["drag", "words", "color", "keys"].contains(&what);
        let step = goes_on.then_some((what, self.cards.selected));
        if step.is_none() || self.cards.step != step {
            self.cards.undo.push(old.clone());
            if self.cards.undo.len() > STEPS {
                self.cards.undo.remove(0);
            }
        }
        self.cards.step = step;
        self.cards.redo.clear();
        self.put_design(new);
    }

    /// The pictures of a design go on with its new name, so that nothing flickers.
    fn rename_pictures(&mut self, old: &str, new: &str) {
        for slot in self.cards.slots.get_mut().iter_mut() {
            if slot.name == old {
                slot.name = new.into();
            }
        }
    }

    fn put_design(&mut self, mut new: Design) {
        if new.is_built_in() {
            let old = new.name.clone();
            new.name = Self::copy_name(&new);
            self.rename_pictures(&old, &new.name);
            new.path = None;
            self.texts.insert(NAME, new.name.clone());
            self.options.insert(DESIGN, themes::keep(&new.name));
            self.unsaved = true;
        }
        card::put(&new.name.clone(), Arc::new(new));
        self.cards.unsaved = true;
    }

    fn change_part(&mut self, what: &'static str, change: impl FnOnce(&mut Part)) {
        if let Some(index) = self.cards.selected {
            self.change_design(what, |d| {
                if let Some(part) = d.parts.get_mut(index) {
                    change(part);
                }
            });
        }
    }

    pub fn change_text(&mut self, what: &'static str, change: impl FnOnce(&mut Text)) {
        self.change_part(what, |p| {
            if let Kind::Text(text) = &mut p.kind {
                change(text);
            }
        });
    }

    pub fn change_shape(&mut self, change: impl FnOnce(&mut Shape)) {
        self.change_part("shape", |p| {
            if let Kind::Box(shape) = &mut p.kind {
                change(shape);
            }
        });
    }

    /// Whether something can be taken back, and done again.
    pub fn card_steps(&self) -> (bool, bool) {
        (!self.cards.undo.is_empty(), !self.cards.redo.is_empty())
    }

    /// Takes the last step back, or does it again.
    pub fn step_design(&mut self, back: bool) {
        let cards = &mut self.cards;
        let from = if back {
            &mut cards.undo
        } else {
            &mut cards.redo
        };
        let Some(wanted) = from.pop() else { return };
        let now = self.card_design();
        // The own copy that the first change made stays, and so does its name.
        let mut design = Design::clone(&wanted);
        (design.name, design.path) = (now.name.clone(), now.path.clone());
        let cards = &mut self.cards;
        let to = if back {
            &mut cards.redo
        } else {
            &mut cards.undo
        };
        to.push(now);
        cards.step = None;
        if cards.selected.is_some_and(|i| i >= design.parts.len()) {
            cards.selected = None;
        }
        self.put_design(design);
        self.fill_card_fields();
    }

    pub fn select_part(&mut self, index: Option<usize>) {
        self.cards.selected = index.filter(|i| *i < self.card_design().parts.len());
        self.cards.paint = 0;
        self.cards.step = None;
        self.fill_card_fields();
    }

    pub fn choose_paint(&mut self, index: usize) {
        self.cards.paint = index;
        self.fill_card_fields();
    }

    /// The fields show what is selected.
    pub fn fill_card_fields(&mut self) {
        let design = self.card_design();
        let part = self.cards.selected.and_then(|i| design.parts.get(i));
        let words = match part.map(|p| &p.kind) {
            Some(Kind::Text(t)) => t.text.clone(),
            _ => String::new(),
        };
        let colors = paints(&design, self.cards.selected);
        let color = colors.get(self.cards.paint).or(colors.first());
        self.texts.insert(WORDS, words);
        self.texts.insert(NAME, design.name.clone());
        self.texts
            .insert(COLOR, color.map_or(String::new(), |c| card::hex(c.1)));
        if !TYPED.iter().any(|t| self.editing == Some(*t)) {
            return;
        }
        self.editing = None;
    }

    /// Something was typed into one of the fields of the editor.
    pub fn card_typed(&mut self, field: &str) {
        let text = self.text(field).to_string();
        match field {
            WORDS => self.change_text("words", |t| t.text = text),
            COLOR => {
                if let Some(color) = card::color(&text) {
                    self.paint_card(color);
                }
            }
            _ => {}
        }
    }

    /// The name counts when it is typed to the end.
    pub fn card_name_typed(&mut self) {
        let result = {
            let name = self.text(NAME).to_string();
            self.rename_design(&name)
        };
        self.texts.insert(NAME, self.card_design().name.clone());
        if let Err(e) = result {
            self.say(e);
        }
    }

    fn paint_card(&mut self, color: u32) {
        let index = self.cards.paint;
        if self.cards.selected.is_none() {
            return self.change_design("color", |d| d.background = color);
        }
        self.change_part("color", |p| match &mut p.kind {
            Kind::Text(t) if index == 1 && t.outline.is_some() => t.outline = Some(color),
            Kind::Text(t) => t.color = color,
            Kind::Box(b) => b.color = color,
            Kind::Art(_, colors) => {
                if let Some(old) = colors.get_mut(index) {
                    *old = color;
                }
            }
            Kind::Picture(_) => {}
        });
    }

    pub fn choose_color(&mut self, color: u32) {
        self.paint_card(color);
        self.cards.step = None;
        self.texts.insert(COLOR, card::hex(color));
    }

    /// Writes a field of the contact behind the selected text, or as a text of its own.
    pub fn insert_field(&mut self, field: &'static str) {
        let design = self.card_design();
        let part = self.cards.selected.and_then(|i| design.parts.get(i));
        if !part.is_some_and(Part::is_text) {
            return self.add_text(&format!("{{{field}}}"));
        }
        self.change_text("field", |t| {
            let gap = if t.text.is_empty() || t.text.ends_with(' ') {
                ""
            } else {
                " "
            };
            t.text = format!("{}{gap}{{{field}}}", t.text);
        });
        self.fill_card_fields();
    }

    pub fn add_part(&mut self, part: Part) {
        let index = self.card_design().parts.len();
        self.change_design("add", |d| d.parts.push(part));
        self.select_part(Some(index));
    }

    /// Black or white, whatever can be read on the card.
    fn readable(&self) -> u32 {
        let [_, r, g, b] = self.card_design().background.to_be_bytes();
        let light = 0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b);
        if light > 128.0 { 0x161616 } else { 0xf4f4f4 }
    }

    pub fn add_text(&mut self, text: &str) {
        // It speaks the language of the card.
        let design = self.card_design();
        let font = design.parts.iter().find_map(|p| match &p.kind {
            Kind::Text(t) => Some(t.font.clone()),
            _ => None,
        });
        let text = Text {
            text: text.into(),
            size: 60.0,
            font: font.unwrap_or(card::FONTS[0].0.into()),
            weight: 400,
            italic: false,
            color: self.readable(),
            align: Align::Center,
            spacing: 0.0,
            fit: Some(SIZE.0 - 2.0 * EDGE),
            outline: None,
        };
        self.add_part(Part {
            kind: Kind::Text(text),
            at: (SIZE.0 / 2.0, SIZE.1 / 2.0),
            size: (0.0, 0.0),
            needs: String::new(),
        });
    }

    pub fn add_shape(&mut self, line: Option<f32>, size: (f32, f32)) {
        let shape = Shape {
            color: self.readable(),
            line,
            opacity: 1.0,
            fade: false,
        };
        self.add_part(Part {
            kind: Kind::Box(shape),
            at: ((SIZE.0 - size.0) / 2.0, (SIZE.1 - size.1) / 2.0),
            size,
            needs: String::new(),
        });
    }

    /// Adds a drawing the way the design that comes with the app has it.
    pub fn add_art(&mut self, art: Art) {
        let of_kind = |p: &&Part| matches!(p.kind, Kind::Art(a, _) if a == art);
        let mut parts = card::built_in().iter().flat_map(|d| &d.parts);
        if let Some(part) = parts.find(of_kind) {
            self.add_part(part.clone());
        }
    }

    pub fn delete_part(&mut self) {
        if let Some(index) = self.cards.selected {
            self.change_design("delete", |d| {
                if index < d.parts.len() {
                    d.parts.remove(index);
                }
            });
            self.select_part(None);
        }
    }

    pub fn copy_part(&mut self) {
        let design = self.card_design();
        let part = self.cards.selected.and_then(|i| design.parts.get(i));
        if let Some(mut part) = part.cloned() {
            part.at = (part.at.0 + 30.0, part.at.1 + 30.0);
            self.add_part(part);
        }
    }

    /// Puts the selected part in front of all others, or behind them.
    pub fn order_part(&mut self, front: bool) {
        let Some(index) = self.cards.selected else {
            return;
        };
        let last = self.card_design().parts.len().saturating_sub(1);
        let to = if front { last } else { 0 };
        self.change_design("order", |d| {
            if index < d.parts.len() {
                let part = d.parts.remove(index);
                d.parts.insert(to, part);
            }
        });
        self.select_part(Some(to));
    }

    pub fn move_part(&mut self, x: f32, y: f32) {
        self.change_part("keys", |p| {
            p.at = (p.at.0 + x, p.at.1 + y);
        });
    }

    pub fn scale_part(&mut self, by: f32) {
        self.change_part("scale", |p| p.scale(by));
    }

    /// Changes the side a text keeps to. It stays where it is.
    pub fn align_part(&mut self, align: Align) {
        let Some((x, _, w, _)) = self.selected_area() else {
            return;
        };
        self.change_part("align", |p| {
            if let Kind::Text(t) = &mut p.kind {
                t.align = align;
                p.at.0 = match align {
                    Align::Left => x,
                    Align::Center => x + w / 2.0,
                    Align::Right => x + w,
                };
            }
        });
    }

    /// Puts a picture from a file on the card, or in the place of the one that was selected.
    pub fn use_picture(&mut self, path: &Path) {
        let index = self.cards.picture_for.take();
        let result = read_picture(path).and_then(|file| {
            let (w, h) = image::load_from_memory(&file)
                .map(|i| (i.width() as f32, i.height() as f32))
                .map_err(|e| e.to_string())?;
            Ok((Arc::new(file), w / h))
        });
        let (file, shape) = match result {
            Ok(done) => done,
            Err(e) => return self.say(e),
        };
        let design = self.card_design();
        let old = index.and_then(|i| design.parts.get(i));
        if old.is_some_and(|p| matches!(p.kind, Kind::Picture(_))) {
            self.cards.selected = index;
            return self.change_part("picture", |p| p.kind = Kind::Picture(Some(file)));
        }
        let height = (600.0 / shape).clamp(60.0, 700.0);
        let size = (height * shape, height);
        self.add_part(Part {
            kind: Kind::Picture(Some(file)),
            at: ((SIZE.0 - size.0) / 2.0, (SIZE.1 - size.1) / 2.0),
            size,
            needs: String::new(),
        });
    }

    // With the mouse or a finger

    /// What the editor writes on the card.
    pub fn editor_facts(&self) -> Facts {
        self.card_facts(&self.card_contact()).with_names()
    }

    /// Where the parts are in the editor.
    fn editor_places(&self) -> Places {
        let name = &self.card_design().name;
        let slots = self.cards.slots.borrow();
        let shown = slots.iter().filter(|s| s.name == *name);
        let newest = shown.max_by_key(|s| s.used);
        newest.map_or(Places::default(), |s| s.places.clone())
    }

    /// Where the selected part is, also while it is moved and the picture has not followed yet.
    pub fn selected_area(&self) -> Option<Area> {
        let index = self.cards.selected?;
        let design = self.card_design();
        let part = design.parts.get(index)?;
        if !part.is_text() {
            return Some((part.at.0, part.at.1, part.size.0, part.size.1));
        }
        if let Some(grab) = &self.cards.grab {
            let (x, y, w, h) = grab.area;
            if !grab.resizes {
                let moved = (part.at.0 - grab.part.at.0, part.at.1 - grab.part.at.1);
                return Some((x + moved.0, y + moved.1, w, h));
            }
            if let (Kind::Text(new), Kind::Text(old)) = (&part.kind, &grab.part.kind) {
                let by = new.size / old.size;
                return Some((x, y, w * by, h * by));
            }
        }
        *self.editor_places().get(index)?
    }

    /// A place in the window in units of the card.
    fn on_card(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let area = self.cards.area.get();
        let scale = SIZE.0 / f32::from(area.size.width);
        let moved = position - area.origin;
        scale
            .is_finite()
            .then(|| (f32::from(moved.x) * scale, f32::from(moved.y) * scale))
    }

    /// Selects what is there and holds it. Returns whether there is something.
    pub fn press_card(&mut self, position: Point<Pixels>) -> bool {
        self.editing = None;
        let Some((x, y)) = self.on_card(position) else {
            return false;
        };
        let pixel = SIZE.0 / f32::from(self.cards.area.get().size.width);
        let reach = if crate::theme::touch() { 22.0 } else { 10.0 } * pixel;
        let design = self.card_design();
        let corner = self
            .selected_area()
            .filter(|(l, t, w, h)| (x - l - w).abs() < reach && (y - t - h).abs() < reach);
        let hit = |(i, place): (usize, &Option<Area>)| {
            let (l, t, w, h) = (*place)?;
            // A thin line can be taken from a little beside it.
            let more = (reach / 2.0 - w.min(h) / 2.0).max(0.0);
            let inside = |by: f32| x > l - by && x < l + w + by && y > t - by && y < t + h + by;
            let frame = matches!(
                design.parts.get(i)?.kind,
                Kind::Box(Shape { line: Some(_), .. })
            );
            (inside(more) && !(frame && inside(-reach))).then_some(i)
        };
        let places = self.editor_places();
        let found = match (corner, self.cards.selected) {
            (Some(_), selected) => selected,
            // What is selected stays in the hand, even if something lies over it.
            (None, Some(i)) if places.get(i).is_some_and(|p| hit((i, p)).is_some()) => {
                let top = places.iter().enumerate().filter_map(hit).next_back();
                let small = |i: usize| places[i].map_or(f32::MAX, |p| p.2 * p.3);
                top.filter(|t| small(*t) < small(i)).or(Some(i))
            }
            _ => places.iter().enumerate().filter_map(hit).next_back(),
        };
        if found != self.cards.selected || found.is_none() {
            self.select_part(found);
        }
        let Some(index) = found else { return false };
        let Some(area) = self.selected_area() else {
            return false;
        };
        self.cards.step = None;
        self.cards.grab = Some(Grab {
            from: (x, y),
            part: design.parts[index].clone(),
            area,
            resizes: corner.is_some(),
        });
        self.hold_part();
        true
    }

    /// Lines to which something keeps while it is moved: margins, the middle and the other parts.
    fn lines(&self, index: usize) -> (Vec<f32>, Vec<f32>) {
        let mut x = vec![0.0, EDGE, SIZE.0 / 2.0, SIZE.0 - EDGE, SIZE.0];
        let mut y = vec![0.0, EDGE, SIZE.1 / 2.0, SIZE.1 - EDGE, SIZE.1];
        let design = self.card_design();
        for (i, place) in self.editor_places().iter().enumerate() {
            let (Some((l, t, w, h)), Some(part)) = (place, design.parts.get(i)) else {
                continue;
            };
            if i == index {
                continue;
            }
            x.extend([*l, l + w]);
            match part.is_text() {
                // The line on which the letters stand.
                true => y.push(part.at.1),
                false => y.extend([*t, t + h]),
            }
        }
        (x, y)
    }

    pub fn drag_part(&mut self, position: Point<Pixels>) {
        let (Some(grab), Some(index)) = (self.cards.grab.clone(), self.cards.selected) else {
            return;
        };
        let Some(to) = self.on_card(position) else {
            return;
        };
        let (l, t, w, h) = grab.area;
        let (mut x, mut y) = (to.0 - grab.from.0, to.1 - grab.from.1);
        if grab.resizes {
            let part = grab.part;
            self.cards.guides = (None, None);
            return self.change_part("drag", |p| match &mut p.kind {
                Kind::Text(_) => {
                    let by = (((w + x) / w).max((h + y) / h)).max(0.05);
                    *p = part;
                    let old = match &p.kind {
                        Kind::Text(t) => t.size,
                        _ => 1.0,
                    };
                    p.scale(by);
                    if let Kind::Text(new) = &p.kind {
                        let by = new.size / old;
                        p.at = (l + (p.at.0 - l) * by, t + (p.at.1 - t) * by);
                    }
                }
                _ => p.size = ((w + x).max(4.0), (h + y).max(1.0)),
            });
        }
        // A click that shakes a little moves nothing.
        if self.cards.step.is_none() && x.hypot(y) < 4.0 {
            return;
        }
        let (over, down) = self.lines(index);
        let jump = |lines: &[f32], own: &[f32], moved: f32| {
            let all = lines
                .iter()
                .flat_map(|l| own.iter().map(move |o| (l - o, *l)));
            let near = all.filter(|(by, _)| (by - moved).abs() < NEAR);
            near.min_by(|a, b| (a.0 - moved).abs().total_cmp(&(b.0 - moved).abs()))
        };
        let across = jump(&over, &[l, l + w / 2.0, l + w], x);
        let upright = match grab.part.is_text() {
            true => jump(&down, &[grab.part.at.1], y),
            false => jump(&down, &[t, t + h / 2.0, t + h], y),
        };
        x = across.map_or(x, |a| a.0);
        y = upright.map_or(y, |a| a.0);
        self.cards.guides = (across.map(|a| a.1), upright.map(|a| a.1));
        let at = grab.part.at;
        // It can leave the card, but not get lost.
        let x = x.clamp(20.0 - l - w, SIZE.0 - 20.0 - l);
        let y = y.clamp(20.0 - t - h, SIZE.1 - 20.0 - t);
        self.change_part("drag", |p| p.at = (at.0 + x, at.1 + y));
    }

    pub fn drop_part(&mut self) {
        self.cards.grab = None;
        self.cards.guides = (None, None);
        self.cards.step = None;
    }

    /// The keys in the editor, while nothing is typed.
    pub fn card_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let far = if key.modifiers.shift { 20.0 } else { 2.0 };
        match key.key.as_str() {
            "z" if key.modifiers.secondary(cx) => self.step_design(!key.modifiers.shift),
            "y" if key.modifiers.secondary(cx) => self.step_design(false),
            "d" if key.modifiers.secondary(cx) => self.copy_part(),
            "left" => self.move_part(-far, 0.0),
            "right" => self.move_part(far, 0.0),
            "up" => self.move_part(0.0, -far),
            "down" => self.move_part(0.0, far),
            "delete" | "backspace" => self.delete_part(),
            "escape" if self.cards.selected.is_some() => self.select_part(None),
            "escape" => self.close_card_editor(),
            _ => {}
        }
    }

    /// The card editor in place of the screen.
    pub fn card_editor(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.card_editor_window(cx)
    }
}

/// A picture for a card from a file.
pub fn read_picture(path: &Path) -> Result<Vec<u8>, String> {
    let failed = |e: std::io::Error| format!("Cannot read {}: {e}", path.display());
    if std::fs::metadata(path).map_err(failed)?.len() > LARGEST {
        return Err("The picture is too large".into());
    }
    card::shrink(&std::fs::read(path).map_err(failed)?)
}
