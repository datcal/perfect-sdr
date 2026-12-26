// SPDX-License-Identifier: MPL-2.0

//! The app as GPUI sees it, and the loop that waits for what happens.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ffi::{OsString, c_long, c_void};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use android_activity::input::{InputEvent, MotionAction, MotionEvent};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent, WindowManagerFlags};
use anyhow::{Result, anyhow};
use futures_channel::oneshot;
use gpui::{
    Action, ActivityGuard, AnyWindowHandle, AppLifecyclePhase, BackgroundExecutor, ClipboardItem,
    CursorStyle, DummyKeyboardMapper, ForegroundExecutor, Keymap, Menu, MenuItem, OperatingSystem,
    PathPromptOptions, Platform, PlatformDisplay, PlatformInfo, PlatformInput,
    PlatformKeyboardLayout, PlatformKeyboardMapper, PlatformTarget, PlatformTextSystem,
    PlatformWindow, Task, ThermalState, TouchEvent, TouchId, TouchPhase, WindowAppearance,
    WindowParams, point, px, size,
};
use gpui_renderer_wgpu::{CosmicTextSystem, GpuContext};

use crate::tasks::{Dispatcher, Tasks};
use crate::window::{self, AndroidWindow, Display, State};
use crate::{java, keys};

/// Letters and signs that the fonts of the app have not got.
const FONTS: [&str; 3] = [
    "/system/fonts/Roboto-Regular.ttf",
    "/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf",
    "/system/fonts/DroidSansMono.ttf",
];
/// How often the edges covered by the system are looked up.
const LOOK: Duration = Duration::from_millis(100);
/// Tasks may start new ones. After so long the fingers and the picture have their turn.
const TURN: Duration = Duration::from_millis(8);

pub struct AndroidPlatform {
    app: AndroidApp,
    background: BackgroundExecutor,
    foreground: ForegroundExecutor,
    tasks: Arc<Tasks>,
    text: Arc<dyn PlatformTextSystem>,
    context: GpuContext,
    window: RefCell<Option<(AnyWindowHandle, Rc<State>)>>,
    ends: Cell<bool>,
    on_quit: Cell<Option<Box<dyn FnMut() -> bool>>>,
    on_phase: Cell<Option<Box<dyn FnMut(AppLifecyclePhase)>>>,
    on_memory: Cell<Option<Box<dyn FnMut()>>>,
}

thread_local! {
    /// The display is ready for the next picture.
    static FRAME: Cell<bool> = const { Cell::new(false) };
}

extern "C" fn frame(_: c_long, _: *mut c_void) {
    FRAME.set(true);
}

/// Asks for [`FRAME`] at the next picture of the display. It comes while the loop sleeps.
fn ask_frame() {
    // SAFETY: the thread has a looper, made by `android_activity`, and the function needs no data.
    unsafe {
        let choreographer = ndk_sys::AChoreographer_getInstance();
        if !choreographer.is_null() {
            // The newer way needs Android 10.
            #[allow(deprecated)]
            ndk_sys::AChoreographer_postFrameCallback(
                choreographer,
                Some(frame),
                std::ptr::null_mut(),
            );
        }
    }
}

impl AndroidPlatform {
    pub fn new(app: AndroidApp) -> Self {
        let (dispatcher, tasks) = Dispatcher::new(app.create_waker());
        let dispatcher = Arc::new(dispatcher);
        let text = CosmicTextSystem::new_without_system_fonts("Roboto");
        let fonts = FONTS.iter().filter_map(|path| std::fs::read(path).ok());
        if let Err(e) = text.add_fonts(fonts.map(Cow::Owned).collect()) {
            log::error!(target: "app", "The fonts of Android cannot be loaded: {e:#}");
        }
        Self {
            app,
            background: BackgroundExecutor::new(dispatcher.clone()),
            foreground: ForegroundExecutor::new(dispatcher),
            tasks: tasks,
            text: Arc::new(text),
            context: GpuContext::default(),
            window: RefCell::new(None),
            ends: Cell::new(false),
            on_quit: Cell::new(None),
            on_phase: Cell::new(None),
            on_memory: Cell::new(None),
        }
    }

    fn state(&self) -> Option<Rc<State>> {
        self.window.borrow().as_ref().map(|w| w.1.clone())
    }

    fn phase(&self, phase: AppLifecyclePhase) {
        tell(&self.on_phase, |told| told(phase));
    }

