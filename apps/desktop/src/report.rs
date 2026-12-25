// SPDX-License-Identifier: MPL-2.0

//! Reports of errors and crashes for the developer, or for a server of the person. Both understand Sentry.
//!
//! Reports are always written, but stay on this device until the person switches the sending on; then those that wait go
//! too. The person can read each of them, word by word, before and after it was sent. `anonymous.rs` takes out what could
//! say who they are.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::anonymous::anonymous;
use crate::journal::{kind, with_queue};
use crate::orbit_data::agent;
use crate::station::now;

const NAME: &str = "error-reports.json";
/// Up to version 0.19, with lines of the log that were only meant for the person's own server.
const OLD: &str = "unsent-errors.json";
/// So many reports are kept, those that wait and those that were sent each; then the oldest are deleted.
const MOST: usize = 50;
/// In a day the same error is reported once, and all together only so many.
const DAY: f64 = 86_400.0;
const DAILY: usize = 20;
/// Breaks after the server did not answer.
const BREAKS: [u64; 4] = [60, 120, 300, 900];

/// Where the reports go.
#[derive(Clone, PartialEq)]
pub struct Address {
    url: String,
    key: String,
}

impl Address {
    /// Reads `https://KEY@HOST/PROJECT`. A path before the project is possible too.
    pub fn parse(text: &str) -> Result<Self, String> {
        let wrong = "This is no address of the kind https://key@server/1";
        let (scheme, rest) = text.trim().split_once("://").ok_or(wrong)?;
        let (keys, place) = rest.split_once('@').ok_or(wrong)?;
        // Older addresses have a second key, which is not needed any more.
        let key = keys.split(':').next().unwrap_or_default();
        let (place, project) = place.trim_end_matches('/').rsplit_once('/').ok_or(wrong)?;
        let (host, path) = place.split_once('/').unwrap_or((place, ""));
        let word = |text: &str| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
        };
        let clean = |text: &str| {
            text.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.:/[]".contains(c))
        };
        if !word(key) || !word(project) || host.is_empty() || !clean(host) || !clean(path) {
            return Err(wrong.into());
        }
        let server = format!("{scheme}://{host}");
        match scheme {
            "https" => {}
            "http" if perfect_sdr_sync::is_private(&server) => {}
            "http" => return Err("http:// is only for your own network, use https://".into()),
            _ => return Err(wrong.into()),
        }
        let slash = if path.is_empty() { "" } else { "/" };
        Ok(Self {
            url: format!("{server}{slash}{path}/api/{project}/envelope/"),
            key: key.into(),
        })
    }
}

/// Where this build sends its reports unless the person has a server of their own, if the one who built it said so. See
/// `docs/errors.md`.
pub fn built_in() -> Option<Address> {
    let now = std::env::var("PERFECT_SDR_REPORTS").ok();
    let address = now.or(option_env!("PERFECT_SDR_REPORTS").map(String::from))?;
    Address::parse(&address).ok()
}

/// Errors of what sends the reports would only make more of them.
pub fn is_own(target: &str) -> bool {
    ["ureq", "rustls"].iter().any(|own| target.starts_with(own))
}

/// A report as Sentry wants it. It says nothing about the person or the name of the device.
pub fn event(area: &str, text: &str, now: f64) -> Value {
    let level = match area {
        "crash" => "fatal",
        "test" => "info",
        _ => "error",
    };
    let text = anonymous(text);
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    json!({
        "event_id": perfect_sdr_logbook::new_id().replace('-', ""),
        "timestamp": now.round(),
        "platform": "other",
        "level": level,
        "logger": area,
        "release": format!("perfect-sdr@{}", crate::VERSION),
        "environment": if crate::VERSION.contains('+') { "development" } else { "production" },
        "tags": {
            "area": area,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            // Otherwise Sentry looks up the provider that the network address belongs to.
            "client.as.number": "not wanted",
        },
        "contexts": {"os": {"name": std::env::consts::OS}},
        "extra": {"details": lines.collect::<Vec<_>>()},
        "exception": {"values": [{"type": area, "value": first}]},
        "fingerprint": [kind(area, first)],
        // The same for the network address itself, and an empty place keeps Sentry from looking up the city.
        "sdk": {
            "name": "perfect-sdr",
            "version": env!("CARGO_PKG_VERSION"),
            "settings": {"infer_ip": "never"},
        },
        "user": {"geo": {}},
    })
}

/// Runs this for every text in a report.
fn change_texts(value: &mut Value, run: &impl Fn(&str) -> String) {
    match value {
        Value::String(text) => *text = run(text),
        Value::Array(all) => all.iter_mut().for_each(|v| change_texts(v, run)),
        Value::Object(all) => all.values_mut().for_each(|v| change_texts(v, run)),
        _ => {}
    }
}

