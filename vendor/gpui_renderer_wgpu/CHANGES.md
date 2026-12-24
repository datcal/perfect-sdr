# Changes to gpui_renderer_wgpu 0.3.0

A copy of [gpui_renderer_wgpu](https://crates.io/crates/gpui_renderer_wgpu) 0.3.0, Apache License 2.0 (`LICENSE-APACHE`).
Changed for Perfect SDR, because GPUI has no way to take a picture of a window on Linux:

- `src/capture.rs` is new: `capture_next_frame`.
- `src/wgpu_renderer.rs`: `WgpuRendererCore::capture`, and its call in `WgpuRenderer::draw`.
- `src/gpui_renderer_wgpu.rs` exports the above.
- Benchmarks and their dependency are left out.

With a new version of GPUI: copy the new crate here and add these parts again, or drop this folder and the
`[patch.crates-io]` entry if GPUI can do it by then.
