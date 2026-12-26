// SPDX-License-Identifier: MPL-2.0

//! The error log: a file on this device with what went wrong, so that it can still be read after the app was closed.
//!
//! Everything that uses the `log` crate ends up here, also the libraries and the engine. Passwords, the callsign, the
//! place and the names of computers are taken out before a line is written. The log itself is never sent; `report.rs`
//! makes a report of every error, which has much less in it.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use gpui::{Context, Div, div, prelude::*, px, rgb};
use log::{Level, LevelFilter, Log, Metadata, Record};
use serde_json::{Value, json};

use crate::report::{self, Address, Queue};
use crate::station::*;
use crate::theme::*;
use crate::{config, files, sound, sync, transceiver};

pub const PAGE: &str = "Error log";
/// Named differently up to version 0.19, when it was only about the person's own server. Who had that on has not agreed to
/// anything else, so it is off again.
pub const SWITCH: &str = "Send error reports";
/// Contains a key, so it is treated like a password.
pub const ADDRESS: &str = "Address for errors";

const NAME: &str = "errors.txt";
const OLD: &str = "errors-old.txt";
/// The file is put aside when it is longer than this, and the one before is deleted.
const LONGEST: u64 = 1 << 20;
/// So much of a single message is kept.
const MESSAGE: usize = 8000;
/// The same message is not written again for this long, only counted.
const REPEAT: Duration = Duration::from_secs(600);

/// What the own parts of the app call themselves. Of everything else only warnings and errors are kept.
const AREAS: [&str; 14] = [
    "app",
    "audio",
    "crash",
    "files",
    "mcp",
    "pictures",
    "propagation",
    "radio",
    "recording",
    "satellites",
    "settings",
    "sync",
    "theme",
    "update",
];

/// The folder of the log. On an iPad the Files app shows it.
fn folder() -> Option<PathBuf> {
    if cfg!(target_os = "ios") {
        return files::folder(files::Folder::Documents).ok();
    }
    config::folder()
}

/// A text that must not get into the log, and what stands there instead.
type Private = (String, &'static str);

struct Journal {
    folder: PathBuf,
    file: Option<(File, u64)>,
    private: Vec<Private>,
    /// When a message was written last, and how often it came since.
    repeats: HashMap<String, (Instant, u32)>,
    errors: usize,
    queue: Queue,
}

static JOURNAL: Mutex<Option<Journal>> = Mutex::new(None);

/// Never waits for long: a crash inside of this file must not stop the app for good.
fn lock() -> Option<MutexGuard<'static, Option<Journal>>> {
    for _ in 0..100 {
        match JOURNAL.try_lock() {
            Ok(journal) => return Some(journal),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    None
}

fn with<T>(run: impl FnOnce(&mut Journal) -> T) -> Option<T> {
    lock()?.as_mut().map(run)
}

/// The same for the thread that sends the reports.
pub fn with_queue<T>(run: impl FnOnce(&mut Queue) -> T) -> Option<T> {
    with(|j| run(&mut j.queue))
}

struct Writer;

impl Log for Writer {
    fn enabled(&self, about: &Metadata) -> bool {
        about.level() <= Level::Warn
            || about.level() == Level::Info && AREAS.contains(&about.target())
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let text = record.args().to_string();
        if record.level() <= Level::Warn {
            // Not eprintln!, which ends the app when nobody can read the output any more, such as
            // on an iPad that was started from a Mac and then unplugged.
            let _ = writeln!(std::io::stderr(), "{}: {text}", record.target());
        }
        with(|j| j.note(record.level(), record.target(), &text));
    }

    fn flush(&self) {}
}

/// Starts the log. What happens before is not in it.
pub fn start() {
    let Some(folder) = folder() else { return };
    // The queue is not for the eyes of the person, so it is never in the Files app.
    let queue = Queue::new(config::folder().unwrap_or_else(|| folder.clone()));
    if let Some(mut journal) = lock() {
        *journal = Some(Journal::new(folder, queue));
    }
    if log::set_logger(&Writer).is_err() {
        return;
    }
    log::set_max_level(LevelFilter::Info);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |crash| {
        usual(crash);
        let thread = std::thread::current();
        let message = crash.payload_as_str().unwrap_or("no message");
        let place = crash.location().map_or(String::new(), |l| l.to_string());
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let name = thread.name().unwrap_or("without a name");
        let text = format!("{message}\nat {place} in the thread {name}\n{trace}");
        with(|j| j.note(Level::Error, "crash", &text));
    }));
    log::info!(target: "app", "Perfect SDR {} on {} {}", crate::VERSION, std::env::consts::OS, std::env::consts::ARCH);
}

