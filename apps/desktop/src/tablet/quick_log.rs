// SPDX-License-Identifier: MPL-2.0

//! The line above the logbook: contacts are typed while talking, one after another, and Enter saves each of them.
//!
//! The frequency is mostly that of another radio, in the hand or on the table, so it is typed once and stays. How the
//! line is read is in the crate `perfect_sdr_logbook`.

use gpui::{Context, Div, Keystroke, Stateful, div, prelude::*, px, rgb};
use perfect_sdr_logbook::{Contact as Entry, Line, band_of, capital_calls, new_id};

use super::*;
use crate::phone::log::{day_words, joined};
use crate::records::Contact;

pub const LINE: &str = "Quick entry";
/// They stay until they are changed, also after a restart. Empty means as the receiver has it.
pub const MHZ: &str = "Quick MHz";
pub const MODE: &str = "Quick mode";
pub const FIELDS: [&str; 3] = [LINE, MHZ, MODE];

/// So many frequencies used before are offered, and so many callsigns.
const RECENT: usize = 4;
const LIKELY: usize = 5;

#[derive(Default)]
pub struct Quick {
    /// When the line was begun, because that is when the contact began.
    since: Option<f64>,
    /// What was added last: the ids and the line.
    last: Option<(Vec<String>, String)>,
    /// Ids of the contacts that are corrected with the line.
    pub(super) fixing: Vec<String>,
    /// The satellite one talks through, until another frequency is chosen.
    satellite: Option<&'static str>,
}

/// The mode most people use on a frequency.
fn usual_mode(hz: f64) -> &'static str {
    match hz {
        hz if hz >= 29.5e6 => "FM",
        hz if hz >= 10e6 || (5.2e6..5.5e6).contains(&hz) => "USB",
        _ => "LSB",
    }
}

fn usual_report(mode: &str) -> &'static str {
    match mode {
        "CW" | "RTTY" | "PSK" | "PSK31" => "599",
        "FT8" | "FT4" | "JS8" => "",
        _ => "59",
    }
}

/// With at least three digits after the point.
fn short(hz: f64) -> String {
    let text = format!("{:.6}", hz / 1e6);
    let least = text.find('.').map_or(text.len(), |p| p + 4);
    let end = text.trim_end_matches('0').len().max(least);
    text[..end].to_string()
}

impl Station {
    /// Whether the frequency of new contacts was typed.
    pub fn quick_by_hand(&self) -> bool {
        !self.text(MHZ).trim().is_empty()
    }

    /// Goes back to the frequency and mode of the receiver.
    pub fn quick_from_receiver(&mut self) {
        self.texts.insert(MHZ, String::new());
        self.texts.insert(MODE, String::new());
        self.tablet.quick.satellite = None;
        self.unsaved = true;
    }

    /// The next contacts are through this satellite, on the frequency of the receiver.
    pub fn quick_through(&mut self, satellite: &'static str) {
        self.quick_from_receiver();
        self.tablet.quick.satellite = Some(satellite);
    }

    fn set_quick_place(&mut self, hz: f64, mode: &str) {
        self.texts.insert(MHZ, short(hz));
        self.texts.insert(MODE, mode.into());
        self.tablet.quick.satellite = None;
        self.unsaved = true;
    }

    fn typed_hz(&self) -> Option<f64> {
        let mhz = self.text(MHZ).trim().replace(',', ".").parse::<f64>().ok();
        mhz.filter(|m| m.is_finite() && *m > 0.0)
            .map(|m| (m * 1e6).round())
    }

    /// Frequency and mode of the next contact.
    fn quick_place(&self) -> Result<(f64, String), String> {
        let mode = self.text(MODE).trim().to_uppercase();
        let (hz, usual) = if self.quick_by_hand() {
            let hz = self.typed_hz();
            let hz = hz.ok_or("The frequency is no number in MHz")?;
            (hz, usual_mode(hz))
        } else {
            let rx = self.receiver();
            let rx = rx.ok_or("Type the frequency first, such as 145.500")?;
            (self.on_air(rx), rx.mode.label())
        };
        Ok(match mode.is_empty() {
            true => (hz, usual.into()),
            false => (hz, mode),
        })
    }

    /// The same with what the line changes.
    fn line_place(&self, line: &Line) -> Result<(f64, String), String> {
        let (hz, mode) = match (line.hz, self.quick_place()) {
            (None, before) => before?,
            (Some(hz), Ok((before, mode))) if usual_mode(before) == usual_mode(hz) => (hz, mode),
            (Some(hz), _) => (hz, usual_mode(hz).into()),
        };
        Ok(match line.mode.is_empty() {
            true => (hz, mode),
            false => (hz, line.mode.clone()),
        })
    }

