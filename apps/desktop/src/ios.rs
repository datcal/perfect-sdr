// SPDX-License-Identifier: MPL-2.0

//! What an app on an iPad has to ask the system for itself, because GPUI does not do it: sound with the mute switch on,
//! zooming with two fingers and choosing files.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use block2::RcBlock;
use gpui::{Pixels, Point, point, px};
use gpui_platform_ios::{StatusBarContentStyle, ios::set_status_bar_style};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayAndRecord,
    AVAudioSessionCategoryPlayback, AVAudioSessionRecordPermission,
};
use objc2_foundation::{
    NSArray, NSData, NSError, NSSet, NSString, NSURL, NSURLBookmarkCreationOptions,
    NSURLBookmarkResolutionOptions,
};
use objc2_ui_kit::{
    UIActivityViewController, UIApplication, UIDocumentPickerDelegate,
    UIDocumentPickerViewController, UIEvent, UIGestureRecognizer, UIGestureRecognizerState,
    UIPasteboard, UITouch, UITouchPhase, UIViewController, UIWindowScene,
};
use objc2_uniform_type_identifiers::{UTTypeFolder, UTTypeItem};

/// What the person did in a way that GPUI does not report.
pub enum Event {
    /// Two fingers around this place. The factor is the one since the last event.
    Pinch(Point<Pixels>, f64),
    /// The window to choose a file was closed, with a file or without.
    Chosen(Option<PathBuf>),
    /// The folder that was chosen at an earlier start is open again.
    Reopened(PathBuf),
    /// The microphone can be opened now, after [`ask_microphone`].
    Microphone,
    Problem(String),
}

/// What the window to choose a file is for.
pub enum Choice<'a> {
    Open,
    Folder,
    /// Puts a copy of this file where the person wants it.
    Save(&'a Path),
}

static REOPENED: Mutex<Option<PathBuf>> = Mutex::new(None);
/// What became of [`ask_microphone`].
static MICROPHONE: Mutex<Option<Event>> = Mutex::new(None);
/// The system tells every sound that the session has changed, and a microphone that is open by then is closed again.
const SETTLE: Duration = Duration::from_millis(500);

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static LISTENER: RefCell<Option<Retained<Listener>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PerfectSDRListener"]
    struct Listener;

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl UIDocumentPickerDelegate for Listener {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let url = urls.firstObject();
            if let Some(url) = &url {
                // A folder of another app is only open to this one after asking. It stays open until the app ends.
                // SAFETY: the address comes from the system.
                let open = unsafe { url.startAccessingSecurityScopedResource() };
                // Not `hasDirectoryPath`: that is false for the folders of a network drive.
                if open
                    && path_of(url).is_some_and(|p| p.is_dir())
                    && let Err(e) = remember(url)
                {
                    tell(Event::Problem(format!(
                        "The folder has to be chosen again at the next start: {e}"
                    )));
                }
            }
            tell(Event::Chosen(url.and_then(|u| path_of(&u))));
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _: &UIDocumentPickerViewController) {
            tell(Event::Chosen(None));
        }
    }
);

