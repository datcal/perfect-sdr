# Changes to gpui_platform_linux 0.3.0

A copy of [gpui_platform_linux](https://crates.io/crates/gpui_platform_linux) 0.3.0, Apache License 2.0
(`LICENSE-APACHE`). Changed for Perfect SDR, because on Wayland GPUI ignores the display of a full screen window and the
icon of a window:

- `src/linux/wayland/window.rs`: `fullscreen_output` is kept with the window and used by `toggle_fullscreen`.
- `src/linux/wayland/client.rs` sets it to the display the window was opened for.
- `client.rs` binds `xdg_toplevel_icon_manager_v1` if there is one, and `set_icon` in `window.rs` uses it.

With a new version of GPUI: copy the new crate here and make these changes again, or drop this folder and the
`[patch.crates-io]` entry if GPUI can do it by then.