/// The body of a request: a line about the whole, a line about its only part, and that part.
fn envelope(event: &Value) -> String {
    let body = event.to_string();
    let head = json!({"event_id": event["event_id"]});
    let part = json!({"type": "event", "content_type": "application/json", "length": body.len()});
    format!("{head}\n{part}\n{body}\n")
}

/// A report that is kept on this device.
#[derive(Clone, PartialEq)]
pub struct Report {
    /// When it was sent, in seconds since 1970. Without it, it waits.
    pub sent: Option<f64>,
    /// Exactly what the server gets.
    pub event: Value,
}

impl Report {
    fn from_json(kept: &mut Value) -> Option<Self> {
        Some(Self {
            sent: kept["sent"].as_f64(),
            event: Some(kept["event"].take()).filter(Value::is_object)?,
        })
    }

    pub fn json(&self) -> Value {
        json!({"sent": self.sent, "event": self.event})
    }

    pub fn id(&self) -> &str {
        self.event["event_id"].as_str().unwrap_or_default()
    }

    pub fn title(&self) -> &str {
        let text = &self.event["exception"]["values"][0]["value"];
        text.as_str().unwrap_or_default()
    }

    pub fn time(&self) -> f64 {
        self.event["timestamp"].as_f64().unwrap_or_default()
    }

    /// All of it, to read.
    pub fn text(&self) -> String {
        serde_json::to_string_pretty(&self.event).unwrap_or_default()
    }

    fn is_like(&self, event: &Value) -> bool {
        ["fingerprint", "release"]
            .iter()
            .all(|part| self.event[part] == event[part])
    }
}

/// The reports, the oldest first.
pub struct Queue {
    folder: PathBuf,
    reports: Vec<Report>,
    target: Option<Address>,
    /// Wakes the thread. It ends when this is gone.
    wake: Option<Sender<()>>,
    problem: Option<String>,
}

impl Queue {
    pub fn new(folder: PathBuf) -> Self {
        let _ = std::fs::remove_file(folder.join(OLD));
        let kept = std::fs::read(folder.join(NAME)).unwrap_or_default();
        let mut kept: Vec<Value> = serde_json::from_slice(&kept).unwrap_or_default();
        Self {
            reports: kept.iter_mut().filter_map(Report::from_json).collect(),
            folder,
            target: None,
            wake: None,
            problem: None,
        }
    }

    pub fn reports(&self) -> &[Report] {
        &self.reports
    }

    pub fn waiting(&self) -> usize {
        self.reports.iter().filter(|r| r.sent.is_none()).count()
    }

    /// Starts and stops the sending. What waits is sent then, and is kept without an address.
    pub fn send_to(&mut self, address: Option<Address>) {
        if self.target == address {
            return;
        }
        self.target = address;
        self.problem = None;
        self.wake = None;
        let Some(address) = self.target.clone() else {
            return;
        };
        let (wake, asked) = channel();
        self.wake = Some(wake);
        std::thread::spawn(move || work(&address, &asked));
    }

    /// Adds an error, unless there were too many.
    pub fn push(&mut self, event: Value) {
        let time = event["timestamp"].as_f64().unwrap_or_default();
        let is_recent = |r: &Report| (time - r.time()).abs() < DAY;
        let recent = self.reports.iter().filter(|r| is_recent(r));
        if recent.clone().count() >= DAILY || recent.clone().any(|r| r.is_like(&event)) {
            return;
        }
        // One that comes every day must not push out all others while they wait.
        self.reports
            .retain(|r| r.sent.is_some() || !r.is_like(&event));
        self.push_now(event);
    }

    pub fn push_now(&mut self, event: Value) {
        self.reports.push(Report { sent: None, event });
        self.save();
        if let Some(wake) = &self.wake {
            let _ = wake.send(());
        }
    }

    pub fn delete_all(&mut self) {
        self.reports.clear();
        self.problem = None;
        self.save();
    }

    /// Cleans what waits once more, because now more is known to be private.
    pub fn clean(&mut self, run: impl Fn(&str) -> String) {
        let before = self.reports.clone();
        for report in self.reports.iter_mut().filter(|r| r.sent.is_none()) {
            for part in ["extra", "exception", "fingerprint"] {
                change_texts(&mut report.event[part], &run);
            }
        }
        if self.reports != before {
            self.save();
        }
    }

