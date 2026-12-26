// SPDX-License-Identifier: MPL-2.0

//! Recordings: all of them on the left with what is planned, and the one that is played beside them.

use gpui::{Context, Div, div, prelude::*, px, rgb};

use super::*;
use crate::phone::log::day_words;
use crate::playback::{self, Found, size_text, stem, time_text};
use crate::records::FileWish;
use crate::schedule::{DATE, FREQUENCY, LENGTH, MODE, RECORD, REPEAT, START};
use crate::screen::mhz;

/// Day, name and what else there is to say about it.
fn words(found: &Found) -> (String, String, String) {
    let size = size_text(found.size);
    let changed = found.changed.duration_since(std::time::UNIX_EPOCH);
    let changed = changed.map_or(0.0, |d| d.as_secs_f64());
    let name = playback::title(&stem(&found.path));
    // "2026-12-24 04:05 UTC, 145.8000 MHz NFM"
    let told = name.split_once(" UTC, ").and_then(|(when, what)| {
        let (day, time) = when.split_once(' ')?;
        Some((day.to_string(), what.to_string(), time.to_string()))
    });
    let kind = |sound| {
        if found.center.is_some() {
            "spectrum"
        } else {
            sound
        }
    };
    match told {
        Some((day, what, time)) => {
            let what = what.trim_end_matches(" band").to_string();
            (day, what, format!("{time}, {}, {size}", kind("sound")))
        }
        None => (date_at(changed), name, format!("{}, {size}", kind("sound"))),
    }
}