    /// Earlier contacts with somebody, the newest first, without those that are being corrected.
    fn earlier<'a>(&'a self, call: &'a str) -> impl Iterator<Item = &'a Contact> {
        let fixing = &self.tablet.quick.fixing;
        self.contacts
            .iter()
            .filter(move |c| c.call == call && !fixing.contains(&c.id))
    }

    fn known_as(&self, call: &str, what: fn(&Contact) -> &String) -> String {
        let known = self.earlier(call).map(what).find(|t| !t.is_empty());
        known.cloned().unwrap_or_default()
    }

    fn quick_line(&self) -> Line {
        Line::read(self.text(LINE), |call| self.known_as(call, |c| &c.name))
    }

    /// What is typed of a callsign, as long as nothing comes after it.
    fn begun_call(&self, line: &Line) -> &str {
        let rest = [&line.sent, &line.name, &line.grid, &line.comment];
        let word = self.text(LINE).rsplit([' ', ',']).next();
        word.filter(|w| w.len() >= 2 && rest.iter().all(|r| r.is_empty()))
            .unwrap_or_default()
    }

    /// Callsigns in the logbook that have this in them. Those that begin with it come first.
    fn likely_calls(&self, begun: &str) -> Vec<String> {
        let begun = begun.to_uppercase();
        if begun.is_empty() {
            return Vec::new();
        }
        let (mut first, mut others) = (Vec::new(), Vec::new());
        for call in self.contacts.iter().map(|c| &c.call) {
            let list = match call.find(&begun) {
                Some(0) => &mut first,
                Some(_) => &mut others,
                None => continue,
            };
            if list.len() < LIKELY && !list.contains(call) {
                list.push(call.clone());
            }
        }
        first.append(&mut others);
        // There is nothing to complete.
        if first.contains(&begun) {
            return Vec::new();
        }
        first.truncate(LIKELY);
        first
    }

    fn complete_call(&mut self, call: &str) {
        let line = self.quick_line();
        let begun = self.begun_call(&line).len();
        let text = self.texts.entry(LINE).or_default();
        text.truncate(text.len() - begun);
        text.push_str(call);
        text.push(' ');
    }

    /// Whether this key begins a contact although the line was not chosen. Nobody has time to look for the mouse.
    pub fn quick_begins(&self, key: &Keystroke) -> bool {
        let letter = key
            .key_char
            .as_deref()
            .is_some_and(|t| t.chars().all(char::is_alphanumeric) && !t.is_empty());
        let free = desk() && self.screen == Screen::Logbook && self.tablet.page.is_none();
        let shut = !self.tablet.writing && !self.tablet.contact_map && self.tablet.sheet.is_none();
        let again = key.key == "up" && self.tablet.quick.last.is_some();
        free && shut && (letter && !key.modifiers.alt || again)
    }

    /// A key while one of the three fields is chosen.
    pub fn quick_key(
        &mut self,
        field: &'static str,
        key: &Keystroke,
        paste: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let before = self.typed_hz();
        let mut typed = paste;
        if !key.modifiers.secondary(cx) {
            match key.key.as_str() {
                "enter" if field == LINE => return self.quick_add(),
                "enter" => return self.edit(LINE),
                "tab" if field == LINE => {
                    let line = self.quick_line();
                    let likely = self.likely_calls(self.begun_call(&line));
                    match likely.first() {
                        Some(call) => self.complete_call(call),
                        None => self.edit(MHZ),
                    }
                }
                "tab" => self.edit(if field == MHZ { MODE } else { LINE }),
                "up" if field == LINE => return self.quick_again(),
                "escape" if field != LINE => self.edit(LINE),
                "escape" if self.text(LINE).is_empty() => self.editing = None,
                "escape" => self.quick_clear(),
                "backspace" => _ = self.texts.entry(field).or_default().pop(),
                _ => typed = key.key_char.clone(),
            }
        }
        if let Some(typed) = typed {
            // Somebody may paste several lines.
            let typed = typed.replace(['\n', '\t'], " ");
            let text = self.texts.entry(field).or_default();
            text.extend(typed.chars().filter(|c| !c.is_control()));
            if field == MODE {
                *text = text.to_uppercase();
            } else if field == LINE {
                *text = capital_calls(text);
            }
        }
        if field == LINE {
            let quick = &mut self.tablet.quick;
            match self.texts[LINE].trim().is_empty() {
                true => quick.since = None,
                false => _ = quick.since.get_or_insert_with(now),
            }
        } else if field == MHZ && self.quick_by_hand() {
            self.tablet.quick.satellite = None;
        }
        if field == MHZ
            && let Some(hz) = self.typed_hz()
            && before.is_none_or(|b| usual_mode(b) != usual_mode(hz))
        {
            // FM of the 2 m band is wrong on 40 m.
            self.texts.insert(MODE, String::new());
        }
    }