    fn save(&mut self) {
        for sent in [false, true] {
            let is = |r: &Report| r.sent.is_some() == sent;
            let mut extra = self.reports.iter().filter(|r| is(r)).count();
            extra = extra.saturating_sub(MOST);
            self.reports.retain(|r| {
                let goes = extra > 0 && is(r);
                extra -= usize::from(goes);
                !goes
            });
        }
        let path = self.folder.join(NAME);
        if self.reports.is_empty() {
            let _ = std::fs::remove_file(path);
            return;
        }
        let text = self.reports.iter().map(Report::json).collect::<Value>();
        let text = text.to_string();
        // It is cleaned, but others on this computer need not read it.
        let mut options = std::fs::File::options();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let _ = std::fs::create_dir_all(&self.folder);
        if let Ok(mut file) = options.open(path) {
            let _ = std::io::Write::write_all(&mut file, text.as_bytes());
        }
    }

    /// Whether this address is still wanted, and what is to be sent there next.
    fn next(&self, address: &Address) -> Option<Option<Value>> {
        let first = || self.reports.iter().find(|r| r.sent.is_none());
        (self.target.as_ref() == Some(address)).then(|| first().map(|r| r.event.clone()))
    }

    fn finish(&mut self, event: &Value, result: &Sent) {
        self.problem = match result {
            Sent::Yes => None,
            Sent::Refused(e) | Sent::Later(e, _) => Some(e.clone()),
        };
        let is = |r: &Report| r.event["event_id"] == event["event_id"];
        match result {
            Sent::Yes => {
                if let Some(report) = self.reports.iter_mut().find(|r| is(r)) {
                    report.sent = Some(now());
                }
            }
            Sent::Refused(_) => self.reports.retain(|r| !is(r)),
            Sent::Later(..) => return,
        }
        self.save();
    }

    pub fn words(&self) -> String {
        let waiting = self.waiting();
        let sent = self.reports.len() - waiting;
        if self.target.is_none() {
            return match waiting {
                0 => "Off, nothing is sent".into(),
                n => format!("Off, {} on this device", count(n)),
            };
        }
        match (&self.problem, waiting) {
            (Some(problem), 0) => problem.clone(),
            (Some(problem), n) => format!("{problem}. {} waiting", count(n)),
            (None, 0) if sent == 0 => "Ready, nothing to send".into(),
            (None, 0) => format!("{} sent", count(sent)),
            (None, n) => format!("Sending {}", count(n)),
        }
    }
}

fn count(n: usize) -> String {
    format!("{n} report{}", if n == 1 { "" } else { "s" })
}

enum Sent {
    Yes,
    /// The server does not want this one, so it is given up.
    Refused(String),
    /// The server wants no other for so many seconds.
    Later(String, u64),
}

fn send(agent: &ureq::Agent, address: &Address, event: &Value) -> Sent {
    let version = env!("CARGO_PKG_VERSION");
    let auth = format!(
        "Sentry sentry_version=7, sentry_client=perfect-sdr/{version}, sentry_key={}",
        address.key
    );
    let answer = agent
        .post(&address.url)
        .header("X-Sentry-Auth", auth)
        .content_type("application/x-sentry-envelope")
        .send(envelope(event));
    let wait = answer.as_ref().ok().and_then(|a| {
        let seconds = a.headers().get("Retry-After")?.to_str().ok()?;
        seconds.parse().ok()
    });
    let wait = wait.unwrap_or(0).min(DAY as u64);
    match answer.map(|a| a.status().as_u16()) {
        Ok(200..=299) => Sent::Yes,
        Ok(status @ (401 | 403 | 404)) => Sent::Later(
            format!("The server does not know the key or the project (error {status})"),
            wait,
        ),
        Ok(429) => Sent::Later("The server wants a break".into(), wait),
        Ok(status @ 400..=499) => {
            Sent::Refused(format!("The server refused a report (error {status})"))
        }
        Ok(status) => Sent::Later(
            format!("The server cannot take reports (error {status})"),
            wait,
        ),
        Err(e) => Sent::Later(format!("The server did not answer: {e}"), wait),
    }
}

