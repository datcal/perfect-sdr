// SPDX-License-Identifier: MPL-2.0

//! Sends errors to a server of the person that understands Sentry, such as Sentry itself, Rustrak, GlitchTip or Bugsink.
//!
//! Off until the person switches it on and enters the address, which Sentry calls DSN. The app has none of its own.
//! What could not be sent, for example because the app has crashed, waits in a file for the next start.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::journal::with_queue;
use crate::orbit_data::agent;

const NAME: &str = "unsent-errors.json";
/// So many reports wait at most; then the oldest are given up.
const MOST: usize = 50;
/// The same error is sent only this often, and all together only so many in that time.
const AGAIN: Duration = Duration::from_secs(3600);
const HOURLY: usize = 20;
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

/// Errors of what sends the reports would only make more of them.
pub fn is_own(target: &str) -> bool {
    ["ureq", "rustls"].iter().any(|own| target.starts_with(own))
}

/// A report as Sentry wants it. It says nothing about the person or the name of the device.
pub fn event(area: &str, text: &str, kind: &str, before: &[String], now: f64) -> Value {
    let level = match area {
        "crash" => "fatal",
        "test" => "info",
        _ => "error",
    };
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let before: Vec<Value> = before
        .iter()
        .map(|line| json!({"category": "log", "message": line}))
        .collect();
    json!({
        "event_id": perfect_sdr_logbook::new_id().replace('-', ""),
        "timestamp": now,
        "platform": "other",
        "level": level,
        "logger": area,
        "release": format!("perfect-sdr@{}", crate::VERSION),
        "environment": if crate::VERSION.contains('+') { "development" } else { "production" },
        "tags": {"area": area, "os": std::env::consts::OS, "arch": std::env::consts::ARCH},
        "contexts": {"os": {"name": std::env::consts::OS}},
        "extra": {"details": rest},
        "exception": {"values": [{"type": area, "value": first}]},
        "fingerprint": [kind],
        "breadcrumbs": {"values": before},
    })
}

/// The body of a request: a line about the whole, a line about its only part, and that part.
fn envelope(event: &Value) -> String {
    let body = event.to_string();
    let head = json!({"event_id": event["event_id"]});
    let part = json!({"type": "event", "content_type": "application/json", "length": body.len()});
    format!("{head}\n{part}\n{body}\n")
}

/// What waits to be sent.
pub struct Queue {
    folder: PathBuf,
    events: VecDeque<Value>,
    target: Option<Address>,
    /// Wakes the thread. It ends when this is gone.
    wake: Option<Sender<()>>,
    /// When each kind of error was sent last.
    last: HashMap<String, Instant>,
    times: VecDeque<Instant>,
    pub sent: usize,
    problem: Option<String>,
}

