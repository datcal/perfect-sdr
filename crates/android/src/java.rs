// SPDX-License-Identifier: MPL-2.0

//! The few things that Android offers in Java only.

use android_activity::AndroidApp;
use jni::objects::{JObject, JString, JValue};
use jni::{Env, JavaVM, jni_sig, jni_str};

type Result<T> = jni::errors::Result<T>;

/// `WindowInsets.Type`: status bar, navigation bar and caption bar, and the hole of a camera.
const BARS: i32 = 1 | 2 | 4 | 128;
const KEYBOARD: i32 = 8;

/// Pixels that are covered at the left, top, right and bottom.
pub type Edges = [i32; 4];

/// Runs something with the activity. A Java exception ends in the log and not in a crash.
fn with<T>(app: &AndroidApp, work: impl FnOnce(&mut Env, &JObject) -> Result<T>) -> Option<T> {
    // SAFETY: both pointers come from the system. The reference to the activity is not deleted, `JObject` has no drop.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let result = vm.attach_current_thread(|env| {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        let result = work(env, &activity);
        if result.is_err() {
            env.exception_clear();
        }
        result
    });
    result
        .inspect_err(|e| log::warn!(target: "app", "Android did not answer: {e}"))
        .ok()
}

/// What the bars of the system and the keyboard cover. Nothing before Android 11, which cannot tell.
pub fn insets(app: &AndroidApp) -> Option<(Edges, Edges)> {
    if AndroidApp::sdk_version() < 30 {
        return None;
    }
    with(app, |env, activity| {
        let window = env
            .call_method(
                activity,
                jni_str!("getWindow"),
                jni_sig!("()Landroid/view/Window;"),
                &[],
            )?
            .l()?;
        let view = env
            .call_method(
                &window,
                jni_str!("getDecorView"),
                jni_sig!("()Landroid/view/View;"),
                &[],
            )?
            .l()?;
        let insets = env
            .call_method(
                &view,
                jni_str!("getRootWindowInsets"),
                jni_sig!("()Landroid/view/WindowInsets;"),
                &[],
            )?
            .l()?;
        if insets.is_null() {
            return Ok(None);
        }
        let mut edges = |kind: i32| -> Result<Edges> {
            let found = env
                .call_method(
                    &insets,
                    jni_str!("getInsets"),
                    jni_sig!("(I)Landroid/graphics/Insets;"),
                    &[JValue::Int(kind)],
                )?
                .l()?;
            let mut side = |name| env.get_field(&found, name, jni_sig!("I"))?.i();
            Ok([
                side(jni_str!("left"))?,
                side(jni_str!("top"))?,
                side(jni_str!("right"))?,
                side(jni_str!("bottom"))?,
            ])
        };
        Ok(Some((edges(BARS)?, edges(KEYBOARD)?)))
    })
    .flatten()
}

fn clipboard<'a>(env: &mut Env<'a>, activity: &JObject) -> Result<JObject<'a>> {
    let name = env.new_string("clipboard")?;
    env.call_method(
        activity,
        jni_str!("getSystemService"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
        &[JValue::Object(&name)],
    )?
    .l()
}

pub fn copied(app: &AndroidApp) -> Option<String> {
    with(app, |env, activity| {
        let board = clipboard(env, activity)?;
        let clip = env
            .call_method(
                &board,
                jni_str!("getPrimaryClip"),
                jni_sig!("()Landroid/content/ClipData;"),
                &[],
            )?
            .l()?;
        if clip.is_null() {
            return Ok(None);
        }
        let item = env
            .call_method(
                &clip,
                jni_str!("getItemAt"),
                jni_sig!("(I)Landroid/content/ClipData$Item;"),
                &[JValue::Int(0)],
            )?
            .l()?;
        // Also makes a text out of an address that was copied as a link.
        let text = env
            .call_method(
                &item,
                jni_str!("coerceToText"),
                jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"),
                &[JValue::Object(activity)],
            )?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let text = env
            .call_method(
                &text,
                jni_str!("toString"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        Ok(Some(env.cast_local::<JString>(text)?.to_string()))
    })
    .flatten()
}

pub fn copy(app: &AndroidApp, text: &str) {
    with(app, |env, activity| {
        let board = clipboard(env, activity)?;
        let (label, text) = (env.new_string("Perfect SDR")?, env.new_string(text)?);
        let clip = env
            .call_static_method(
                jni_str!("android/content/ClipData"),
                jni_str!("newPlainText"),
                jni_sig!(
                    "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"
                ),
                &[JValue::Object(&label), JValue::Object(&text)],
            )?
            .l()?;
        env.call_method(
            &board,
            jni_str!("setPrimaryClip"),
            jni_sig!("(Landroid/content/ClipData;)V"),
            &[JValue::Object(&clip)],
        )?;
        Ok(())
    });
}

/// Opens an address in the app that is made for it, such as the browser.
pub fn open(app: &AndroidApp, address: &str) {
    with(app, |env, activity| {
        let address = env.new_string(address)?;
        let address = env
            .call_static_method(
                jni_str!("android/net/Uri"),
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&address)],
            )?
            .l()?;
        let action = env.new_string("android.intent.action.VIEW")?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"),
            &[JValue::Object(&action), JValue::Object(&address)],
        )?;
        env.call_method(
            activity,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    });
}