fn work(address: &Address, asked: &Receiver<()>) {
    let usual = agent();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(usual.config().tls_config().clone())
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(usual.config().user_agent().clone())
        .http_status_as_error(false)
        // The key must not follow to another place.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .build()
        .into();
    let mut failed = 0;
    let mut told = false;
    loop {
        // The lock may be taken for a moment, which is not the end.
        let event = match with_queue(|q| q.next(address)) {
            Some(None) => return,
            None => None,
            Some(Some(event)) => event,
        };
        let Some(event) = event else {
            match asked.recv_timeout(Duration::from_secs(600)) {
                Err(RecvTimeoutError::Disconnected) => return,
                _ => continue,
            }
        };
        let result = send(&agent, address, &event);
        with_queue(|q| {
            if q.target.as_ref() == Some(address) {
                q.finish(&event, &result);
            }
        });
        match result {
            Sent::Yes => (failed, told) = (0, false),
            Sent::Refused(_) => {}
            Sent::Later(e, wait) => {
                if !std::mem::replace(&mut told, true) {
                    log::warn!(target: "app", "Errors are not sent: {e}");
                }
                let pause = Duration::from_secs(BREAKS[failed.min(BREAKS.len() - 1)].max(wait));
                failed += 1;
                let until = Instant::now() + pause;
                // New errors do not shorten the break.
                while let Some(left) = until.checked_duration_since(Instant::now()) {
                    if asked.recv_timeout(left) == Err(RecvTimeoutError::Disconnected) {
                        return;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses() {
        let url = |text| Address::parse(text).map(|a| (a.url, a.key));
        let is = |url: &str, key: &str| Ok((url.to_string(), key.to_string()));
        assert_eq!(
            url(" https://abc@errors.example/7 "),
            is("https://errors.example/api/7/envelope/", "abc")
        );
        assert_eq!(
            url("https://abc:old@errors.example:8443/a/b/7"),
            is("https://errors.example:8443/a/b/api/7/envelope/", "abc")
        );
        assert!(url("http://abc@radio.local:8080/7").is_ok());
        for wrong in [
            "",
            "https://errors.example/7",
            "https://abc@errors.example",
            "https://abc@/7",
            "http://abc@errors.example/7",
            "ftp://abc@errors.example/7",
            "https://abc@errors.example/7?x",
            "https://a\r\nb@errors.example/7",
        ] {
            assert!(url(wrong).is_err(), "{wrong}");
        }
    }

    fn queue() -> (PathBuf, Queue) {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        (folder.clone(), Queue::new(folder))
    }

    #[test]
    fn errors_wait_until_somebody_wants_to_send_them() {
        let (folder, mut queue) = queue();
        let address = Address::parse("https://abc@errors.example/7").unwrap();
        queue.push(event("sync", "x", now()));
        assert_eq!(queue.next(&address), None);
        assert_eq!(queue.words(), "Off, 1 report on this device");
        // Also after a restart.
        let mut queue = Queue::new(folder.clone());
        assert_eq!(queue.waiting(), 1);
        // Without a thread, so that nothing leaves this computer.
        queue.target = Some(address.clone());
        let first = queue.next(&address).unwrap().unwrap();
        assert_eq!(first, queue.reports()[0].event);
        queue.finish(&first, &Sent::Later("no".into(), 0));
        assert_eq!(queue.words(), "no. 1 report waiting");
        queue.finish(&first, &Sent::Yes);
        assert_eq!((queue.waiting(), queue.reports().len()), (0, 1));
        assert_eq!(queue.next(&address), Some(None));
        queue.send_to(None);
        assert_eq!(queue.reports().len(), 1);
        queue.delete_all();
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_same_error_is_reported_once_a_day() {
        let (folder, mut queue) = queue();
        for text in ["a 1", "a 2", "b"] {
            queue.push(event("sync", text, 1e9));
        }
        assert_eq!(queue.waiting(), 2);
        // The next day it takes the place of the one before.
        queue.push(event("sync", "a 3", 1e9 + DAY));
        assert_eq!(queue.waiting(), 2);
        assert_eq!(queue.reports()[1].title(), "a 3");
        let letters = |n: u8| format!("{}x", char::from(b'a' + n));
        for n in 0..26 {
            queue.push(event("radio", &letters(n), 1e9 + 3.0 * DAY));
        }
        assert_eq!(queue.waiting(), 2 + DAILY);
        for _ in 0..100 {
            queue.push_now(event("test", "x", 1e9));
        }
        assert_eq!(queue.waiting(), MOST);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_report_says_nothing_about_the_person() {
        let (folder, mut queue) = queue();
        queue.push(event("crash", "Q1ABC at 192.168.1.5\nof Example", 1e9));
        queue.clean(|text| text.replace("Example", "(user)"));
        let text = queue.reports()[0].text();
        for private in ["Q1ABC", "192.168", "Example"] {
            assert!(!text.contains(private), "{text}");
        }
        let event = &queue.reports()[0].event;
        // Without these Sentry notes where the report came from.
        assert_eq!(event["sdk"]["settings"]["infer_ip"], "never");
        assert!(event["user"]["geo"].is_object());
        assert!(event["tags"]["client.as.number"].is_string());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_length_in_an_envelope_is_right() {
        let event = event("sync", "Größe\nmore", 1.0);
        let text = envelope(&event);
        let mut lines = text.lines();
        let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        let part: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        let body = lines.next().unwrap();
        assert_eq!(head["event_id"].as_str().unwrap().len(), 32);
        assert_eq!(part["length"], body.len());
        assert_eq!(serde_json::from_str::<Value>(body).unwrap(), event);
    }
}