impl Queue {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            events: VecDeque::new(),
            target: None,
            wake: None,
            last: HashMap::new(),
            times: VecDeque::new(),
            sent: 0,
            problem: None,
        }
    }

    pub fn waiting(&self) -> usize {
        self.events.len()
    }

    /// Starts and stops the sending. Without an address everything that waits is deleted.
    pub fn send_to(&mut self, address: Option<Address>) {
        if self.target == address {
            return;
        }
        let first = self.target.is_none();
        self.target = address;
        self.problem = None;
        self.wake = None;
        let Some(address) = self.target.clone() else {
            self.events.clear();
            self.save();
            return;
        };
        if first {
            let kept = std::fs::read(self.folder.join(NAME)).unwrap_or_default();
            let kept: Vec<Value> = serde_json::from_slice(&kept).unwrap_or_default();
            kept.into_iter()
                .rev()
                .for_each(|e| self.events.push_front(e));
        }
        let (wake, asked) = channel();
        self.wake = Some(wake);
        std::thread::spawn(move || work(&address, &asked));
    }

    /// Adds an error, unless there is nobody to send it to or there were too many.
    pub fn push(&mut self, event: Value, kind: &str) {
        let now = Instant::now();
        while self.times.front().is_some_and(|t| now - *t > AGAIN) {
            self.times.pop_front();
        }
        self.last.retain(|_, t| now - *t < AGAIN);
        if self.target.is_none() || self.times.len() >= HOURLY || self.last.contains_key(kind) {
            return;
        }
        self.times.push_back(now);
        self.last.insert(kind.into(), now);
        self.push_now(event);
    }

    pub fn push_now(&mut self, event: Value) {
        if self.target.is_none() {
            return;
        }
        self.events.push_back(event);
        while self.events.len() > MOST {
            self.events.pop_front();
        }
        self.save();
        if let Some(wake) = &self.wake {
            let _ = wake.send(());
        }
    }

    fn save(&self) {
        let path = self.folder.join(NAME);
        if self.events.is_empty() {
            let _ = std::fs::remove_file(path);
            return;
        }
        let text = json!(self.events).to_string();
        // It is cleaned like the log, but others on this computer need not read it.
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
        (self.target.as_ref() == Some(address)).then(|| self.events.front().cloned())
    }

    fn finish(&mut self, event: &Value, result: &Sent) {
        self.problem = match result {
            Sent::Yes => None,
            Sent::Refused(e) | Sent::Later(e) => Some(e.clone()),
        };
        if matches!(result, Sent::Later(_)) {
            return;
        }
        self.sent += usize::from(matches!(result, Sent::Yes));
        self.events.retain(|e| e["event_id"] != event["event_id"]);
        self.save();
    }

    pub fn words(&self) -> String {
        let count = |n: usize| format!("{n} report{}", if n == 1 { "" } else { "s" });
        match (&self.problem, self.events.len()) {
            (Some(problem), 0) => problem.clone(),
            (Some(problem), n) => format!("{problem}. {} waiting", count(n)),
            (None, 0) if self.sent == 0 => "Ready, nothing to send".into(),
            (None, 0) => format!("{} sent since the start", count(self.sent)),
            (None, n) => format!("Sending {}", count(n)),
        }
    }
}

enum Sent {
    Yes,
    /// The server does not want this one, so it is given up.
    Refused(String),
    Later(String),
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
    match answer.map(|a| a.status().as_u16()) {
        Ok(200..=299) => Sent::Yes,
        Ok(status @ (401 | 403 | 404)) => Sent::Later(format!(
            "The server does not know the key or the project (error {status})"
        )),
        Ok(429) => Sent::Later("The server wants a break".into()),
        Ok(status @ 400..=499) => {
            Sent::Refused(format!("The server refused a report (error {status})"))
        }
        Ok(status) => Sent::Later(format!("The server cannot take reports (error {status})")),
        Err(e) => Sent::Later(format!("The server did not answer: {e}")),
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
            Sent::Later(e) => {
                if !std::mem::replace(&mut told, true) {
                    log::warn!(target: "app", "Errors are not sent: {e}");
                }
                let pause = Duration::from_secs(BREAKS[failed.min(BREAKS.len() - 1)]);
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
    use crate::station::now;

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

    #[test]
    fn sends_nothing_without_an_address() {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        let mut queue = Queue::new(folder.clone());
        queue.push(event("sync", "x", "x", &[], now()), "x");
        queue.push_now(event("sync", "x", "x", &[], now()));
        assert_eq!(queue.waiting(), 0);
        assert!(!folder.exists());
    }

    #[test]
    fn the_same_error_is_sent_once() {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        let mut queue = Queue::new(folder.clone());
        // Without a thread, so that nothing leaves this computer.
        queue.target = Address::parse("https://abc@errors.example/7").ok();
        for kind in ["a", "a", "b"] {
            queue.push(event("sync", kind, kind, &[], now()), kind);
        }
        assert_eq!(queue.waiting(), 2);
        for n in 0..100 {
            queue.push(event("sync", "x", "x", &[], now()), &n.to_string());
        }
        assert_eq!(queue.waiting(), HOURLY);
        let first = queue.events[0].clone();
        queue.finish(&first, &Sent::Later("no".into()));
        assert_eq!(queue.waiting(), HOURLY);
        queue.finish(&first, &Sent::Yes);
        assert_eq!((queue.waiting(), queue.sent), (HOURLY - 1, 1));
        queue.send_to(None);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_length_in_an_envelope_is_right() {
        let event = event("sync", "Größe\nmore", "Größe", &["before".into()], 1.5);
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