    fn quick_clear(&mut self) {
        self.texts.insert(LINE, String::new());
        self.tablet.quick.since = None;
        self.tablet.quick.fixing.clear();
    }

    /// Brings back what was added last to correct it.
    fn quick_again(&mut self) {
        // What is being typed is not thrown away.
        if !self.text(LINE).trim().is_empty() {
            return;
        }
        let Some((ids, line)) = self.tablet.quick.last.clone() else {
            return;
        };
        self.tablet.quick.fixing = ids;
        self.texts.insert(LINE, line);
        self.edit(LINE);
    }

    /// Does what the line says: adds the contacts in it, or only changes frequency and mode.
    fn quick_add(&mut self) {
        let line = self.quick_line();
        if !line.wrong.is_empty() {
            return self.say(format!("{} is no callsign", line.wrong));
        }
        let fixing = !self.tablet.quick.fixing.is_empty();
        let place = self.line_place(&line);
        if line.calls.is_empty() {
            if line.hz.is_none() && line.mode.is_empty() || fixing {
                return self.say("Type a callsign first");
            }
            match place {
                Ok((hz, mode)) if line.hz.is_some() || self.quick_by_hand() => {
                    self.set_quick_place(hz, &mode)
                }
                // Only the mode, on the frequency of the receiver.
                Ok((_, mode)) => _ = self.texts.insert(MODE, mode),
                Err(e) => return self.say(e),
            }
            return self.quick_clear();
        }
        let result = place.and_then(|(hz, mode)| {
            let done = self.save_line(&line, hz, &mode)?;
            // For all that follow. A correction is only about that contact.
            if !fixing && line.hz.is_some() {
                self.set_quick_place(hz, &mode);
            } else if !fixing && !line.mode.is_empty() {
                self.texts.insert(MODE, mode);
            }
            Ok(done)
        });
        if self.tell(result) {
            self.quick_clear();
        }
    }

    fn save_line(&mut self, line: &Line, hz: f64, mode: &str) -> Result<String, String> {
        let mut old = self.tablet.quick.fixing.clone().into_iter();
        let fixing = old.len() > 0;
        // Later than now means that it was yesterday.
        let begun = self.tablet.quick.since.unwrap_or_else(now);
        let clock = clock_at(begun);
        let late = line.time > clock[..5].replace(':', "");
        let date = date_at(if late { begun - 86_400.0 } else { begun });
        let through = self.tablet.quick.satellite;
        let through = through.filter(|_| !self.quick_by_hand() && line.hz.is_none());
        let mut ids = Vec::new();
        for call in &line.calls {
            let id = old.next();
            let before = id.as_ref().and_then(|id| self.entry(id));
            let is_new = before.is_none();
            let mut entry = before.unwrap_or_else(|| {
                let mut entry = Entry::default();
                entry.set("QSO_DATE", &date.replace('-', ""));
                entry.set("TIME_ON", &clock.replace(':', ""));
                entry.set("STATION_CALLSIGN", &self.text("Callsign").to_uppercase());
                entry.set("MY_GRIDSQUARE", self.text("Grid locator"));
                entry
            });
            entry.set("CALL", call);
            if !line.time.is_empty() && line.time != entry.time().replace(':', "") {
                entry.set_time(&line.time)?;
            }
            if is_new || line.hz.is_some() {
                entry.set_frequency(hz);
            }
            if is_new || line.hz.is_some() || !line.mode.is_empty() {
                entry.set_mode(mode);
            }
            if let Some(satellite) = through.filter(|_| is_new) {
                entry.set_satellite(satellite);
            }
            let or = |text: &String, usual: String| match text.is_empty() {
                true => usual,
                false => text.clone(),
            };
            // Name and place in the line are those of the first one.
            let own = call == &line.calls[0];
            let typed = |text: &String| if own { text.clone() } else { String::new() };
            let report = usual_report(entry.mode()).to_string();
            for (field, text) in [
                ("RST_SENT", or(&line.sent, report.clone())),
                ("RST_RCVD", or(&line.received, report)),
                (
                    "NAME",
                    or(&typed(&line.name), self.known_as(call, |c| &c.name)),
                ),
                (
                    "GRIDSQUARE",
                    or(&typed(&line.grid), self.known_as(call, |c| &c.grid)),
                ),
                ("COMMENT", line.comment.clone()),
            ] {
                entry.set(field, &text);
            }
            let id = id.unwrap_or_else(new_id);
            self.save_entry(&id, entry)?;
            ids.push(id);
        }
        // A callsign that was taken out of the line again.
        for id in old {
            if self.contact_by_id(&id).is_some() {
                self.delete_contact(&id)?;
            }
        }
        // Not the last one, because the line begins with this one.
        self.contact = self
            .contacts
            .iter()
            .position(|c| c.id == ids[0])
            .unwrap_or(0);
        self.tablet.quick.last = Some((ids, self.text(LINE).trim().to_string()));
        let calls = line.calls.join(", ");
        let are = if line.calls.len() == 1 { "is" } else { "are" };
        Ok(match fixing {
            true => format!("{calls} {are} corrected"),
            false => format!("{calls} {are} saved in the logbook"),
        })
    }

