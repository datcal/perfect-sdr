// SPDX-License-Identifier: MPL-2.0

//! To scan on a phone: first what is to be looked for, then what was found.

use gpui::{AnyElement, Context, Stateful, div, prelude::*, px, rgb};

use super::kit::*;
use super::{Page, Sheet};
use crate::scan::{
    CARE, FROM, GROUP, HEARD, MODE, PRESETS, Preset, SKIPPED, STEP, TO, WAIT, WHERE, edges,
    frequencies,
};
use crate::screen::mhz;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

/// The bands that have a tile. The others are on the page for other frequencies.
const TILES: [&str; 7] = ["2 m", "70 cm", "10 m", "Air", "Marine", "PMR446", "FM"];

/// From and to in whole MHz, as short as possible.
fn whole(preset: &Preset) -> String {
    let (from, to) = (preset.from.floor(), preset.to.ceil());
    match to - from > 1.0 {
        true => format!("{from} to {to}"),
        false => format!("{from}"),
    }
}

impl Station {
    /// What is or would be scanned, in a word or two.
    fn scanned(&self) -> String {
        if self.scans_memories() {
            return "Memories".into();
        }
        if let Some(preset) = PRESETS.iter().find(|p| self.is_preset(p)) {
            return preset.name.into();
        }
        let edge = |name: &str| frequencies(self.text(name)).first().copied();
        match (edge(FROM), edge(TO)) {
            (Some(from), Some(to)) => edges(from, to),
            _ => "Scan".into(),
        }
    }

    /// Starts and shows what is found. If it cannot start, the message says why.
    fn scan_now(&mut self) {
        self.editing = None;
        if let Err(e) = self.start_scan() {
            return self.say(e);
        }
        self.open_page(Page::ScanRun);
    }

