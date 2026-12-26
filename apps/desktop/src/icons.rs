// SPDX-License-Identifier: MPL-2.0

//! The line icons, as an asset source for GPUI: `icons/<name>`.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

const ICONS: &[(&str, &str)] = &[
    ("own", "M10 5H5v14h14v-5M14 4h6v6M20 4l-9 9"),
    ("full", "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5"),
    ("radio", "M4 9h16v10H4zM7 9l9-5M8 14h4M16 12v4"),
    (
        "sat",
        "M9 9l6 6M7 5l4 4-3 3-4-4zM16 13l4 4-3 3-4-4zM14 5a5 5 0 0 1 5 5M14 9a1 1 0 0 1 1 1",
    ),
    ("sstv", "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15 9h1"),
    ("log", "M6 4h13v16H6zM6 8H4M6 12H4M6 16H4M10 9h5M10 13h5"),
    ("qsl", "M3 6h18v12H3zM3 7l9 6 9-6"),
    (
        "tx",
        "M12 11v9M9 20h6M8 13a5 5 0 1 1 8 0M5.5 16a9 9 0 1 1 13 0",
    ),
    ("mem", "M7 4h10v16l-5-4-5 4z"),
    ("key", "M3 12h1M8 12h8M20 12h1"),
    ("dsp", "M6 4v16M12 4v16M18 4v16M4 9h4M10 15h4M16 8h4"),
    ("rx", "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z"),
    ("rec", "M12 6a6 6 0 1 0 0 12 6 6 0 0 0 0-12z"),
    ("play", "M7 5l12 7-12 7z"),
    ("stop", "M6 6h12v12H6z"),
    ("pause", "M7 5h3v14H7zM14 5h3v14h-3z"),
    (
        "listen",
        "M4 14v-2a8 8 0 0 1 16 0v2M4 14h3v6H4zM17 14h3v6h-3z",
    ),
    ("theme", "M12 4a8 8 0 1 0 8 8 6 6 0 0 1-8-8z"),
    ("plus", "M12 5v14M5 12h14"),
    ("lock", "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3"),
    (
        "more",
        "M4 12a1 1 0 1 0 2 0 1 1 0 0 0-2 0zM11 12a1 1 0 1 0 2 0 1 1 0 0 0-2 0zM18 12a1 1 0 1 0 2 0 1 1 0 0 0-2 0z",
    ),
    ("prev", "M9 6L4 11l5 5M4 11h10a6 6 0 0 1 6 6v1"),
    ("hist", "M4 12a8 8 0 1 0 3-6M4 4v4h4M12 8v4l3 2"),
    (
        "center",
        "M12 4v16M4 12h5M15 12h5M7 9l3 3-3 3M17 9l-3 3 3 3",
    ),
    (
        "shot",
        "M4 8h4l1.5-2h5L16 8h4v11H4zM12 10.5a3 3 0 1 0 0 6 3 3 0 0 0 0-6",
    ),
    ("spec", "M4 19h16M5 16l3-1 2-8 2 9 2-4 2 3 3 1"),
    ("wf", "M4 5h16M4 9h16M4 13h16M4 17h16M9 5v14"),
    ("smooth", "M4 16c4 0 4-9 8-9s4 9 8 9"),
    (
        "range",
        "M8 5v14M5 8l3-3 3 3M5 16l3 3 3-3M14 7h6M14 12h6M14 17h6",
    ),
    (
        "color",
        "M12 4a8 8 0 1 0 0 16c1.5 0 1.5-2 .8-3-.6-1.2.2-2 1.5-2H17a3 3 0 0 0 3-3.5C19.5 7 16 4 12 4M8 11h.1M11 8h.1M15 8.5h.1",
    ),
    ("speed", "M12 5v12M7 12l5 5 5-5M5 20h14"),
    (
        "zoom",
        "M10.5 5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11M15 15l5 5M8 10.5h5M10.5 8v5",
    ),
    ("win", "M4 18c3 0 4-12 8-12s5 12 8 12"),
    ("clock", "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16M12 8v4l3 2"),
    ("plan", "M4 9h6v6H4zM10 9h4v6h-4zM14 9h6v6h-6zM4 19h16"),
    ("nav", "M3 9h18v6H3zM8 9v6M16 9v6"),
    ("scale", "M8 4h5v16H8zM16 6h3M16 10h3M16 14h3M16 18h3"),
    ("stack", "M4 5h16v6H4zM4 13h16v6H4z"),
    ("side", "M4 5h7v14H4zM13 5h7v14h-7z"),
    ("one", "M4 5h16v14H4z"),
    ("grid", "M4 5h7v6H4zM13 5h7v6h-7zM4 13h7v6H4zM13 13h7v6h-7z"),
    ("mine", "M4 5h16v14H4zM9 5v14M9 12h11"),
    ("save", "M5 5h11l3 3v11H5zM8 5v5h7V5M8 19v-5h8v5"),
    ("copy", "M8 8h11v11H8zM5 16V5h11"),
    ("mute", "M4 10h3l4-4v12l-4-4H4zM15 10l5 5M20 10l-5 5"),
    (
        "sound",
        "M4 10h3l4-4v12l-4-4H4zM14.5 9a4 4 0 0 1 0 6M17 6.5a8 8 0 0 1 0 11",
    ),
    ("folder", "M4 6h6l2 2h8v11H4z"),
    ("before", "M15 4l-8 8 8 8"),
    ("after", "M9 4l8 8-8 8"),
    ("down", "M5 9l7 7 7-7"),
    (
        "star",
        "M12 4l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8z",
    ),
    (
        "starred",
        "M12 4l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8z",
    ),
    ("back", "M12 6L6 12l6 6M18 6l-6 6 6 6"),
    ("fwd", "M12 6l6 6-6 6M6 6l6 6-6 6"),
    (
        "loop",
        "M5 12a6 6 0 0 1 6-6h6M14 3l3 3-3 3M19 12a6 6 0 0 1-6 6H7M10 21l-3-3 3-3",
    ),
    ("cal", "M5 6h14v13H5zM5 10h14M9 4v4M15 4v4"),
    ("home", "M4 12l8-7 8 7M6 11v8h12v-8"),
    ("foot", "M12 5a7 7 0 1 0 0 14 7 7 0 0 0 0-14M12 11.5h.1"),
    ("dish", "M5 7a9 9 0 0 0 12 12zM11 13l5-5M9 20h8"),
    ("moon", "M18 14a7 7 0 1 1-8-9 6 6 0 0 0 8 9"),
    ("tag", "M4 5h7l9 9-6 6-10-9zM8 8.5h.1"),
    (
        "data",
        "M5 6c0-1.5 14-1.5 14 0v12c0 1.5-14 1.5-14 0zM5 6c0 1.5 14 1.5 14 0M5 12c0 1.5 14 1.5 14 0",
    ),
    ("bell", "M6 17h12l-1.5-2V11a4.5 4.5 0 0 0-9 0v4zM10.5 20h3"),
    ("in", "M12 4v10M8 10l4 4 4-4M5 19h14"),
    ("out", "M12 14V4M8 8l4-4 4 4M5 19h14"),
    ("edit", "M5 19l1-4L16 5l3 3L9 18zM14 7l3 3"),
    ("trash", "M6 8h12l-1 12H7zM4 8h16M10 5h4"),
    ("map", "M4 6l5-2 6 2 5-2v14l-5 2-6-2-5 2zM9 4v14M15 6v14"),
    ("print", "M7 9V4h10v5M5 9h14v7h-3v4H8v-4H5z"),
    (
        "cloud",
        "M7 18a4 4 0 0 1 0-8 5.5 5.5 0 0 1 10.5 1A3.5 3.5 0 0 1 17 18z",
    ),
    ("step", "M4 18h4v-4h4v-4h4V6h4"),
    ("cross", "M6 6l12 12M18 6L6 18"),
    ("close", "M5 5l14 14M19 5L5 19"),
    ("ruler", "M3 8h18v8H3zM7 8v3M11 8v4M15 8v3M19 8v3"),
    (
        "what",
        "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16M9.5 10a2.5 2.5 0 1 1 3.6 2.2c-.7.4-1.1.8-1.1 1.6M12 16.5h.1",
    ),
    ("check", "M5 12.5l4.5 4.5L19 7"),
];

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let icon = path
            .strip_prefix("icons/")
            .and_then(|name| ICONS.iter().find(|i| i.0 == name));
        Ok(icon.map(|(name, lines)| {
            let width = if matches!(*name, "close" | "check") { 2.6 } else { 1.6 };
            let inside = if *name == "starred" { "black" } else { "none" };
            Cow::Owned(
                format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="{inside}" stroke="black" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"><path d="{lines}"/></svg>"#
                )
                .into_bytes(),
            )
        }))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .map(|i| format!("icons/{}", i.0).into())
            .collect())
    }
}