// Not `UIPinchGestureRecognizer`: the view of GPUI refuses every gesture but its own. This one only watches the fingers and
// never claims them.
define_class!(
    #[unsafe(super(UIGestureRecognizer))]
    #[thread_kind = MainThreadOnly]
    #[name = "PerfectSDRFingers"]
    #[ivars = Cell<Option<f64>>]
    struct Fingers;

    unsafe impl NSObjectProtocol for Fingers {}

    impl Fingers {
        #[unsafe(method(touchesBegan:withEvent:))]
        fn began(&self, _: &NSSet<UITouch>, event: &UIEvent) {
            self.ivars().set(None);
            self.follow(event);
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn moved(&self, _: &NSSet<UITouch>, event: &UIEvent) {
            self.follow(event);
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn ended(&self, _: &NSSet<UITouch>, event: &UIEvent) {
            self.lifted(event);
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn cancelled(&self, _: &NSSet<UITouch>, event: &UIEvent) {
            self.lifted(event);
        }
    }
);

impl Fingers {
    fn places(&self, event: &UIEvent) -> Vec<(f64, f64)> {
        let view = self.view();
        let touches = event.allTouches();
        let down = touches
            .iter()
            .flat_map(|t| t.iter())
            .filter(|t| !matches!(t.phase(), UITouchPhase::Ended | UITouchPhase::Cancelled));
        down.map(|t| t.locationInView(view.as_deref()))
            .map(|p| (p.x, p.y))
            .collect()
    }

    fn follow(&self, event: &UIEvent) {
        let &[a, b] = self.places(event).as_slice() else {
            self.ivars().set(None);
            return;
        };
        // Two fingers side by side are never closer than this.
        let distance = (a.0 - b.0).hypot(a.1 - b.1).max(20.0);
        let factor = self
            .ivars()
            .replace(Some(distance))
            .map_or(1.0, |d| distance / d);
        let middle = point(
            px(((a.0 + b.0) / 2.0) as f32),
            px(((a.1 + b.1) / 2.0) as f32),
        );
        tell(Event::Pinch(middle, factor));
    }

    fn lifted(&self, event: &UIEvent) {
        self.ivars().set(None);
        if self.places(event).is_empty() {
            // Ready for the next fingers.
            // SAFETY: a subclass may set its state, and this one is in the state `Possible`.
            let _: () = unsafe { msg_send![self, setState: UIGestureRecognizerState::Failed] };
        }
    }
}

fn tell(event: Event) {
    EVENTS.with_borrow_mut(|e| e.push(event));
}

fn path_of(url: &NSURL) -> Option<PathBuf> {
    url.path().map(|p| p.to_string().into())
}

/// Call once, when the app has started.
pub fn prepare() {
    set_status_bar_style(StatusBarContentStyle::Light);
    if let Some(main) = MainThreadMarker::new() {
        // Listening for a long time without touching the screen is normal use.
        UIApplication::sharedApplication(main).setIdleTimerDisabled(true);
    }
    listen_only();
}

/// The normal state: a radio is heard with the mute switch on, and with `UIBackgroundModes` also behind other apps.
pub fn listen_only() {
    // SAFETY: the session belongs to the whole app and always exists; the category is a constant of the system.
    let result = unsafe {
        let session = AVAudioSession::sharedInstance();
        match AVAudioSessionCategoryPlayback {
            Some(playback) => session.setCategory_error(playback),
            None => Ok(()),
        }
    };
    if let Err(e) = result {
        log::error!(target: "audio", "The kind of sound cannot be set: {e}");
    }
}

/// Asks the person for the microphone, the first time only, and lets the app record. [`Event::Microphone`] or
/// [`Event::Problem`] is the answer.
// The newer way to ask is not in the bindings that are used here.
#[allow(deprecated)]
pub fn ask_microphone() {
    // SAFETY: the session always exists.
    let session = unsafe { AVAudioSession::sharedInstance() };
    match unsafe { session.recordPermission() } {
        AVAudioSessionRecordPermission::Undetermined => {
            let answer = RcBlock::new(|allowed: Bool| open_microphone(allowed.as_bool()));
            // SAFETY: the block keeps nothing. `Info.plist` says what the microphone is for.
            unsafe { session.requestRecordPermission(&answer) };
        }
        permission => open_microphone(permission == AVAudioSessionRecordPermission::Granted),
    }
}

/// Goes on after the answer of the person. The system can take its time, so the window does not wait for it.
fn open_microphone(allowed: bool) {
    std::thread::spawn(move || {
        let event = if !allowed {
            Event::Problem(
                "The microphone is not allowed. Switch it on in the Settings app, under Perfect SDR"
                    .into(),
            )
        } else if let Err(e) = listen_and_speak() {
            let problem = e.localizedDescription();
            Event::Problem(format!("The microphone cannot be opened: {problem}"))
        } else {
            std::thread::sleep(SETTLE);
            Event::Microphone
        };
        if let Ok(mut answer) = MICROPHONE.lock() {
            *answer = Some(event);
        }
    });
}

/// The radio stays audible, from the speaker and not from an ear piece.
fn listen_and_speak() -> Result<(), Retained<NSError>> {
    let options = AVAudioSessionCategoryOptions::DefaultToSpeaker
        | AVAudioSessionCategoryOptions::AllowBluetoothA2DP;
    // SAFETY: as in `listen_only`. The session may be used in every thread.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        if let Some(both) = AVAudioSessionCategoryPlayAndRecord {
            session.setCategory_withOptions_error(both, options)?;
        }
        // Without this a session that already plays has a microphone without a sample rate.
        session.setActive_error(true)
    }
}

/// What happened since the last call. Listens from the first call on that finds a window.
pub fn events() -> Vec<Event> {
    if LISTENER.with_borrow(|l| l.is_none()) {
        listen();
    }
    let reopened = REOPENED.lock().ok().and_then(|mut folder| folder.take());
    let reopened = reopened.map(Event::Reopened);
    let microphone = MICROPHONE.lock().ok().and_then(|mut e| e.take());
    EVENTS
        .take()
        .into_iter()
        .chain(reopened)
        .chain(microphone)
        .collect()
}

fn listen() -> Option<()> {
    let main = MainThreadMarker::new()?;
    let view = controller(main)?.view()?;
    let listener = Listener::alloc(main).set_ivars(());
    // SAFETY: `NSObject` has this initializer.
    let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
    let fingers = Fingers::alloc(main).set_ivars(Cell::new(None));
    // SAFETY: a recognizer without a target is allowed.
    let fingers: Retained<Fingers> = unsafe {
        msg_send![super(fingers), initWithTarget: None::<&AnyObject>, action: None::<Sel>]
    };
    fingers.setCancelsTouchesInView(false);
    fingers.setDelaysTouchesEnded(false);
    // Otherwise the system hides the second finger.
    view.setMultipleTouchEnabled(true);
    view.addGestureRecognizer(&fingers);
    let_fields_paste();
    LISTENER.set(Some(listener));
    Some(())
}

/// The text or the address that was copied. GPUI does not see an address that Safari copied as a link.
pub fn copied() -> Option<String> {
    let board = UIPasteboard::generalPasteboard();
    // SAFETY: both only read, on the main thread, where the window is drawn.
    unsafe {
        board.string().map(|text| text.to_string()).or_else(|| {
            let address = board.URL()?.absoluteString()?;
            Some(address.to_string())
        })
    }
}

/// The keyboard on the screen offers to paste only if the field can do it, and the one of GPUI cannot.
fn let_fields_paste() {
    extern "C-unwind" fn paste(field: &AnyObject, _: Sel, _: *mut AnyObject) {
        if let Some(text) = copied() {
            // SAFETY: every field that takes keys has this method.
            let _: () = unsafe { msg_send![field, insertText: &*NSString::from_str(&text)] };
        }
    }
    let Some(class) = AnyClass::get(c"GPUITextInputView") else {
        return;
    };
    let paste: extern "C-unwind" fn(&'static AnyObject, Sel, *mut AnyObject) = paste;
    // SAFETY: the function takes what the types say: an object, the name of the method and the sender.
    unsafe {
        objc2::ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            objc2::sel!(paste:),
            std::mem::transmute::<
                extern "C-unwind" fn(&'static AnyObject, Sel, *mut AnyObject),
                unsafe extern "C-unwind" fn(),
            >(paste),
            c"v@:@".as_ptr(),
        );
    }
}

fn controller(main: MainThreadMarker) -> Option<Retained<UIViewController>> {
    UIApplication::sharedApplication(main)
        .connectedScenes()
        .iter()
        .find_map(|scene| scene.downcast_ref::<UIWindowScene>()?.keyWindow())?
        .rootViewController()
}

/// Opens the window to choose a file. The answer comes as [`Event::Chosen`].
pub fn choose(choice: Choice) -> Result<(), String> {
    let main = MainThreadMarker::new().ok_or("not on the main thread")?;
    let listener = LISTENER.with_borrow(|l| l.clone());
    let (Some(over), Some(listener)) = (controller(main), listener) else {
        return Err("The app has no window yet".into());
    };
    let picker = UIDocumentPickerViewController::alloc(main);
    let picker = match choice {
        // SAFETY: both are constants of the system.
        Choice::Open => UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
            picker,
            &NSArray::from_slice(&[unsafe { UTTypeItem }]),
            true,
        ),
        // SAFETY: as above.
        Choice::Folder => UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
            picker,
            &NSArray::from_slice(&[unsafe { UTTypeFolder }]),
            false,
        ),
        Choice::Save(path) => {
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            let urls = NSArray::from_retained_slice(&[url]);
            UIDocumentPickerViewController::initForExportingURLs_asCopy(picker, &urls, true)
        }
    };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
    over.presentViewController_animated_completion(&picker, true, None);
    Ok(())
}

