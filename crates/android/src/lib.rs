// SPDX-License-Identifier: MPL-2.0

//! What GPUI 0.3 has not got on Android yet: a window, fingers, the keyboard and the clipboard.
//!
//! The app is one native library in a `NativeActivity`. Android calls `android_main` in a thread of its own, and that thread
//! is the main thread of GPUI. It sleeps in the looper until there is an event, a task or the next picture of the display.

#![cfg(target_os = "android")]

mod java;
mod keys;
mod platform;
mod tasks;
mod window;

use std::path::PathBuf;
use std::rc::Rc;

pub use android_activity::AndroidApp;

/// Call first in `android_main`. Sends the log to `adb logcat` until the app starts its own, and tells the rest of the
/// program where it may keep files, because Android sets neither HOME nor TMPDIR.
pub fn prepare(app: &AndroidApp) {
    let Some(files) = app.internal_data_path() else {
        return;
    };
    let cache = files
        .parent()
        .map_or_else(|| files.join("cache"), |p| p.join("cache"));
    let _ = std::fs::create_dir_all(&cache);
    // SAFETY: no other thread of this library runs yet, and Java does not read the environment.
    unsafe {
        std::env::set_var("HOME", &files);
        std::env::set_var("TMPDIR", &cache);
    }
}

/// The folder of the app that the person reaches with a computer on USB. The settings are not there.
pub fn shared_folder(app: &AndroidApp) -> Option<PathBuf> {
    app.external_data_path()
}

pub fn application(app: AndroidApp) -> gpui::Application {
    gpui::Application::with_platform(Rc::new(platform::AndroidPlatform::new(app)))
}
