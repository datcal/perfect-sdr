// SPDX-License-Identifier: MPL-2.0

//! The one window. Its surface comes and goes with the app on the screen, everything else stays.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use android_activity::AndroidApp;
use futures_channel::oneshot;
use gpui::{
    Bounds, Capslock, DevicePixels, DispatchEventResult, DisplayId, Edges, GpuSpecs, Modifiers,
    Pixels, PlatformAtlas, PlatformDisplay, PlatformInput, PlatformInputHandler, PlatformWindow,
    Point, PromptButton, PromptLevel, RequestFrameOptions, Scene, Size, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowInsets, WindowVisibility,
    px, size,
};
use gpui_renderer_wgpu::{GpuContext, WgpuRenderer, WgpuSurfaceConfig};
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, WindowHandle,
};

use crate::java;

/// Something GPUI wants to be told. It may set another one while it is told.
struct Callback<T>(Cell<Option<T>>);

impl<T> Default for Callback<T> {
    fn default() -> Self {
        Self(Cell::new(None))
    }
}

impl<T> Callback<T> {
    fn set(&self, callback: T) {
        self.0.set(Some(callback));
    }

    fn with<R>(&self, call: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut callback = self.0.take()?;
        let result = call(&mut callback);
        let newer = self.0.take();
        self.0.set(newer.or(Some(callback)));
        Some(result)
    }
}

#[derive(Debug, Clone, Copy)]
struct Surface(NonNull<ndk_sys::ANativeWindow>);

// SAFETY: only an address. The window behind it is counted by the system and may be used in every thread.
unsafe impl Send for Surface {}
unsafe impl Sync for Surface {}

impl HasWindowHandle for Surface {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = AndroidNdkWindowHandle::new(self.0.cast());
        // SAFETY: `State::native` keeps the window as long as the renderer has its surface.
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

impl HasDisplayHandle for Surface {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

type Told = Box<dyn FnMut()>;

pub struct State {
    app: AndroidApp,
    context: GpuContext,
    /// Dropped after the surface of the renderer that needs it.
    native: RefCell<Option<NativeWindow>>,
    renderer: RefCell<WgpuRenderer>,
    size: Cell<Size<DevicePixels>>,
    scale: Cell<f32>,
    insets: RefCell<WindowInsets>,
    active: Cell<bool>,
    visible: Cell<bool>,
    /// The next picture has to be complete, because the surface is new.
    fresh: Cell<bool>,
    handler: Cell<Option<PlatformInputHandler>>,
    on_frame: Callback<Box<dyn FnMut(RequestFrameOptions)>>,
    on_input: Callback<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>,
    on_active: Callback<Box<dyn FnMut(bool)>>,
    on_visible: Callback<Box<dyn FnMut(WindowVisibility)>>,
    on_resize: Callback<Box<dyn FnMut(Size<Pixels>, f32)>>,
    on_insets: Callback<Box<dyn FnMut(WindowInsets)>>,
    on_viewport: Callback<Told>,
    on_appearance: Callback<Told>,
}

impl State {
    pub fn new(app: AndroidApp, context: GpuContext) -> anyhow::Result<Self> {
        let native = app
            .native_window()
            .ok_or_else(|| anyhow::anyhow!("Android has not made the window yet"))?;
        let size = size_of(&native);
        let surface = Surface(native.ptr());
        let renderer = WgpuRenderer::new(context.clone(), &surface, config(size), None)?;
        let state = Self {
            scale: Cell::new(scale(&app)),
            app,
            context,
            native: RefCell::new(Some(native)),
            renderer: RefCell::new(renderer),
            size: Cell::new(size),
            insets: RefCell::default(),
            active: Cell::new(true),
            visible: Cell::new(true),
            fresh: Cell::new(true),
            handler: Cell::new(None),
            on_frame: Callback::default(),
            on_input: Callback::default(),
            on_active: Callback::default(),
            on_visible: Callback::default(),
            on_resize: Callback::default(),
            on_insets: Callback::default(),
            on_viewport: Callback::default(),
            on_appearance: Callback::default(),
        };
        let insets = state.find_insets();
        state.insets.replace(insets);
        Ok(state)
    }

    /// Whether there is something to draw on.
    pub fn shows(&self) -> bool {
        self.visible.get() && self.native.borrow().is_some()
    }

    pub fn scale(&self) -> f32 {
        self.scale.get()
    }

    /// The app is on the screen again.
    pub fn surface_came(&self) {
        let Some(native) = self.app.native_window() else {
            return;
        };
        let size = size_of(&native);
        let surface = Surface(native.ptr());
        let instance = self.context.borrow().as_ref().map(|c| c.instance.clone());
        let result = match instance {
            Some(instance) => {
                self.renderer
                    .borrow_mut()
                    .replace_surface(&surface, config(size), &instance)
            }
            None => self.renderer.borrow_mut().recover(&surface),
        };
        if let Err(e) = result {
            log::error!(target: "app", "The app cannot draw on the screen: {e:#}");
        }
        *self.native.borrow_mut() = Some(native);
        self.fresh.set(true);
        self.resized();
    }