    pub fn scan_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let other = !self.scans_memories()
            && !PRESETS
                .iter()
                .any(|p| TILES.contains(&p.name) && self.is_preset(p));
        let mut tiles: Vec<_> = TILES
            .iter()
            .filter_map(|name| PRESETS.iter().find(|p| p.name == *name))
            .map(|p| {
                tile(p.name, p.name, whole(p), self.is_preset(p))
                    .on_click(Self::act(cx, move |s| s.scan_preset(p)))
            })
            .collect();
        let saved = format!("{} saved", self.memories.len());
        tiles.push(
            tile("Memories", "Memories", saved, self.scans_memories())
                .on_click(Self::act(cx, |s| s.set_option(WHERE, "Memories"))),
        );
        let name = match other {
            true => self.scanned().replace(" MHz", ""),
            false => "from, to".into(),
        };
        tiles.push(
            tile("Other", "Other", name, other).on_click(Self::act(cx, |s| {
                s.set_option(WHERE, "Band");
                s.open_page(Page::ScanBand);
            })),
        );
        let title = self.small_title("Scan", None, cx);
        let mut content = vec![
            caption("What to scan").into_any_element(),
            chip_grid(tiles, 3),
        ];
        if self.scans_memories() {
            content.push(self.option_line("Memories to scan", GROUP, cx));
        } else {
            let how = format!("{}, {}", self.option(STEP), self.option(MODE));
            content.push(self.page_line("Step and mode", how, Page::ScanBand, cx));
        }
        content.push(self.page_line(
            "When something is heard",
            self.option(HEARD),
            Page::ScanHeard,
            cx,
        ));
        let threshold = format!("{:.0} dB", self.threshold());
        content.push(self.sheet_slider("Threshold", Slider::Threshold, threshold, cx));
        if !self.scan.found.is_empty() || self.is_scanning() {
            let found = self.scan.found.len().to_string();
            content.push(self.page_line("Found", found, Page::ScanRun, cx));
        }
        content.extend(self.which_receiver(cx));
        let page = self.rolls("scan", title, content, cx);
        let foot = match self.is_scanning() {
            true => vec![
                large_button("stop scan", "Stop", false).on_click(Self::act(cx, Self::stop_scan)),
                large_button("show scan", "Show the scan", true)
                    .on_click(Self::act(cx, |s| s.open_page(Page::ScanRun))),
            ],
            false => vec![
                large_button("start scan", "Start scan", true)
                    .on_click(Self::act(cx, Self::scan_now)),
            ],
        };
        self.with_foot(page, foot, cx)
    }

    /// Other bands, the edges, the channels and the mode.
    pub fn scan_band(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("What to scan", None, cx);
        let more: Vec<_> = PRESETS
            .iter()
            .filter(|p| !TILES.contains(&p.name))
            .map(|p| {
                tile(p.name, p.name, whole(p), self.is_preset(p))
                    .on_click(Self::act(cx, move |s| s.scan_preset(p)))
            })
            .collect();
        let content = vec![
            caption("More bands").into_any_element(),
            chip_grid(more, 3),
            caption("From and to").into_any_element(),
            self.typing_line("From, MHz", FROM, "144", cx)
                .into_any_element(),
            self.typing_line("To, MHz", TO, "146", cx)
                .into_any_element(),
            self.option_line("Step", STEP, cx),
            self.option_line("Mode", MODE, cx),
        ];
        self.rolls("scan band", title, content, cx)
    }

    pub fn scan_heard(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("When heard", None, cx);
        let content = vec![
            self.option_line("When something is heard", HEARD, cx),
            self.option_line("Wait for an answer", WAIT, cx),
            self.option_line("Scan speed", CARE, cx),
            remark(
                "Listen stays as long as the signal is there. With a time it goes on after that.",
            )
            .into_any_element(),
        ];
        self.rolls("scan heard", title, content, cx)
    }

    /// The whole band and what was found in it.
    pub fn scan_run(&mut self, area: (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let lies = area.0 > area.1;
        let options = flat("scan options", "Options")
            .on_click(Self::act(cx, |s| s.open_page(Page::ScanOptions)));
        let title = self.small_title(self.scanned(), Some(options), cx);
        let runs = self.is_scanning();
        let size = match lies {
            true => (area.0 / 2.0, area.1 - 50.0),
            false => (area.0, (area.1 * 0.36).clamp(170.0, 300.0)),
        };
        // Saved frequencies are no band. There the spectrum of each of them is shown.
        let picture = match self.scans_memories() && self.has_radio() {
            true => self.signal_page(size, cx),
            false => self.part_page(Module::Panorama, size, cx),
        };
        let words = match (runs, self.receiver()) {
            (true, _) => self.scan_words(),
            (_, Some(rx)) => format!(
                "Stopped at {} {}",
                mhz(rx.frequency + self.shown_offset(rx)),
                rx.mode.label()
            ),
            _ => "Stopped".into(),
        };
        let count = self.scan.found.len();
        let mut content = vec![
            div()
                .flex_none()
                .px(px(SIDES))
                .pt(px(12.0))
                .text_color(rgb(match runs {
                    true => hue().accent,
                    false => hue().text_soft,
                }))
                .child(words)
                .into_any_element(),
        ];
        content.push(match count {
            0 => remark("What is heard is listed here.").into_any_element(),
            n => caption(format!("Found, {n}")).into_any_element(),
        });
        content.extend(self.found_lines(cx));
        let list = self.rolls("scan found", div(), content, cx);
        let foot: Vec<Stateful<_>> = match runs {
            true => vec![
                large_button("skip", "Skip", false).on_click(Self::act(cx, Self::skip_this)),
                large_button("go on", "Go on", false).on_click(Self::act(cx, Self::scan_on)),
                large_button("stop", "Stop", true).on_click(Self::act(cx, Self::stop_scan)),
            ],
            false => vec![
                large_button("listen here", "Listen", false)
                    .on_click(Self::act(cx, |s| s.show_with_receiver(Screen::Receive))),
                large_button("scan again", "Start scan", true)
                    .on_click(Self::act(cx, Self::scan_now)),
            ],
        };
        let list = self.with_foot(list, foot, cx);
        let picture = column()
            .flex_none()
            .overflow_hidden()
            .w(px(size.0))
            .h(px(size.1))
            .child(picture);
        column()
            .flex_1()
            .min_h_0()
            .child(title)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!lies, |d| d.flex_col())
                    .child(picture)
                    .child(list),
            )
            .into_any_element()
    }

    /// Everything that was heard. Touching a line listens to it.
    fn found_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let time = now();
        let lines = self.scan.found.iter().enumerate().map(|(i, f)| {
            let (hz, mode) = (f.frequency, f.mode);
            let near = mode.width() * 400.0;
            let memory = self
                .memories
                .iter()
                .find(|m| (m.frequency - hz).abs() < near);
            let known = memory.is_some();
            let name = memory.map_or("Not saved", |m| m.name.as_str());
            let last = match time - f.last {
                gone if gone < 1.5 => "now".to_string(),
                _ => format!("{} UTC", &clock_at(f.last)[..5]),
            };
            let left_out = if self.is_skipped(hz) { ", skipped" } else { "" };
            let about = format!("{name}, {}, {last}{left_out}", mode.label());
            entry(("found", i))
                .child(two_lines(mhz(hz), about))
                .child(dim(format!("{:.0} dB", f.highest)).flex_none())
                .children((!known).then(|| {
                    chip(("save found", i), "Save", false).on_click(Self::act(cx, move |s| {
                        let saved = s.add_memory(None, hz, mode, "Other");
                        s.say(match saved {
                            Ok(m) => format!("Saved as {}", m.name),
                            Err(e) => e,
                        });
                    }))
                }))
                .on_click(Self::act(cx, move |s| s.hear(hz)))
                .into_any_element()
        });
        lines.collect()
    }

    /// What is rarely needed while it scans.
    pub fn scan_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let title = self.small_title("Options", None, cx);
        let mut content = vec![
            self.page_line(
                "When something is heard",
                self.option(HEARD),
                Page::ScanHeard,
                cx,
            ),
            self.deed_line("Spectrum and waterfall", "", cx, |s| {
                s.show_with_receiver(Screen::Receive);
                s.open_sheet(Sheet::View);
            }),
            self.deed_line("Clear the list", "", cx, |s| {
                s.scan.found.clear();
                s.say("The list is empty");
            }),
        ];
        // What was found, and what is left out without being found again.
        let mut all: Vec<f64> = self.scan.found.iter().map(|f| f.frequency).collect();
        for hz in frequencies(self.text(SKIPPED)) {
            if all.iter().all(|f| (f - hz).abs() > 1.0) {
                all.push(hz);
            }
        }
        all.sort_by(f64::total_cmp);
        if !all.is_empty() {
            content.push(caption("Stop at").into_any_element());
        }
        content.extend(all.into_iter().enumerate().map(|(i, hz)| {
            let stops = !self.is_skipped(hz);
            entry(("stop at", i))
                .child(div().flex_1().child(format!("{} MHz", mhz(hz))))
                .child(toggle(stops))
                .on_click(Self::act(cx, move |s| s.skip(hz, stops)))
                .into_any_element()
        }));
        self.rolls("scan options", title, content, cx)
    }

    /// The receivers to choose from, for a tool that uses one of them.
    pub fn which_receiver(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.receivers.len() < 2 {
            return Vec::new();
        }
        let chips: Vec<_> = self
            .receivers
            .iter()
            .enumerate()
            .map(|(i, rx)| {
                let hz = mhz(rx.frequency + self.shown_offset(rx));
                let on = i == self.selected();
                let color = self.radio(rx.device).map_or(hue().mark, |r| r.color());
                chip(("use receiver", i), format!("{}  {hz}", i + 1), on)
                    .gap(px(8.0))
                    .child(square(color, 9.0).rounded(px(5.0)))
                    .on_click(Self::act(cx, move |s| {
                        if i < s.receivers.len() {
                            s.select(i);
                        }
                    }))
            })
            .collect();
        vec![
            caption("Receiver").into_any_element(),
            strip("receivers", chips).into_any_element(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tile_is_a_band_that_is_known() {
        for name in TILES {
            assert!(PRESETS.iter().any(|p| p.name == name), "{name}");
        }
    }

    #[test]
    fn bands_are_named_in_whole_megahertz() {
        let of = |name| whole(PRESETS.iter().find(|p| p.name == name).unwrap());
        assert_eq!(of("2 m"), "144 to 146");
        assert_eq!(of("PMR446"), "446");
        assert_eq!(of("FM"), "87 to 108");
    }
}