/// Opens the window in which a file can be sent to another app or person. Only for a phone: on an iPad the window
/// needs a place it belongs to.
pub fn share(path: &Path) -> Result<(), String> {
    let main = MainThreadMarker::new().ok_or("not on the main thread")?;
    let over = controller(main).ok_or("The app has no window yet")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let items = NSArray::from_retained_slice(&[Retained::into_super(Retained::into_super(url))]);
    // SAFETY: an address of a file is one of the things that can be shared.
    let window = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(main),
            &items,
            None,
        )
    };
    over.presentViewController_animated_completion(&window, true, None);
    Ok(())
}

/// The permission to use a chosen folder, for the next start.
fn permission() -> Option<PathBuf> {
    Some(crate::config::folder()?.join("sync-folder.bookmark"))
}

fn remember(url: &NSURL) -> Result<(), String> {
    let data = url
        .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
            NSURLBookmarkCreationOptions(0),
            None,
            None,
        )
        .map_err(|e| e.localizedDescription().to_string())?;
    let file = permission().ok_or("there is no home folder")?;
    std::fs::write(file, data.to_vec()).map_err(|e| e.to_string())
}

/// Opens the folder that was chosen at an earlier start. Beside the app, because a drive in the network can be slow or away.
pub fn reopen_folder() {
    std::thread::spawn(|| {
        let folder = chosen_folder();
        if let Ok(mut reopened) = REOPENED.lock() {
            *reopened = folder;
        }
    });
}

/// It can have another path now.
fn chosen_folder() -> Option<PathBuf> {
    let data = NSData::from_vec(std::fs::read(permission()?).ok()?);
    let mut stale = Bool::NO;
    // SAFETY: `stale` outlives the call.
    let url = unsafe {
        NSURL::initByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
            NSURL::alloc(),
            &data,
            NSURLBookmarkResolutionOptions(0),
            None,
            &mut stale,
        )
    }
    .ok()?;
    // SAFETY: the address comes from the system.
    if !unsafe { url.startAccessingSecurityScopedResource() } {
        return None;
    }
    if stale.as_bool() {
        // The old permission still worked this time.
        let _ = remember(&url);
    }
    let path = path_of(&url);
    // The folder stays open until the app ends.
    std::mem::forget(url);
    path
}