    /// Takes what was typed so far along into the form with all fields.
    pub fn quick_to_form(&mut self) {
        let line = self.quick_line();
        let place = self.line_place(&line);
        self.quick_clear();
        self.clear_form();
        let call = match line.calls.first() {
            Some(call) => call.clone(),
            None => line.wrong.to_uppercase(),
        };
        for (field, text) in [
            ("Call", &call),
            ("Sent", &line.sent),
            ("Received", &line.received),
            ("Name", &line.name),
            ("Grid", &line.grid),
            ("Comment", &line.comment),
        ] {
            if !text.is_empty() {
                self.texts.insert(field, text.clone());
            }
        }
        if let Some(satellite) = self.tablet.quick.satellite {
            self.texts.insert("Satellite", satellite.into());
        }
        if let Ok((hz, mode)) = place {
            if line.hz.is_some() {
                self.set_quick_place(hz, &mode);
            }
            if self.types_frequency() {
                self.texts.insert("MHz", short(hz));
                self.texts.insert("Mode", mode);
            }
        }
        self.tablet.writing = true;
        self.edit("Call");
    }

    /// Frequencies of the last contacts, for one who changes between two radios.
    pub fn recent_places(&self) -> Vec<(f64, String)> {
        let mut found: Vec<(f64, String)> = Vec::new();
        // That one has its own button. In the logbook NFM is just FM.
        let receiver = self.receiver().map(|rx| {
            let mut entry = Entry::default();
            entry.set_mode(rx.mode.label());
            // As many digits as the logbook shows.
            let hz = (self.on_air(rx) / 100.0).round() * 100.0;
            (hz, entry.mode().to_string())
        });
        for c in self.contacts.iter().take(300) {
            let hz = c.mhz.parse::<f64>().map(|m| (m * 1e6).round());
            // Not where one only listened, such as to a broadcast.
            let hz = hz.ok().filter(|hz| band_of(*hz).is_some());
            let Some(hz) = hz.filter(|_| c.satellite.is_empty()) else {
                continue;
            };
            if receiver
                .as_ref()
                .is_some_and(|r| r.0 == hz && r.1 == c.mode)
            {
                continue;
            }
            if !found.iter().any(|f| f.0 == hz && f.1 == c.mode) {
                found.push((hz, c.mode.clone()));
            }
            if found.len() == RECENT {
                break;
            }
        }
        found
    }

    pub(super) fn quick_card(&self, cx: &mut Context<Self>) -> Div {
        let line = self.quick_line();
        card()
            .flex_none()
            .mx(px(tight(12.0)))
            .mb(px(tight(10.0)))
            .child(self.quick_radio(cx))
            .child(self.quick_field(cx))
            .child(
                row()
                    .h(px(tight(38.0)))
                    .gap(px(tight(16.0)))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .children(self.quick_words(&line, cx)),
            )
    }