    /// Android takes the surface back. It must not be used any more when this returns.
    pub fn surface_goes(&self) {
        self.renderer.borrow_mut().unconfigure_surface();
        *self.native.borrow_mut() = None;
    }

    /// The device was turned, or shares its screen with another app.
    pub fn resized(&self) {
        let Some(now) = self.native.borrow().as_ref().map(size_of) else {
            return;
        };
        let scale = scale(&self.app);
        if now != self.size.get() || scale != self.scale.get() {
            self.renderer.borrow_mut().update_drawable_size(now);
            self.size.set(now);
            self.scale.set(scale);
            self.on_resize.with(|told| told(self.logical(), scale));
        }
        self.follow_insets();
    }

    /// The keyboard and the bars of the system come and go without an event.
    pub fn follow_insets(&self) {
        let now = self.find_insets();
        if now != *self.insets.borrow() {
            self.insets.replace(now.clone());
            self.on_insets.with(|told| told(now));
            self.on_viewport.with(|told| told());
        }
    }

    fn find_insets(&self) -> WindowInsets {
        let (bars, keyboard) = java::insets(&self.app).unwrap_or_else(|| {
            // Before Android 11 both come as one.
            let (free, all) = (self.app.content_rect(), self.size.get());
            let bottom = all.height.0 - free.bottom;
            let covered = |bottom| [free.left, free.top, all.width.0 - free.right, bottom];
            match bottom > all.height.0 / 5 {
                true => (covered(0), [0, 0, 0, bottom]),
                false => (covered(bottom), [0; 4]),
            }
        });
        let edges = |[left, top, right, bottom]: java::Edges| {
            let logical = |n: i32| px(n.max(0) as f32 / self.scale.get());
            Edges {
                left: logical(left),
                top: logical(top),
                right: logical(right),
                bottom: logical(bottom),
            }
        };
        WindowInsets {
            safe_area: edges(bars),
            ime: edges(keyboard),
            ..Default::default()
        }
    }

    pub fn set_active(&self, active: bool) {
        if self.active.replace(active) != active {
            self.on_active.with(|told| told(active));
        }
    }

    pub fn set_visible(&self, visible: bool) {
        if self.visible.replace(visible) != visible {
            let now = self.visibility();
            self.on_visible.with(|told| told(now));
        }
    }

    pub fn appearance_changed(&self) {
        self.on_appearance.with(|told| told());
    }

    pub fn frame(&self) {
        let fresh = self.fresh.take();
        let options = RequestFrameOptions {
            require_presentation: fresh,
            force_render: fresh,
            ..Default::default()
        };
        self.on_frame.with(|draw| draw(options));
    }

    pub fn input(&self, input: PlatformInput) {
        let typed = match &input {
            PlatformInput::KeyDown(event) => event.keystroke.key_char.clone(),
            _ => None,
        };
        let result = self.on_input.with(|told| told(input));
        if let Some(text) = typed
            && result.is_none_or(|r| r.propagate)
            && let Some(mut handler) = self.handler.take()
        {
            handler.replace_text_in_range(None, &text);
            let newer = self.handler.take();
            self.handler.set(newer.or(Some(handler)));
        }
    }

    fn visibility(&self) -> WindowVisibility {
        match self.visible.get() {
            true => WindowVisibility::Visible,
            false => WindowVisibility::Hidden,
        }
    }

    fn logical(&self) -> Size<Pixels> {
        let (all, scale) = (self.size.get(), self.scale.get());
        size(
            px(all.width.0 as f32 / scale),
            px(all.height.0 as f32 / scale),
        )
    }
}

fn size_of(window: &NativeWindow) -> Size<DevicePixels> {
    size(
        DevicePixels(window.width().max(1)),
        DevicePixels(window.height().max(1)),
    )
}

/// Android counts in 160 dots per inch.
pub fn scale(app: &AndroidApp) -> f32 {
    app.config().density().map_or(1.0, |d| d as f32 / 160.0)
}

pub fn appearance(app: &AndroidApp) -> WindowAppearance {
    match app.config().ui_mode_night() {
        ndk::configuration::UiModeNight::Yes => WindowAppearance::Dark,
        _ => WindowAppearance::Light,
    }
}

fn config(size: Size<DevicePixels>) -> WgpuSurfaceConfig {
    WgpuSurfaceConfig {
        size,
        transparent: false,
        preferred_present_mode: None,
    }
}

pub struct AndroidWindow(pub Rc<State>);

impl HasWindowHandle for AndroidWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let native = self.0.native.borrow();
        let native = native.as_ref().ok_or(HandleError::Unavailable)?;
        let handle = AndroidNdkWindowHandle::new(native.ptr().cast());
        // SAFETY: the window is there now. Whoever keeps the handle has to look again after a pause of the app.
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

impl HasDisplayHandle for AndroidWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: this kind of handle holds nothing.
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Android(AndroidDisplayHandle::new()))
        })
    }
}