/// The same error with other numbers in it is still the same error.
pub fn kind(target: &str, text: &str) -> String {
    let first = text.lines().next().unwrap_or_default();
    let mut kind = format!("{target}: ");
    for c in first.chars() {
        match c.is_ascii_digit() {
            true if kind.ends_with('#') => {}
            true => kind.push('#'),
            false => kind.push(c),
        }
    }
    kind
}

impl Journal {
    fn new(folder: PathBuf, queue: Queue) -> Self {
        Self {
            folder,
            file: None,
            private: Vec::new(),
            repeats: HashMap::new(),
            errors: 0,
            queue,
        }
    }

    fn note(&mut self, level: Level, target: &str, text: &str) {
        let mut text = clean(text, &self.private);
        if let Some((end, _)) = text.char_indices().nth(MESSAGE) {
            text.truncate(end);
        }
        let kind = kind(target, &text);
        if level == Level::Error {
            self.errors += 1;
        }
        if level <= Level::Warn {
            if self.repeats.len() > 200 {
                self.repeats.clear();
            }
            let now = Instant::now();
            if let Some((last, more)) = self.repeats.get_mut(&kind)
                && now - *last < REPEAT
            {
                *more += 1;
                return;
            }
            if let Some((_, more @ 1..)) = self.repeats.insert(kind.clone(), (now, 0)) {
                text += &format!(" (and {more} times before)");
            }
        }
        let word = match level {
            Level::Error => "error",
            Level::Warn => "warning",
            _ => "info",
        };
        let now = now();
        // What belongs to the line above is moved in, so that every other line begins with a time.
        let indented = text.trim_end().replace('\n', "\n    ");
        let line = format!(
            "{}T{}Z {word} {target}: {indented}",
            date_at(now),
            clock_at(now)
        );
        self.write(&line);
        if level == Level::Error && !report::is_own(target) {
            self.queue.push(report::event(target, &text, now));
        }
    }