impl Station {
    pub(super) fn recordings_screen(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let head = self
            .head(Some("Recordings"), cx)
            .child(div().flex_1())
            .child(
                pill("sample", "Sample signals", false).on_click(Self::act(cx, Self::play_sample)),
            )
            .child(
                pill("other file", "Other file", false)
                    .on_click(Self::act(cx, |s| s.file_wish = Some(FileWish::Recording))),
            )
            .child(
                pictured("folder", "folder", "Open in Files", false).on_click(Self::act(cx, |s| {
                    // Of the pictures only their own screen opens the folder.
                    if s.screen == Screen::Sstv {
                        s.screen = Screen::Receive;
                    }
                    s.open_recordings = true
                })),
            )
            .child(
                pictured("plan", "cal", "Plan a recording", true)
                    .on_click(Self::act(cx, Self::show_schedule)),
            );
        let upright = self.is_upright();
        let list = self.recordings_card(cx);
        let player = self.player_part(cx);
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(tight(12.0)))
            .pb(px(tight(12.0)))
            .gap(px(tight(10.0)))
            .map(|d| match upright {
                true => d
                    .flex_col()
                    .child(player)
                    .child(list.w_full().h(gpui::relative(0.45))),
                false => {
                    let width = if self.window.0 < wide(1250.0) {
                        350.0
                    } else {
                        390.0
                    };
                    d.child(list.w(px(width))).child(player)
                }
            });
        vec![head.into_any_element(), body.into_any_element()]
    }

    fn recordings_card(&self, cx: &mut Context<Self>) -> Div {
        let mut lines: Vec<AnyElement> = Vec::new();
        let mut last = String::new();
        for (i, found) in self.player.found.iter().enumerate() {
            let (day, name, about) = words(found);
            if day != last {
                lines.push(
                    above(day_words(&day, now()))
                        .pt(px(tight(9.0)))
                        .into_any_element(),
                );
                last = day;
            }
            let on = self.player.path.as_ref() == Some(&found.path);
            let path = found.path.clone();
            let length = found.seconds.map_or("Cannot be played".into(), time_text);
            lines.push(
                line()
                    .id(("recording", i))
                    .px(px(tight(10.0)))
                    .cursor_pointer()
                    .when(on, |d| d.bg(rgb(hue().button)).rounded(px(tight(10.0))))
                    .child(two_lines(name, about))
                    .child(dim(length).flex_none())
                    .on_click(Self::act(cx, move |s| match on {
                        true => s.close_recording(),
                        false => s.try_recording(&path),
                    }))
                    .into_any_element(),
            );
        }
        if lines.is_empty() {
            let text = match desk() {
                true => "There are no recordings yet. Press Record while you listen to make one.",
                false => "There are no recordings yet. Touch REC while you listen to make one.",
            };
            lines.push(dim(text).py(px(tight(8.0))).into_any_element());
        }
        let plans = self.plans();
        if !plans.is_empty() {
            lines.push(above("Planned").pt(px(tight(9.0))).into_any_element());
        }
        for (i, plan) in plans.into_iter().enumerate() {
            let when = format!(
                "{}, {} min, {}",
                plan.when(),
                plan.minutes,
                plan.repeat.to_lowercase()
            );
            let gone = plan.clone();
            lines.push(
                line()
                    .px(px(tight(10.0)))
                    .child(icon("rec", wide(21.0), hue().transmit_text))
                    .child(two_lines(plan.what(), when))
                    .child(
                        round(("delete plan", i), "trash", false)
                            .bg(gpui::transparent_black())
                            .on_click(Self::act(cx, move |s| s.delete_plan(&gone))),
                    )
                    .into_any_element(),
            );
        }
        let list = column()
            .id("recordings")
            .pr(px(tight(8.0)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(lines);
        card()
            .flex_none()
            .min_h_0()
            .pt(px(2.0))
            .gap(px(0.0))
            .child(self.scrolls("recordings", list, cx))
    }

    /// What is played, as large as it can be, with the buttons below it.
    fn player_part(&self, cx: &mut Context<Self>) -> Div {
        let part = column().flex_1().min_w_0().min_h_0().gap(px(tight(10.0)));
        let (Some(tape), Some(path)) = (self.tape(), self.player.path.as_ref()) else {
            return part.child(card().flex_1().items_center().justify_center().child(dim(
                "Choose a recording to hear it. One of a spectrum is shown here too.",
            )));
        };
        let found = self.player.found.iter().find(|f| f.path == *path);
        let (name, about) = match found.map(words) {
            Some((day, name, about)) => (name, format!("{}, {about}", day_words(&day, now()))),
            None => (playback::title(&stem(path)), String::new()),
        };
        let title = row()
            .flex_none()
            .h(px(tight(52.0)))
            .pl(px(tight(14.0)))
            .pr(px(tight(8.0)))
            .gap(px(tight(10.0)))
            .rounded(px(tight(14.0)))
            .bg(rgb(hue().panel))
            .child(bold(name).flex_none().text_color(rgb(hue().text_strong)))
            .child(
                dim(about)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(small())),
            )
            .child(chip("close", "Close", false).on_click(Self::act(cx, Self::close_recording)));
        let band = self.radio(PLAYED);
        let signal = match band {
            Some(radio) => self
                .pane(radio, true, cx)
                .flex_1()
                .min_h_0()
                .into_any_element(),
            None => card()
                .flex_1()
                .items_center()
                .justify_center()
                .child(icon("sound", wide(72.0), hue().mark))
                .child(dim("This is a recording of sound."))
                .into_any_element(),
        };
        let paused = tape.is_paused();
        let again = self.is_on(playback::REPEAT);
        let large = |id: &'static str| {
            pill(id, "", false)
                .h(px(tight(56.0)))
                .px(px(tight(20.0)))
                .bg(rgb(hue().button))
        };
        let buttons = row()
            .flex_none()
            .gap(px(tight(10.0)))
            .child(
                round("repeat", "loop", again)
                    .on_click(Self::act(cx, |s| s.toggle(playback::REPEAT))),
            )
            .child(div().flex_1())
            .child(
                large("back")
                    .child(icon("back", wide(20.0), hue().text))
                    .child("10 s")
                    .on_click(Self::act(cx, Self::play_back)),
            )
            .child(
                large("play")
                    .w(px(wide(96.0)))
                    .bg(rgb(hue().selected))
                    .child(icon(
                        if paused { "play" } else { "pause" },
                        26.0,
                        hue().selected_text,
                    ))
                    .on_click(Self::act(cx, Self::toggle_playing)),
            )
            .child(
                large("ahead")
                    .child("10 s")
                    .child(icon("fwd", wide(20.0), hue().text))
                    .on_click(Self::act(cx, Self::play_forward)),
            )
            .child(div().flex_1())
            .children(band.map(|_| {
                pill("tune", "Tune inside it", false)
                    .bg(rgb(hue().button))
                    .on_click(Self::act(cx, |s| {
                        let _ = s.select_radio(PLAYED);
                        s.show_with_receiver(Screen::Receive)
                    }))
            }));
        let place = row()
            .flex_none()
            .min_h(px(tight(44.0)))
            .gap(px(tight(12.0)))
            .child(
                div()
                    .min_w(px(wide(52.0)))
                    .text_color(rgb(hue().text_strong))
                    .child(time_text(tape.position())),
            )
            .child(self.slider(Slider::Position, cx))
            .child(dim(time_text(tape.length())));
        part.child(title).child(signal).child(
            card()
                .flex_none()
                .gap(px(tight(6.0)))
                .child(place)
                .child(buttons),
        )
    }

    pub(super) fn plan_sheet(&self, cx: &mut Context<Self>) -> Div {
        let count = self.plans().len();
        let head = row()
            .flex_none()
            .gap(px(tight(8.0)))
            .child(headline("Plan a recording").flex_1())
            .child(
                chip("cancel", "Cancel", false)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, |s| {
                        s.tablet.sheet = None;
                        s.editing = None;
                    })),
            )
            .child(
                chip("add", "Add", true)
                    .h(px(tight(44.0)))
                    .on_click(Self::act(cx, move |s| {
                        s.add_typed_plan();
                        // It stays open if something is wrong with it.
                        if s.plans().len() > count {
                            s.tablet.sheet = None;
                            s.editing = None;
                        }
                    })),
            );
        let when = [
            self.named_field("Day, UTC", DATE, "Year-month-day", cx),
            self.named_field("Start, UTC", START, "17:00", cx),
            self.named_field("Length, min", LENGTH, "60", cx),
        ];
        let mode = Self::segments(
            "plan mode",
            Self::entries(MODE).into_iter().map(|o| (o, o)),
            Some(self.option(MODE)),
            cx,
            |s, o| s.set_option(MODE, o),
        )
        .bg(rgb(hue().panel));
        let place = self.text(FREQUENCY).trim().replace(',', ".").parse::<f64>();
        let known = place.is_ok().then(|| {
            let hz = place.unwrap_or_default() * 1e6;
            let memory = self
                .memories
                .iter()
                .find(|m| (m.frequency - hz).abs() < 1.0);
            memory.map(|m| dim(format!("{}, {}", mhz(hz), m.name)))
        });
        column()
            .child(head)
            .child(columns(3, when))
            .child(self.named_field("Frequency, MHz", FREQUENCY, "145.8", cx))
            .children(known.flatten())
            .child(above("Mode"))
            .child(mode)
            .child(above("Record"))
            .child(self.option_segments(RECORD, cx).bg(rgb(hue().panel)))
            .child(above("Repeat"))
            .child(self.option_segments(REPEAT, cx).bg(rgb(hue().panel)))
            .child(
                dim(format!(
                    "It is {} UTC. Perfect SDR has to be open and a radio connected when the time comes. The receiver of the \
                     Listen screen is tuned then, and goes back afterwards.",
                    &clock()[..5]
                ))
                .text_size(px(small()))
                .line_height(px(wide(18.0))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn says_what_a_recording_is() {
        let found = |name: &str, center| Found {
            path: name.into(),
            changed: UNIX_EPOCH + Duration::from_secs(1_798_200_000),
            size: 1000,
            center,
            seconds: Some(3.0),
        };
        let (day, name, about) = words(&found("20261224_040506Z_145800000Hz_NFM.wav", None));
        assert_eq!(
            (day.as_str(), name.as_str(), about.as_str()),
            ("2026-12-24", "145.8000 MHz NFM", "04:05, sound, 1 kB")
        );
        let (_, name, about) = words(&found("20261224_040506Z_137900000Hz_IQ.wav", Some(1.0)));
        assert_eq!(name, "137.9000 MHz");
        assert!(about.contains("spectrum"));
        assert_eq!(words(&found("own.wav", None)).1, "own");
    }
}