impl PlatformWindow for AndroidWindow {
    fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(Point::default(), self.0.logical())
    }
    fn is_maximized(&self) -> bool {
        false
    }
    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Fullscreen(self.bounds())
    }
    fn content_size(&self) -> Size<Pixels> {
        self.0.logical()
    }
    fn resize(&mut self, _: Size<Pixels>) {}
    fn scale_factor(&self) -> f32 {
        self.0.scale.get()
    }
    fn appearance(&self) -> WindowAppearance {
        appearance(&self.0.app)
    }
    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(Rc::new(Display(self.0.logical())))
    }
    fn mouse_position(&self) -> Point<Pixels> {
        Point::default()
    }
    fn modifiers(&self) -> Modifiers {
        Modifiers::default()
    }
    fn capslock(&self) -> Capslock {
        Capslock::default()
    }
    fn set_input_handler(&mut self, handler: PlatformInputHandler) {
        self.0.handler.set(Some(handler));
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.0.handler.take()
    }
    fn prompt(
        &self,
        _: PromptLevel,
        _: &str,
        _: Option<&str>,
        _: &[PromptButton],
    ) -> Option<oneshot::Receiver<usize>> {
        // GPUI draws the question itself.
        None
    }
    fn activate(&self) {}
    fn is_active(&self) -> bool {
        self.0.active.get()
    }
    fn visibility(&self) -> WindowVisibility {
        self.0.visibility()
    }
    fn is_hovered(&self) -> bool {
        false
    }
    fn background_appearance(&self) -> WindowBackgroundAppearance {
        WindowBackgroundAppearance::Opaque
    }
    fn set_title(&mut self, _: &str) {}
    fn set_background_appearance(&self, _: WindowBackgroundAppearance) {}
    fn minimize(&self) {}
    fn zoom(&self) {}
    fn toggle_fullscreen(&self) {}
    fn is_fullscreen(&self) -> bool {
        true
    }
    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        self.0.on_frame.set(callback);
    }
    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.0.on_input.set(callback);
    }
    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.0.on_active.set(callback);
    }
    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>) {
        self.0.on_visible.set(callback);
    }
    fn on_hover_status_change(&self, _: Box<dyn FnMut(bool)>) {}
    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.on_resize.set(callback);
    }
    fn on_moved(&self, _: Told) {}
    fn on_display_changed(&self, _: Told) {}
    fn on_should_close(&self, _: Box<dyn FnMut() -> bool>) {}
    fn on_hit_test_window_control(&self, _: Box<dyn FnMut() -> Option<WindowControlArea>>) {}
    fn on_close(&self, _: Box<dyn FnOnce()>) {}
    fn on_appearance_changed(&self, callback: Told) {
        self.0.on_appearance.set(callback);
    }
    fn on_visual_viewport_changed(&self, callback: Told) {
        self.0.on_viewport.set(callback);
    }
    fn draw(&self, scene: &Scene) {
        let native = self.0.native.borrow();
        let Some(native) = native.as_ref() else {
            return;
        };
        let mut renderer = self.0.renderer.borrow_mut();
        if renderer.device_lost() {
            if let Err(e) = renderer.recover(&Surface(native.ptr())) {
                log::warn!(target: "app", "The graphics chip does not answer yet: {e:#}");
            }
            self.0.fresh.set(true);
            return;
        }
        renderer.draw(scene);
        if renderer.needs_redraw() {
            self.0.fresh.set(true);
        }
    }
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0.renderer.borrow().sprite_atlas().clone()
    }
    fn is_subpixel_rendering_supported(&self) -> bool {
        // The dots of a phone lie in many ways, and the phone is turned.
        false
    }
    fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.0.renderer.borrow().gpu_specs()
    }
    fn update_ime_position(&self, _: Bounds<Pixels>) {}
    fn insets(&self) -> WindowInsets {
        self.0.insets.borrow().clone()
    }
    fn on_insets_changed(&self, callback: Box<dyn FnMut(WindowInsets)>) {
        self.0.on_insets.set(callback);
    }
    fn show_soft_keyboard(&self) {
        self.0.app.show_soft_input(false);
    }
    fn hide_soft_keyboard(&self) {
        self.0.app.hide_soft_input(false);
    }
}

/// The screen of the device.
#[derive(Debug)]
pub struct Display(pub Size<Pixels>);

impl PlatformDisplay for Display {
    fn id(&self) -> DisplayId {
        DisplayId::new(0)
    }
    fn uuid(&self) -> anyhow::Result<uuid::Uuid> {
        Ok(uuid::Uuid::nil())
    }
    fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(Point::default(), self.0)
    }
    fn refresh_interval(&self) -> Option<Duration> {
        None
    }
}