    /// If the file cannot be written there is nobody left to tell.
    fn write(&mut self, line: &str) {
        let path = self.folder.join(NAME);
        if self.file.as_ref().is_some_and(|f| f.1 > LONGEST) {
            self.file = None;
            let _ = std::fs::rename(&path, self.folder.join(OLD));
        }
        if self.file.is_none() {
            let _ = std::fs::create_dir_all(&self.folder);
            let mut options = File::options();
            options.create(true).append(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            self.file = options.open(&path).ok().map(|file| {
                let length = file.metadata().map_or(0, |m| m.len());
                (file, length)
            });
        }
        if let Some((file, length)) = &mut self.file {
            // In one piece, because a second app may write into the same file.
            let _ = file.write_all(format!("{line}\n").as_bytes());
            *length += line.len() as u64 + 1;
        }
    }
}

/// Takes out what is nobody's business.
fn clean(text: &str, private: &[Private]) -> String {
    let mut text = text.to_string();
    for (secret, instead) in private {
        text = replace(&text, secret, instead);
    }
    if let Some(home) = std::env::home_dir().filter(|h| h.components().count() > 1) {
        text = text.replace(&*home.to_string_lossy(), "~");
    }
    // The computer it was built on has names too; they are in the places of a crash.
    for before in ["/home/", "/Users/", r"C:\Users\"] {
        text = without(&text, before, "~", |c| {
            c == '/' || c == '\\' || c.is_whitespace()
        });
    }
    for before in ["password=", "token=", "secret=", "key=", "code=", "Bearer "] {
        let shown = format!("{before}(secret)");
        text = without(&text, before, &shown, |c| {
            c == '&' || c == '"' || c.is_whitespace()
        });
    }
    let words = text.split_inclusive(|c: char| c.is_whitespace() || c == '/');
    words
        .map(|word| match word.rsplit_once('@') {
            // The user in an address, with or without a password.
            Some((user, host)) if !user.is_empty() && !host.trim().is_empty() => {
                format!("(user)@{host}")
            }
            _ => word.to_string(),
        })
        .collect()
}

/// Replaces `before` and what follows it up to the `end`.
fn without(text: &str, before: &str, instead: &str, end: impl Fn(char) -> bool) -> String {
    let mut parts = text.split(before);
    let mut result = parts.next().unwrap_or_default().to_string();
    for part in parts {
        result += instead;
        result += part.find(&end).map_or("", |at| &part[at..]);
    }
    result
}

/// Replaces a text no matter how it is capitalised.
fn replace(text: &str, secret: &str, instead: &str) -> String {
    let (low, wanted) = (text.to_ascii_lowercase(), secret.to_ascii_lowercase());
    if wanted.is_empty() {
        return text.into();
    }
    let mut result = String::new();
    let mut done = 0;
    for (at, _) in low.match_indices(&wanted) {
        result += &text[done..at];
        result += instead;
        done = at + wanted.len();
    }
    result + &text[done..]
}

/// The computer in an address such as `https://host:port/path` or `host:port`, unless it is this one.
fn host(address: &str) -> Option<&str> {
    let rest = address.split_once("://").map_or(address, |a| a.1);
    let rest = rest.split(['/', '?']).next()?;
    let rest = rest.rsplit('@').next()?;
    let host = match rest.starts_with('[') {
        true => rest.split(']').next()?.trim_start_matches('['),
        false => rest.split(':').next()?,
    };
    (!["", "usb", "localhost", "127.0.0.1", "::1"].contains(&host)).then_some(host)
}

/// The lines of the file, the newest last; what belongs to a line is still with it.
fn lines(folder: &Path, private: &[Private]) -> Vec<String> {
    let read = |name| {
        let mut file = File::open(folder.join(name)).ok()?;
        let length = file.metadata().ok()?.len();
        // Another app may have written much more than allowed.
        file.seek(SeekFrom::Start(length.saturating_sub(2 * LONGEST)))
            .ok()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    let text = [OLD, NAME].into_iter().filter_map(read).collect::<String>();
    let mut all: Vec<String> = Vec::new();
    for line in text.lines() {
        match all.last_mut() {
            Some(last) if line.starts_with("    ") => {
                last.push('\n');
                last.push_str(line);
            }
            _ => all.push(line.into()),
        }
    }
    // Something may be private only since the line was written.
    all.iter().map(|line| clean(line, private)).collect()
}

impl Station {
    /// Tells a problem and notes it in the log.
    pub fn complain(&mut self, area: &'static str, text: impl Into<String>) {
        let text = text.into();
        log::error!(target: area, "{text}");
        self.say(text);
    }

    fn private(&self) -> Vec<Private> {
        let mut all: Vec<Private> = Vec::new();
        let mut add = |text: &str, instead| {
            let text = text.trim();
            // Shorter ones would be found in the middle of any word.
            if text.chars().count() >= 3 {
                all.push((text.to_string(), instead));
            }
        };
        for name in [sync::PASSWORD, transceiver::PASSWORD, ADDRESS] {
            add(self.text(name), "(secret)");
        }
        add(self.shared.google_access(), "(secret)");
        add(self.text("Callsign"), "(callsign)");
        add(self.text(crate::cards::OWN[0].0), "(name)");
        add(self.text(crate::cards::OWN[1].0), "(place)");
        let grid = self.text("Grid locator").trim();
        add(grid, "(place)");
        add(grid.get(..4).unwrap_or_default(), "(place)");
        add(self.text("Sync folder"), "(sync folder)");
        for name in [sound::SPEAKER, sound::MICROPHONE] {
            add(self.text(name), "(sound device)");
        }
        for name in [sound::SPEAKER_NAME, sound::MICROPHONE_NAME] {
            add(self.text(name), "(sound device)");
        }
        add(self.text("Server user"), "(user)");
        add(self.text(transceiver::USER), "(user)");
        for (name, instead) in [
            ("Server address", "(server)"),
            (ADDRESS, "(server)"),
            (transceiver::ADDRESS, "(transceiver)"),
        ] {
            add(host(self.text(name).trim()).unwrap_or_default(), instead);
        }
        for radio in &self.config.radios {
            match radio.address.strip_prefix("usb:") {
                Some(serial) => add(serial, "(serial)"),
                None => add(host(&radio.address).unwrap_or_default(), "(radio)"),
            }
        }
        // The longest first, so that no half of one is left.
        all.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
        all
    }

    /// Keeps the log informed about what is private and where the errors go; runs every two seconds.
    pub fn follow_journal(&mut self) {
        let private = self.private();
        let half = self.editing == Some(ADDRESS);
        let address = self.is_on(SWITCH).then(|| self.report_address());
        with(|j| {
            // First, so that nothing is sent before.
            if j.private != private {
                j.queue.clean(|text| clean(text, &private));
                j.private = private;
            }
            // Not with half an address.
            if !half {
                j.queue.send_to(address.and_then(Result::ok));
            }
        });
    }

    /// Whether errors were written since the start.
    pub fn log_words(&self) -> String {
        match with(|j| j.errors).unwrap_or(0) {
            0 => "No errors since the start".into(),
            1 => "1 error since the start".into(),
            n => format!("{n} errors since the start"),
        }
    }

    /// The file with the log, or on an iPad its folder, which is all the Files app can open.
    pub fn log_file(&self) -> Option<PathBuf> {
        let folder = folder()?;
        Some(match cfg!(target_os = "ios") {
            true => folder,
            false => folder.join(NAME),
        })
    }

    /// Where reports go: to the server of the person if there is one, otherwise to the developer.
    fn report_address(&self) -> Result<Address, String> {
        match self.text(ADDRESS).trim() {
            "" => report::built_in()
                .ok_or("This build has no address for reports, enter one of your own".into()),
            own => Address::parse(own),
        }
    }

    pub fn report_words(&self) -> String {
        match self.report_address() {
            Err(e) if self.is_on(SWITCH) => e,
            _ => with(|j| j.queue.words()).unwrap_or_default(),
        }
    }

    pub fn show_reports(&mut self) {
        self.page = PAGE;
        self.open_report = None;
        self.dialog = Some(Dialog::Reports);
    }

    /// Says once that reports are not sent, if this build could send them.
    pub fn tell_about_reports(&mut self) {
        if !self.config.told_reports && !self.is_on(SWITCH) && report::built_in().is_some() {
            self.config.told_reports = true;
            self.dialog = Some(Dialog::ReportsOff);
        }
    }

    pub fn delete_reports(&mut self) {
        with_queue(Queue::delete_all);
    }

    /// Every report with all that is in it, the newest first.
    pub fn report_list(&self, cx: &mut Context<Self>) -> Div {
        let reports = with_queue(|q| q.reports().to_vec()).unwrap_or_default();
        let none = reports.is_empty();
        let at = |time: f64| format!("{} {} UTC", date_at(time), &clock_at(time)[..5]);
        let lines = reports.into_iter().rev().enumerate().map(|(i, report)| {
            let open = self.open_report.as_deref() == Some(report.id());
            let state = match report.sent {
                Some(time) => format!("Sent {}", at(time)),
                None => "Not sent".into(),
            };
            let wanted = (!open).then(|| report.id().to_string());
            let copied = report.text();
            column()
                .flex_none()
                .py(px(8.0))
                .gap(px(6.0))
                .border_b_1()
                .border_color(rgb(hue().line))
                .child(
                    row()
                        .gap(px(8.0))
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .child(div().child(report.title().to_string()))
                                .child(dim(format!("{}. {state}", at(report.time())))),
                        )
                        .child(
                            button(
                                ("open report", i),
                                if open { "Close" } else { "Read" },
                                open,
                            )
                            .flex_none()
                            .on_click(Self::act(cx, move |s| s.open_report = wanted.clone())),
                        ),
                )
                .when(open, |d| {
                    d.child(
                        div()
                            .p(px(8.0))
                            .bg(rgb(hue().background))
                            .child(report.text()),
                    )
                    .child(
                        row().child(
                            button(("copy report", i), "Copy", false)
                                .on_click(Self::act(cx, move |s| s.copy = Some(copied.clone()))),
                        ),
                    )
                })
        });
        let lines: Vec<_> = lines.collect();
        column()
            .px(px(14.0))
            .py(px(10.0))
            .gap(px(4.0))
            .child(dim(
                "This is all that is in the reports, word by word. Those that are not sent leave this device only while \
                 Send error reports is on.",
            ))
            .when(none, |d| d.child(div().py(px(10.0)).child("There are no reports")))
            .children(lines)
            .when(!none, |d| {
                d.child(
                    row().pt(px(8.0)).child(
                        button("delete reports", "Delete all", false)
                            .on_click(Self::act(cx, Self::delete_reports)),
                    ),
                )
            })
    }

    /// What is said once at the start.
    pub fn reports_off(&self, cx: &mut Context<Self>) -> Div {
        column()
            .px(px(14.0))
            .py(px(14.0))
            .gap(px(12.0))
            .child(
                "Errors and crashes are only kept on this device. Nothing is sent to the developer.",
            )
            .child(dim(
                "If you want to help, switch on Send error reports in Settings, Error log. There you can also read what is in \
                 the reports.",
            ))
            .child(
                row()
                    .justify_end()
                    .gap(px(6.0))
                    .child(
                        button("reports setting", "Open the setting", false)
                            .on_click(Self::act(cx, |s| s.open_settings(PAGE))),
                    )
                    .child(
                        button("reports off", "OK", true)
                            .on_click(Self::act(cx, |s| s.dialog = None)),
                    ),
            )
    }

    pub fn send_test_report(&mut self) -> Result<(), String> {
        if !self.is_on(SWITCH) {
            return Err(format!("Switch on {SWITCH} first"));
        }
        self.report_address()?;
        self.follow_journal();
        with_queue(|q| {
            q.push_now(report::event(
                "test",
                "This is a test from Perfect SDR",
                now(),
            ))
        })
        .ok_or("The log could not be started".into())
    }

    /// For other programs. It never contains the address, because of its key.
    pub fn log_state(
        &mut self,
        count: usize,
        level: Option<&str>,
        search: Option<&str>,
    ) -> Result<Value, String> {
        let words: &[&str] = match level {
            None | Some("info") => &["error", "warning", "info"],
            Some("warning") => &["error", "warning"],
            Some("error") => &["error"],
            Some(_) => return Err("level must be error, warning or info".into()),
        };
        // What was set a moment ago may not have been noticed yet.
        self.follow_journal();
        let folder = folder().ok_or("There is no home folder")?;
        let search = search.unwrap_or_default().to_lowercase();
        let mut found = lines(&folder, &self.private());
        found.retain(|line| {
            let word = line.split(' ').nth(1).unwrap_or_default();
            words.contains(&word) && line.to_lowercase().contains(&search)
        });
        let first = found.len().saturating_sub(count);
        Ok(json!({
            "file": clean(&folder.join(NAME).to_string_lossy(), &[]),
            "errors_since_start": with(|j| j.errors),
            "matching": found.len(),
            "lines": found[first..],
            "reports": {
                "on": self.is_on(SWITCH),
                "address_set": !self.text(ADDRESS).trim().is_empty(),
                "state": self.report_words(),
                "waiting": with_queue(|q| q.waiting()),
                "kept": with_queue(|q| q.reports().len()),
            },
        }))
    }

    /// The reports for other programs, the newest first.
    pub fn report_state(&self) -> Value {
        let reports = with_queue(|q| q.reports().to_vec()).unwrap_or_default();
        json!({
            "on": self.is_on(SWITCH),
            "state": self.report_words(),
            "reports": reports.iter().rev().map(report::Report::json).collect::<Value>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary() -> (PathBuf, Journal) {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        let journal = Journal::new(folder.clone(), Queue::new(folder.clone()));
        (folder, journal)
    }

    #[test]
    fn leaves_out_what_is_private() {
        let private = [
            ("nas.example".to_string(), "(server)"),
            ("TA0ABC".to_string(), "(callsign)"),
            ("p&ss word".to_string(), "(secret)"),
        ];
        let clean = |text| clean(text, &private);
        assert_eq!(
            clean("https://NAS.example/dav: Ta0abc, P&ss word"),
            "https://(server)/dav: (callsign), (secret)"
        );
        assert_eq!(clean("smb/ann@box/share x@"), "smb/(user)@box/share x@");
        assert_eq!(clean("https://ann:abc@box/"), "https://(user)@box/");
        assert_eq!(clean("at /Users/ann/a.rs and"), "at ~/a.rs and");
        assert_eq!(clean("/home/ann"), "~");
        assert_eq!(clean("?code=4/x&a=1"), "?code=(secret)&a=1");
        assert_eq!(clean("Größe, 5 µs"), "Größe, 5 µs");
        let home = std::env::home_dir().unwrap().join("x");
        assert!(clean(&home.to_string_lossy()).starts_with('~'));
    }

    #[test]
    fn finds_the_computer_in_an_address() {
        assert_eq!(host("https://a@nas.example:5006/x"), Some("nas.example"));
        assert_eq!(host("radio.local:1234"), Some("radio.local"));
        assert_eq!(host("[fd00::1]:1234"), Some("fd00::1"));
        assert_eq!(host("localhost:1234"), None);
        assert_eq!(host("https://"), None);
    }

    #[test]
    fn writes_and_reads_the_log() {
        let (folder, mut journal) = temporary();
        journal.note(Level::Info, "app", "hello");
        for n in 0..5 {
            journal.note(Level::Error, "sync", &format!("error {n}\nsecond line"));
        }
        journal.note(Level::Warn, "radio", "gone");
        let all = lines(&folder, &[]);
        assert_eq!(all.len(), 3, "{all:?}");
        assert!(all[0].ends_with("Z info app: hello"), "{}", all[0]);
        assert!(all[1].ends_with("Z error sync: error 0\n    second line"));
        assert_eq!(journal.errors, 5);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let about = std::fs::metadata(folder.join(NAME)).unwrap();
            assert_eq!(about.permissions().mode() & 0o777, 0o600);
        }
        // One report of the error, which waits beside the log.
        assert_eq!(journal.queue.waiting(), 1);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn does_not_grow_for_ever() {
        let (folder, mut journal) = temporary();
        let long = "x".repeat(MESSAGE);
        for _ in 0..400 {
            journal.note(Level::Info, "app", &long);
        }
        let length = |name| std::fs::metadata(folder.join(name)).unwrap().len();
        assert!(length(OLD) + length(NAME) < 2 * LONGEST + 3 * MESSAGE as u64);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