    /// The radio one talks with.
    fn quick_radio(&self, cx: &mut Context<Self>) -> Div {
        let place = self.quick_place().ok();
        let by_hand = self.quick_by_hand();
        let empty = place.as_ref().map_or(
            ("Such as 145.500".to_string(), "FM".to_string()),
            |(hz, mode)| (short(*hz), mode.clone()),
        );
        let receiver = self.receiver().map(|rx| {
            let words = format!("Receiver {} {}", short(self.on_air(rx)), rx.mode.label());
            chip("quick receiver", words, !by_hand).on_click(Self::act(cx, |s| {
                s.quick_from_receiver();
                s.edit(LINE);
            }))
        });
        let through = self.tablet.quick.satellite.map(|satellite| {
            chip(
                "quick satellite",
                format!("Through {satellite}  \u{d7}"),
                true,
            )
            .on_click(Self::act(cx, |s| s.tablet.quick.satellite = None))
        });
        let recent: Vec<_> =
            self.recent_places()
                .into_iter()
                .enumerate()
                .map(|(i, (hz, mode))| {
                    let on = by_hand && place.as_ref().is_some_and(|p| p.0 == hz && p.1 == mode);
                    chip(("quick place", i), format!("{} {mode}", short(hz)), on).on_click(
                        Self::act(cx, move |s| {
                            s.set_quick_place(hz, &mode);
                            s.edit(LINE);
                        }),
                    )
                })
                .collect();
        let again = self.tablet.quick.last.is_some() && self.text(LINE).trim().is_empty();
        row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(self.small_field("MHz", MHZ, empty.0, 150.0, cx))
            .child(self.small_field("Mode", MODE, empty.1, 100.0, cx))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(tight(8.0)))
                    .children(receiver)
                    .children(through)
                    .children(recent),
            )
            .children(self.info(LINE, cx))
            .when(again, |d| {
                d.child(
                    chip("quick again", "Correct last", false)
                        .on_click(Self::act(cx, Self::quick_again)),
                )
            })
            .child(
                chip("quick form", "All fields", false)
                    .on_click(Self::act(cx, Self::quick_to_form)),
            )
    }

    /// A short field with its name before it.
    fn small_field(
        &self,
        label: &'static str,
        name: &'static str,
        empty: String,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let editing = self.editing == Some(name);
        let text = self.text(name).to_string();
        row()
            .id(name)
            .relative()
            .flex_none()
            .w(px(wide(width)))
            .h(px(tight(38.0)))
            .px(px(tight(11.0)))
            .gap(px(tight(8.0)))
            .rounded(px(tight(10.0)))
            .border_1()
            .border_color(rgb(match editing {
                true => hue().text_strong,
                false => hue().input_line,
            }))
            .bg(rgb(hue().input))
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_pointer()
            .children(editing.then(|| self.typed_place(name)))
            .child(dim(label).text_size(px(small())))
            .child(
                row()
                    .child(match text.is_empty() && !editing {
                        true => dim(empty),
                        false => bold(text),
                    })
                    .child(self.quick_caret(name, 18.0)),
            )
            .on_click(Self::act(cx, move |s| s.edit(name)))
    }

    fn quick_caret(&self, name: &'static str, height: f32) -> Div {
        let shown = self.editing == Some(name) && (self.ticks / 22).is_multiple_of(2);
        div()
            .flex_none()
            .w(px(2.0))
            .h(px(wide(height)))
            .when(shown, |d| d.bg(rgb(hue().text_strong)))
    }

    fn quick_field(&self, cx: &mut Context<Self>) -> Div {
        let editing = self.editing == Some(LINE);
        let fixing = !self.tablet.quick.fixing.is_empty();
        let text = self.text(LINE).to_string();
        let letters = px(letters(27.0));
        let words = match (text.is_empty(), editing, desk()) {
            (true, false, true) => dim("Just type a callsign"),
            (true, false, false) => dim("Touch here and type a callsign"),
            _ => bold(text).text_color(rgb(hue().text_strong)),
        };
        let field = row()
            .id(LINE)
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(tight(62.0)))
            .px(px(tight(15.0)))
            .rounded(px(tight(11.0)))
            .border_2()
            .border_color(rgb(match editing {
                true => hue().text_strong,
                false => hue().input_line,
            }))
            .bg(rgb(hue().input))
            .cursor_pointer()
            .children(editing.then(|| self.typed_place(LINE)))
            .child(
                row()
                    .size_full()
                    .overflow_hidden()
                    // The end of a long line is where one types.
                    .when(self.text(LINE).chars().count() > 60, |d| d.justify_end())
                    .whitespace_nowrap()
                    .text_size(letters)
                    .child(words.flex_none())
                    .child(self.quick_caret(LINE, 28.0)),
            )
            .on_click(Self::act(cx, |s| s.edit(LINE)));
        let add = match fixing {
            true => pill("quick add", "Save", true),
            false => pictured("quick add", "plus", "Add", true),
        };
        row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(field)
            .when(fixing, |d| {
                d.child(
                    pill("quick cancel", "Cancel", false)
                        .h(px(tight(62.0)))
                        .bg(rgb(hue().button))
                        .on_click(Self::act(cx, Self::quick_clear)),
                )
            })
            .child(
                add.h(px(tight(62.0)))
                    .px(px(tight(24.0)))
                    .on_click(Self::act(cx, |s| {
                        s.edit(LINE);
                        s.quick_add();
                    })),
            )
    }

    /// How the line is understood, and what is known of the person.
    fn quick_words(&self, line: &Line, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.text(LINE).trim().is_empty() {
            let hint = "Callsign, report sent, report received, name. Then Enter. Such as: Q1ABC 57 59 Maria";
            return vec![dim(hint).into_any_element()];
        }
        let item = |name: &'static str, value: String| {
            row()
                .flex_none()
                .gap(px(tight(8.0)))
                .child(dim(name))
                .child(bold(value))
                .into_any_element()
        };
        let mut words = Vec::new();
        let likely = self.likely_calls(self.begun_call(line));
        if !line.wrong.is_empty() && likely.is_empty() {
            words.push(dim(format!("{} is no callsign yet", line.wrong)).into_any_element());
        }
        let place = self.line_place(line);
        if (line.hz.is_some() || !line.mode.is_empty())
            && let Ok((hz, mode)) = &place
        {
            words.push(item("From now on", format!("{} {mode}", short(*hz))));
        }
        if let Some(first) = line.calls.first() {
            words.push(item("Call", line.calls.join(", ")));
            let mode = place.map_or(String::new(), |p| p.1);
            let or = |typed: &String, usual: String| match typed.is_empty() {
                true => usual,
                false => typed.clone(),
            };
            let report = usual_report(&mode).to_string();
            for (name, value) in [
                ("Sent", or(&line.sent, report.clone())),
                ("Received", or(&line.received, report)),
                ("Name", or(&line.name, self.known_as(first, |c| &c.name))),
                ("Grid", or(&line.grid, self.known_as(first, |c| &c.grid))),
                ("Comment", line.comment.clone()),
            ] {
                if !value.is_empty() {
                    words.push(item(name, value));
                }
            }
            let fixing = self.tablet.quick.fixing.first();
            let time = match fixing.and_then(|id| self.contact_by_id(id)) {
                _ if !line.time.is_empty() => format!("{}:{}", &line.time[..2], &line.time[2..]),
                Some(old) => old.time.clone(),
                None => clock_at(self.tablet.quick.since.unwrap_or_else(now))[..5].into(),
            };
            words.push(item("UTC", time));
            words.extend(self.met_before(first).map(IntoElement::into_any_element));
        }
        words.extend(likely.into_iter().enumerate().map(|(i, call)| {
            let name = self.known_as(&call, |c| &c.name);
            chip(("likely", i), joined([call.clone(), name]), false)
                .on_click(Self::act(cx, move |s| {
                    s.complete_call(&call);
                    s.edit(LINE);
                }))
                .into_any_element()
        }));
        words
    }

    /// When somebody was heard before, clearer if it was today on the same band.
    fn met_before(&self, call: &str) -> Option<Div> {
        let last = self.earlier(call).next()?;
        let count = self.earlier(call).count();
        let band = self.quick_place().ok().and_then(|p| band_of(p.0));
        let same = band.is_some_and(|b| last.band.replace(' ', "") == b);
        Some(if last.date == date() && same {
            div().child(format!("Already logged today at {}", last.time))
        } else {
            let day = day_words(&last.date, now()).to_lowercase();
            let times = match count {
                1 => String::new(),
                n => format!("{n} contacts. "),
            };
            dim(format!("{times}Last contact {day}, {}", last.band))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_frequencies_as_people_do() {
        assert_eq!(short(145.5e6), "145.500");
        assert_eq!(short(145.0125e6), "145.0125");
        assert_eq!(short(10_489.6e6), "10489.600");
    }

    #[test]
    fn knows_what_is_usual() {
        assert_eq!(
            [145.5e6, 14.2e6, 7.1e6, 5.36e6].map(usual_mode),
            ["FM", "USB", "LSB", "USB"]
        );
        assert_eq!(["CW", "FM", "FT8"].map(usual_report), ["599", "59", ""]);
    }
}