    fn happened(&self, event: &MainEvent) {
        let state = self.state();
        match event {
            MainEvent::Start => {
                if let Some(state) = &state {
                    state.set_visible(true);
                }
                self.phase(AppLifecyclePhase::Foreground);
            }
            MainEvent::Resume { .. } => self.phase(AppLifecyclePhase::Active),
            MainEvent::Pause => self.phase(AppLifecyclePhase::Inactive),
            MainEvent::Stop => {
                if let Some(state) = &state {
                    state.set_visible(false);
                }
                self.phase(AppLifecyclePhase::Background);
            }
            MainEvent::LowMemory => {
                tell(&self.on_memory, |told| told());
            }
            MainEvent::Destroy => self.ends.set(true),
            _ => {}
        }
        let Some(state) = state else { return };
        match event {
            MainEvent::InitWindow { .. } => state.surface_came(),
            // Android waits until this returns, so the surface has to be given back here.
            MainEvent::TerminateWindow { .. } => state.surface_goes(),
            MainEvent::WindowResized { .. }
            | MainEvent::RedrawNeeded { .. }
            | MainEvent::ContentRectChanged { .. }
            | MainEvent::InsetsChanged { .. } => state.resized(),
            MainEvent::ConfigChanged { .. } => {
                state.resized();
                state.appearance_changed();
            }
            MainEvent::GainedFocus => state.set_active(true),
            MainEvent::LostFocus => state.set_active(false),
            _ => {}
        }
    }

    fn read_input(&self) {
        let Some(state) = self.state() else { return };
        let mut inputs = Vec::new();
        match self.app.input_events_iter() {
            Ok(mut events) => {
                while events.next(|event| match event {
                    InputEvent::MotionEvent(event) => {
                        touches(event, state.scale(), &mut inputs);
                        InputStatus::Handled
                    }
                    InputEvent::KeyEvent(event) => match keys::input(&self.app, event) {
                        Some(input) => {
                            inputs.push(input);
                            InputStatus::Handled
                        }
                        // Such as the keys for the volume.
                        None => InputStatus::Unhandled,
                    },
                    _ => InputStatus::Unhandled,
                }) {}
            }
            Err(e) => log::warn!(target: "app", "Fingers and keys cannot be read: {e}"),
        }
        for input in inputs {
            state.input(input);
        }
    }

    /// Returns whether some are left.
    fn run_tasks(&self) -> bool {
        let start = Instant::now();
        loop {
            match self.tasks.next() {
                Some(task) => task.run(),
                None => return false,
            };
            if start.elapsed() > TURN {
                return true;
            }
        }
    }

    fn poll(&self, timeout: Option<Duration>) {
        self.app.poll_events(timeout, |event| {
            if let PollEvent::Main(event) = event {
                self.happened(&event);
            }
        });
    }
}

/// Calls what GPUI has registered, which may register another one meanwhile.
fn tell<T>(slot: &Cell<Option<T>>, call: impl FnOnce(&mut T)) {
    if let Some(mut told) = slot.take() {
        call(&mut told);
        let newer = slot.take();
        slot.set(newer.or(Some(told)));
    }
}

fn touches(event: &MotionEvent, scale: f32, inputs: &mut Vec<PlatformInput>) {
    let action = event.action();
    let (phase, only) = match action {
        MotionAction::Down | MotionAction::PointerDown => {
            (TouchPhase::Started, Some(event.pointer_index()))
        }
        MotionAction::Up | MotionAction::PointerUp => {
            (TouchPhase::Ended, Some(event.pointer_index()))
        }
        MotionAction::Move => (TouchPhase::Moved, None),
        MotionAction::Cancel => (TouchPhase::Cancelled, None),
        _ => return,
    };
    for pointer in event.pointers() {
        if only.is_some_and(|index| index != pointer.pointer_index()) {
            continue;
        }
        inputs.push(PlatformInput::Touch(TouchEvent {
            id: TouchId(pointer.pointer_id() as u64),
            phase,
            position: point(px(pointer.x() / scale), px(pointer.y() / scale)),
            predicted_position: None,
            force: None,
        }));
    }
}

struct Layout;

impl PlatformKeyboardLayout for Layout {
    fn id(&self) -> &str {
        "android"
    }
    fn name(&self) -> &str {
        "Android"
    }
}

fn not_yet<T>(what: &str) -> oneshot::Receiver<Result<T>> {
    let (answer, receiver) = oneshot::channel();
    let _ = answer.send(Err(anyhow!("{what} is not possible on Android yet")));
    receiver
}

