// SPDX-License-Identifier: MPL-2.0

//! Arrangements of the window that somebody has saved under a name: which panels are there, how large they are, how the
//! radios are placed and which parts have windows of their own.

use std::collections::BTreeMap;

use gpui::{Context, Div, prelude::*, px, rgb};
use serde_json::{Value, json};

use crate::commands::LAYOUTS;
use crate::config::Place;
use crate::station::*;
use crate::theme::*;
use crate::windows::Module;

/// The text field for the name of a new one.
pub const NAME: &str = "Layout name";
/// More would not fit in the list.
const MOST: usize = 12;
/// Letters of a name.
const LONGEST: usize = 24;

/// Panels that can be hidden.
const PANELS: [&str; 7] = [
    "Controls",
    crate::tablet::beside::LOG,
    crate::tablet::beside::SEND,
    "Receivers",
    "Band plan",
    "Level scale",
    "Navigator",
];

/// A name that fits in a line of the settings file.
fn clean(name: &str) -> String {
    let allowed = name.chars().filter(|c| !c.is_control() && *c != '=');
    let name: String = allowed.collect();
    name.trim().chars().take(LONGEST).collect()
}

impl Station {
    fn present_layout(&self) -> String {
        let on: Vec<&str> = PANELS.into_iter().filter(|p| self.is_on(p)).collect();
        let radios = LAYOUTS.iter().find(|l| l.1 == self.layout).map(|l| l.0);
        let windows: BTreeMap<&String, String> = self
            .config
            .windows
            .iter()
            .map(|(name, place)| (name, place.to_string()))
            .collect();
        json!({"radios": radios, "panels": on, "sizes": self.config.sizes, "windows": windows})
            .to_string()
    }

    pub fn save_layout(&mut self, name: &str) -> Result<String, String> {
        let name = clean(name);
        if name.is_empty() {
            return Err("Enter a name for the layout first".into());
        }
        let kept = &self.config.layouts;
        // Upper and lower case are the same name.
        let same = kept.keys().find(|k| k.eq_ignore_ascii_case(&name)).cloned();
        if same.is_none() && kept.len() >= MOST {
            return Err(format!("There can be {MOST} layouts. Delete one first."));
        }
        let layout = self.present_layout();
        if let Some(same) = same {
            self.config.layouts.remove(&same);
        }
        self.config.layouts.insert(name.clone(), layout);
        self.save();
        Ok(format!("Saved the layout {name}"))
    }

    fn known_layout(&self, name: &str) -> Result<String, String> {
        let mut names = self.config.layouts.keys();
        let found = names.find(|k| k.eq_ignore_ascii_case(name.trim())).cloned();
        found.ok_or_else(|| format!("There is no layout {name}"))
    }

    pub fn use_layout(&mut self, name: &str) -> Result<String, String> {
        let name = self.known_layout(name)?;
        let layout: Value = serde_json::from_str(&self.config.layouts[&name])
            .map_err(|_| format!("The layout {name} is damaged"))?;
        if let Some(on) = layout["panels"].as_array() {
            for panel in PANELS {
                if self.is_on(panel) != on.iter().any(|o| o == panel) {
                    self.toggle(panel);
                }
            }
        }
        if let Some(found) = LAYOUTS.iter().find(|l| layout["radios"] == l.0) {
            self.arrange(found.1);
        }
        if let Some(sizes) = layout["sizes"].as_object() {
            let number = |v: &Value| v.as_f64().filter(|s| (0.0..=10_000.0).contains(s));
            self.config.sizes = sizes
                .iter()
                .filter_map(|(name, size)| Some((name.clone(), number(size)? as f32)))
                .collect();
        }
        if let Some(windows) = layout["windows"].as_object() {
            let windows: BTreeMap<String, Place> = windows
                .iter()
                .filter_map(|(name, place)| Some((name.clone(), Place::parse(place.as_str()?)?)))
                .collect();
            // Windows that are open elsewhere have to move.
            for (name, place) in &windows {
                if self.config.windows.get(name).is_some_and(|p| p != place)
                    && let Some(module) = Module::from_key(name)
                {
                    self.again.insert(module);
                }
            }
            self.config.windows = windows;
        }
        self.save();
        Ok(format!("The layout is {name}"))
    }

    pub fn delete_layout(&mut self, name: &str) -> Result<String, String> {
        let name = self.known_layout(name)?;
        self.config.layouts.remove(&name);
        self.save();
        Ok(format!("Deleted the layout {name}"))
    }

    pub fn save_typed_layout(&mut self) {
        let name = self.text(NAME).to_string();
        let result = self.save_layout(&name);
        if result.is_ok() {
            self.texts.insert(NAME, String::new());
            self.editing = None;
        }
        self.tell(result);
    }

    pub fn show_layouts(&mut self) {
        self.dialog = Some(Dialog::Layouts);
        self.edit(NAME);
    }

    pub fn layout_list(&self, cx: &mut Context<Self>) -> Div {
        let names: Vec<String> = self.config.layouts.keys().cloned().collect();
        let none = names.is_empty();
        let lines = names.into_iter().enumerate().map(|(i, name)| {
            let (wanted, gone) = (name.clone(), name.clone());
            row()
                .flex_none()
                .h(px(34.0))
                .gap(px(8.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(gpui::div().flex_1().min_w_0().truncate().child(name))
                .child(
                    button(("use layout", i), "Use", false).on_click(Self::act(cx, move |s| {
                        let result = s.use_layout(&wanted);
                        s.tell(result);
                    })),
                )
                .child(
                    button(("delete layout", i), "Delete", false).on_click(Self::act(
                        cx,
                        move |s| {
                            let result = s.delete_layout(&gone);
                            s.tell(result);
                        },
                    )),
                )
        });
        let lines: Vec<_> = lines.collect();
        column()
            .px(px(14.0))
            .py(px(10.0))
            .gap(px(8.0))
            .children(lines)
            .when(none, |d| {
                d.child(dim(
                    "Arrange the window as you like it, then save it here under a name.",
                ))
            })
            .child(
                row()
                    .gap(px(8.0))
                    .child(
                        gpui::div().flex_1().child(
                            self.field(NAME, "Name", cx)
                                .when(tablet(), |d| d.rounded(px(tight(10.0)))),
                        ),
                    )
                    .child(
                        button("save layout", "Save the present layout", false)
                            .on_click(Self::act(cx, Self::save_typed_layout)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_in_the_settings_file() {
        assert_eq!(clean("  Two = radios\n"), "Two  radios");
        assert_eq!(clean(&"ü".repeat(50)).chars().count(), LONGEST);
        assert_eq!(clean(" = "), "");
    }
}
