# Changes to gpui_platform_linux 0.3.0

A copy of [gpui_platform_linux](https://crates.io/crates/gpui_platform_linux) 0.3.0, Apache License 2.0
(`LICENSE-APACHE`). Changed for Perfect SDR, because GPUI ignores the display of a full screen window on Wayland:

- `src/linux/wayland/window.rs`: `fullscreen_output` is kept with the window and used by `toggle_fullscreen`.
- `src/linux/wayland/client.rs` sets it to the display the window was opened for.

With a new version of GPUI: copy the new crate here and make these changes again, or drop this folder and the
`[patch.crates-io]` entry if GPUI can do it by then.