impl Platform for AndroidPlatform {
    fn platform_info(&self) -> PlatformInfo {
        PlatformInfo {
            os: OperatingSystem::Android,
            target: PlatformTarget::Native,
        }
    }
    fn background_executor(&self) -> BackgroundExecutor {
        self.background.clone()
    }
    fn foreground_executor(&self) -> ForegroundExecutor {
        self.foreground.clone()
    }
    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.text.clone()
    }

    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) {
        // Listening for a long time without touching the screen is normal use.
        self.app.set_window_flags(
            WindowManagerFlags::KEEP_SCREEN_ON,
            WindowManagerFlags::empty(),
        );
        while self.app.native_window().is_none() {
            self.poll(None);
            if self.ends.get() {
                return;
            }
        }
        on_finish_launching();
        let (mut asked, mut looked, mut more) = (false, Instant::now(), true);
        while !self.ends.get() {
            if !asked && self.state().is_some_and(|s| s.shows()) {
                ask_frame();
                asked = true;
            }
            self.poll(more.then_some(Duration::ZERO));
            self.read_input();
            more = self.run_tasks();
            if FRAME.take() {
                asked = false;
                if let Some(state) = self.state().filter(|s| s.shows()) {
                    if looked.elapsed() > LOOK {
                        state.follow_insets();
                        looked = Instant::now();
                    }
                    state.frame();
                }
            }
        }
        tell(&self.on_quit, |told| {
            told();
        });
    }

    fn quit(&self) {
        self.ends.set(true);
    }
    fn restart(&self, _: Option<PathBuf>, _: Vec<OsString>) {}
    fn activate(&self, _: bool) {}
    fn hide(&self) {}
    fn hide_other_apps(&self) {}
    fn unhide_other_apps(&self) {}

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        self.primary_display().into_iter().collect()
    }
    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        let native = self.app.native_window()?;
        let scale = window::scale(&self.app);
        Some(Rc::new(Display(size(
            px(native.width() as f32 / scale),
            px(native.height() as f32 / scale),
        ))))
    }
    fn on_displays_changed(&self, _: Box<dyn FnMut()>) {}
    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.window.borrow().as_ref().map(|w| w.0)
    }
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        _: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        if self.window.borrow().is_some() {
            return Err(anyhow!("There is room for one window only"));
        }
        let state = Rc::new(State::new(self.app.clone(), self.context.clone())?);
        *self.window.borrow_mut() = Some((handle, state.clone()));
        Ok(Box::new(AndroidWindow(state)))
    }
    fn window_appearance(&self) -> WindowAppearance {
        window::appearance(&self.app)
    }

    fn open_url(&self, url: &str) {
        java::open(&self.app, url);
    }
    fn on_open_urls(&self, _: Box<dyn FnMut(Vec<String>)>) {}
    fn register_url_scheme(&self, _: &str) -> Task<Result<()>> {
        // The manifest does that.
        Task::ready(Ok(()))
    }
    fn prompt_for_paths(
        &self,
        _: PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
        not_yet("Choosing a file")
    }
    fn prompt_for_new_path(
        &self,
        _: &Path,
        _: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>> {
        not_yet("Choosing a place for a file")
    }
    fn can_select_mixed_files_and_dirs(&self) -> bool {
        false
    }
    fn reveal_path(&self, _: &Path) {}
    fn open_with_system(&self, _: &Path) {}

    fn on_quit(&self, callback: Box<dyn FnMut() -> bool>) {
        self.on_quit.set(Some(callback));
    }
    fn on_reopen(&self, _: Box<dyn FnMut()>) {}
    fn on_system_sleep(&self, _: Box<dyn FnMut()>) {}
    fn on_system_wake(&self, _: Box<dyn FnMut()>) {}
    fn on_app_lifecycle(&self, callback: Box<dyn FnMut(AppLifecyclePhase)>) {
        self.on_phase.set(Some(callback));
    }
    fn on_memory_warning(&self, callback: Box<dyn FnMut()>) {
        self.on_memory.set(Some(callback));
    }

    fn set_menus(&self, _: Vec<Menu>, _: &Keymap) {}
    fn set_dock_menu(&self, _: Vec<MenuItem>, _: &Keymap) {}
    fn on_app_menu_action(&self, _: Box<dyn FnMut(&dyn Action)>) {}
    fn on_will_open_app_menu(&self, _: Box<dyn FnMut()>) {}
    fn on_validate_app_menu_command(&self, _: Box<dyn FnMut(&dyn Action) -> bool>) {}

    fn thermal_state(&self) -> ThermalState {
        ThermalState::Nominal
    }
    fn on_thermal_state_change(&self, _: Box<dyn FnMut()>) {}
    fn prevent_idle_sleep(&self, _: &str) -> Task<Result<ActivityGuard>> {
        // The screen stays on anyway, see `run`.
        Task::ready(Ok(ActivityGuard::noop()))
    }

    fn app_path(&self) -> Result<PathBuf> {
        Ok(std::env::current_exe()?)
    }
    fn path_for_auxiliary_executable(&self, _: &str) -> Result<PathBuf> {
        Err(anyhow!("There are no other programs in an app"))
    }

    fn set_cursor_style(&self, _: CursorStyle) {}
    fn hide_cursor_until_mouse_moves(&self) {}
    fn is_cursor_visible(&self) -> bool {
        false
    }
    fn should_auto_hide_scrollbars(&self) -> bool {
        true
    }

    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        java::copied(&self.app).map(ClipboardItem::new_string)
    }
    fn write_to_clipboard(&self, item: ClipboardItem) {
        if let Some(text) = item.text() {
            java::copy(&self.app, &text);
        }
    }

    fn write_credentials(&self, _: &str, _: &str, _: &[u8]) -> Task<Result<()>> {
        Task::ready(Err(anyhow!("Passwords are not kept on Android yet")))
    }
    fn read_credentials(&self, _: &str) -> Task<Result<Option<(String, Vec<u8>)>>> {
        Task::ready(Ok(None))
    }
    fn delete_credentials(&self, _: &str) -> Task<Result<()>> {
        Task::ready(Ok(()))
    }

    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(Layout)
    }
    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(DummyKeyboardMapper)
    }
    fn on_keyboard_layout_change(&self, _: Box<dyn FnMut()>) {}
}
