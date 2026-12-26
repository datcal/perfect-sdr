// SPDX-License-Identifier: MPL-2.0

//! Sync between the devices of a person: where to, when, and the settings that are the same everywhere.
//!
//! Copying the files is the work of `perfect-sdr-sync`. It runs in a thread of its own, which also notices what the app
//! has written. What it receives is found by `follow_records`, like any other change of the files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_engine::full_address;
use perfect_sdr_sync::{Addresses, Client, Copier, Drive, Folder, Remote, SignIn, WebDav, looks};
use serde_json::{Value, json};

use crate::config::{self, Config};
use crate::journal;
use crate::orbit_data::agent;
use crate::own;
use crate::scope::Palette;
use crate::station::*;
use crate::themes;
use crate::transceiver;

pub const PLACE: &str = "Keep data in";
pub const HERE: &str = "This device";
pub const ICLOUD: &str = "iCloud Drive";
pub const FOLDER: &str = "A folder";
pub const SERVER: &str = "My server";
pub const GOOGLE: &str = "Google Drive";

/// iCloud Drive is a folder on the computers for which Apple has a program. There is none for Linux.
#[cfg(any(target_os = "macos", windows))]
pub const PLACES: &[&str] = &[HERE, ICLOUD, FOLDER, SERVER, GOOGLE];
#[cfg(not(any(target_os = "macos", windows)))]
pub const PLACES: &[&str] = &[HERE, FOLDER, SERVER, GOOGLE];

/// The text that is never shown, never told to other programs and not in the settings file.
pub const PASSWORD: &str = "Server password";
/// All texts of this kind.
pub const SECRETS: [&str; 2] = [PASSWORD, transceiver::PASSWORD];
/// The texts that say where the data goes.
const FIELDS: [&str; 4] = ["Sync folder", "Server address", "Server user", PASSWORD];

/// How often the thread looks whether the app has written something.
const LOOK: Duration = Duration::from_secs(2);
/// How often it looks for news from other devices: in a folder, and over the internet.
const OFTEN: Duration = Duration::from_secs(15);
const SELDOM: Duration = Duration::from_secs(60);
/// The longest break after errors: with a folder, which asks nobody else for anything, and over the internet.
const SHORT_PAUSE: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_secs(15 * 60);

/// Settings that a person wants everywhere. What is not here belongs to one computer: its devices and folders, what is
/// used while listening, such as filters and steps, and the microphone.
const EVERYWHERE: [&str; 19] = [
    "Callsign",
    crate::cards::OWN[0].0,
    crate::cards::OWN[1].0,
    crate::cards::OWN[2].0,
    crate::cards::OWN[3].0,
    "Grid locator",
    "Height, m",
    "Reconnect by itself",
    "Orbit data",
    "Lowest pass",
    "Remind me before a pass",
    "Propagation data",
    "Audio format",
    "Satellites shown",
    "List of amateur satellites",
    "List of weather satellites",
    "List of space stations",
    "List of CubeSats",
    "Card design",
];

/// The other parts of the look depend on how fast the computer and its connection are.
const LOOKS: [&str; 6] = [
    "Theme",
    "Signal display",
    "Smoothing",
    "Level range",
    "Persistence",
    "3D view",
];

/// Stands before the address of a radio on the network. Such a radio is offered on the other devices too, but they do
/// not connect it by themselves, because most servers serve only one program at a time.
const RADIO: &str = "radio ";

/// Whether an address means the same radio on another device.
fn is_reachable(address: &str) -> bool {
    let Some((host, port)) = address.rsplit_once(':') else {
        return false;
    };
    let here = host == "localhost" || host.starts_with("127.") || host == "[::1]";
    !here
        && host != "usb"
        && !host.is_empty()
        && port.parse::<u16>().is_ok()
        && !address.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Whether this setting is the same on all devices. The names are those of `desktop.conf`.
fn is_shared(name: &str) -> bool {
    if let Some(address) = name.strip_prefix(RADIO) {
        return is_reachable(address);
    }
    match name.split_once('.') {
        Some(("set", name)) => EVERYWHERE.contains(&name) || own::is_line(name),
        Some(("view", name)) => LOOKS.contains(&name),
        _ => ["colors", "peak_hold", "names", "help"].contains(&name),
    }
}

/// The shared settings that differ from the first state, named as in `desktop.conf`.
fn shared(config: &Config) -> BTreeMap<String, String> {
    let first = Config::default();
    let mut all = BTreeMap::new();
    if config.palette != first.palette {
        all.insert("colors".into(), config.palette.label().into());
    }
    for (name, value, usual) in [
        ("peak_hold", config.peak_hold, first.peak_hold),
        ("names", config.names, first.names),
        ("help", config.help, first.help),
    ] {
        if value != usual {
            all.insert(name.into(), value.to_string());
        }
    }
    let set = config.set.iter().map(|(n, v)| (format!("set.{n}"), v));
    let view = config.view.iter().map(|(n, v)| (format!("view.{n}"), v));
    let radios = config.radios.iter().map(|r| full_address(&r.address));
    let radios = radios.filter(|address| is_reachable(address));
    all.extend(radios.map(|address| (format!("{RADIO}{address}"), "true".into())));
    let named = set.chain(view).filter(|(name, _)| is_shared(name));
    all.extend(named.map(|(name, value)| (name, value.clone())));
    all
}

/// The names whose value is not the same in both, with the value in `new`.
fn differences(
    old: &BTreeMap<String, String>,
    new: &BTreeMap<String, String>,
) -> Vec<(String, Option<String>)> {
    let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    names
        .into_iter()
        .filter(|name| old.get(*name) != new.get(*name))
        .map(|name| (name.clone(), new.get(name).cloned()))
        .collect()
}

/// What gives access to the places. It has a file of its own that only this user may read.
#[derive(Clone, Default, PartialEq)]
struct Accounts {
    password: String,
    /// For the network port of an Icom.
    transceiver: String,
    /// Lasting access to the files of the app in Google Drive.
    google: String,
}

/// Whether error reports went to a server of the person, which was possible up to version 0.21.
fn had_own_server(path: &Path) -> bool {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let all: Value = serde_json::from_str(&text).unwrap_or_default();
    all["reports"].as_str().is_some_and(|a| !a.is_empty())
}

impl Accounts {
    fn path() -> Option<PathBuf> {
        Some(config::folder()?.join("accounts.json"))
    }

    fn load(path: &Path) -> Self {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let all: Value = serde_json::from_str(&text).unwrap_or_default();
        let text = |name: &str| all[name].as_str().unwrap_or("").to_string();
        Self {
            password: text("server_password"),
            transceiver: text("transceiver_password"),
            google: text("google"),
        }
    }

    fn save(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
        let text = json!({
            "server_password": self.password, "transceiver_password": self.transceiver, "google": self.google,
        })
        .to_string();
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = path.with_extension(format!("{}.new", std::process::id()));
        let _ = std::fs::remove_file(&new);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&new)?;
        file.write_all(text.as_bytes())?;
        perfect_sdr_logbook::settle(&file)?;
        drop(file);
        std::fs::rename(&new, path)
    }
}

/// How this app is registered at Google, if the one who built it did that. See `docs/sync.md`.
fn google_client() -> Option<Client> {
    let of = |now: &str, built: Option<&str>| {
        let value = std::env::var(now)
            .ok()
            .or_else(|| built.map(String::from))?;
        Some(value.trim().to_string()).filter(|v| !v.is_empty())
    };
    Some(Client {
        id: of(
            "PERFECT_SDR_GOOGLE_ID",
            option_env!("PERFECT_SDR_GOOGLE_ID"),
        )?,
        secret: of(
            "PERFECT_SDR_GOOGLE_SECRET",
            option_env!("PERFECT_SDR_GOOGLE_SECRET"),
        )
        .unwrap_or_default(),
    })
}

/// The folder of iCloud Drive on this computer.
fn icloud() -> Option<PathBuf> {
    let home = crate::config::home()?;
    Some(home.join(if cfg!(windows) {
        "iCloudDrive"
    } else {
        "Library/Mobile Documents/com~apple~CloudDocs"
    }))
}

#[derive(Clone, PartialEq)]
enum Way {
    Folder(PathBuf),
    Server {
        address: String,
        user: String,
        password: String,
    },
    Google {
        client: Client,
        access: String,
    },
}

/// Where to copy what.
#[derive(Clone, PartialEq)]
struct Target {
    way: Way,
    folders: Vec<&'static str>,
}

#[derive(Clone, Default)]
struct Status {
    working: bool,
    /// The person has asked for this round.
    asked: bool,
    /// Time of the last round without an error, in seconds since 1970.
    done: Option<f64>,
    problem: Option<String>,
    /// Google wants a new sign-in.
    lost: bool,
}

/// How long something is over, in seconds.
pub fn ago(seconds: f64) -> String {
    match seconds.max(0.0) as u64 {
        s @ 0..60 => format!("{s} s ago"),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86400 => format!("{} h ago", s / 3600),
        s => format!("{} d ago", s / 86400),
    }
}

/// The thread that copies. It ends when this is dropped.
struct Worker {
    now: Sender<()>,
    status: Arc<Mutex<Status>>,
}

impl Worker {
    fn start(target: Target, root: PathBuf, device: String) -> Self {
        let (now, asked) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shown = status.clone();
        std::thread::spawn(move || work(target, root, &device, &asked, &shown));
        Self { now, status }
    }

    fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

fn work(target: Target, root: PathBuf, device: &str, asked: &Receiver<()>, status: &Mutex<Status>) {
    let tell = |change: &dyn Fn(&mut Status)| {
        if let Ok(mut status) = status.lock() {
            change(&mut status);
        }
    };
    let (every, longest) = match target.way {
        Way::Folder(_) => (OFTEN, SHORT_PAUSE),
        _ => (SELDOM, PAUSE),
    };
    enum Place {
        Drive(Drive),
        Other(Box<dyn Remote>),
    }
    let mut place = match target.way {
        Way::Folder(path) => Place::Other(Box::new(Folder::new(&path))),
        Way::Google { client, access } => {
            Place::Drive(Drive::new(&agent(), Addresses::default(), client, access))
        }
        Way::Server {
            address,
            user,
            password,
        } => match WebDav::new(&agent(), &address, &user, &password) {
            Ok(server) => Place::Other(Box::new(server)),
            Err(e) => return tell(&|s| s.problem = Some(e.clone())),
        },
    };
    let mut copier = Copier::new(root.clone(), device);
    let mut seen = None;
    let mut next = Instant::now();
    let mut pause = every;
    let mut forced = false;
    loop {
        let look = looks(&root, &target.folders).ok();
        // After an error it waits, whatever the app writes meanwhile.
        let written = pause == every && look != seen;
        if forced || written || Instant::now() >= next {
            tell(&|s| {
                s.working = true;
                s.asked = forced;
            });
            let result = match &mut place {
                Place::Drive(drive) => copier.round(drive, &target.folders),
                Place::Other(other) => copier.round(other.as_mut(), &target.folders),
            };
            let lost = matches!(&place, Place::Drive(drive) if drive.lost);
            let partly = match &place {
                Place::Drive(_) => None,
                Place::Other(other) => other.problem(),
            };
            pause = match &result {
                Ok(_) => every,
                Err(_) => (pause * 2).min(longest),
            };
            // What was received is not news. What the app wrote in this moment is sent in the next round.
            seen = match &result {
                Ok(copied) if copied.received > 0 => looks(&root, &target.folders).ok(),
                _ => look,
            };
            next = Instant::now() + pause;
            tell(&|s| {
                s.working = false;
                s.lost = lost;
                s.problem = result.as_ref().err().cloned().or_else(|| partly.clone());
                if result.is_ok() {
                    s.done = Some(now());
                }
            });
            if lost {
                return;
            }
        }
        forced = match asked.recv_timeout(LOOK) {
            Ok(()) => {
                while asked.try_recv().is_ok() {}
                true
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
    }
}

/// A sign-in that waits for the person in the browser.
struct Waiting {
    page: String,
    wanted: Arc<AtomicBool>,
    result: Receiver<Result<String, String>>,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Sync {
    accounts: Accounts,
    target: Option<Target>,
    worker: Option<Worker>,
    waiting: Option<Waiting>,
    /// Page to be opened in the browser.
    pub open: Option<String>,
    /// The problem that was told last.
    told: Option<String>,
    /// The shared settings when they were last compared: those in use, and those in the files.
    agreed: Option<[BTreeMap<String, String>; 2]>,
}

impl Sync {
    pub fn is_signed_in(&self) -> bool {
        !self.accounts.google.is_empty()
    }

    /// Lasting access to Google Drive, only to keep it out of the log.
    pub fn google_access(&self) -> &str {
        &self.accounts.google
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }
}

impl Station {
    /// Reads what gives access to the places, at the start.
    pub fn load_accounts(&mut self) {
        if let Some(path) = Accounts::path() {
            self.shared.accounts = Accounts::load(&path);
        }
        let password = self.shared.accounts.password.clone();
        self.texts.insert(PASSWORD, password);
        let password = self.shared.accounts.transceiver.clone();
        self.texts.insert(transceiver::PASSWORD, password);
        if Accounts::path().is_some_and(|p| had_own_server(&p)) {
            self.forget_own_server();
        }
    }

    /// Who sent reports to a server of their own has not agreed to send them to the developer, so that is off again, and
    /// the app says so. The address goes last, so that nothing is sent if the settings could not be saved.
    fn forget_own_server(&mut self) {
        self.on.remove(journal::SWITCH);
        self.config.set.remove(journal::SWITCH);
        self.config.told_reports = false;
        match config::save(&self.config) {
            Ok(()) => self.save_accounts(),
            Err(e) => log::error!(target: "settings", "{e}"),
        }
    }

    fn save_accounts(&mut self) {
        let done = Accounts::path()
            .ok_or("there is no home folder".to_string())
            .and_then(|p| self.shared.accounts.save(&p).map_err(|e| e.to_string()));
        if let Err(e) = done {
            self.complain("settings", format!("The passwords could not be saved: {e}"));
        }
    }

    /// Where the data goes, or why it goes nowhere.
    fn target(&self) -> Result<Target, &'static str> {
        let way = match self.option(PLACE) {
            ICLOUD => match icloud().filter(|f| f.is_dir()) {
                Some(folder) => Way::Folder(folder),
                None => return Err("iCloud Drive is not switched on on this computer."),
            },
            FOLDER => match self.text("Sync folder").trim() {
                "" => return Err("Choose a folder that your devices share."),
                folder => {
                    let folder = match (folder.strip_prefix("~/"), crate::config::home()) {
                        (Some(rest), Some(home)) => home.join(rest),
                        _ => PathBuf::from(folder),
                    };
                    if !folder.is_absolute() {
                        return Err("The folder needs its whole path.");
                    }
                    Way::Folder(folder)
                }
            },
            SERVER => match self.text("Server address").trim() {
                "" | "https://" => return Err("Enter the address of your server."),
                address => Way::Server {
                    address: address.into(),
                    user: self.text("Server user").trim().into(),
                    password: self.text(PASSWORD).into(),
                },
            },
            GOOGLE => {
                let client = google_client()
                    .ok_or("This version of the app is not registered at Google yet.")?;
                if !self.shared.is_signed_in() {
                    return Err("Sign in at Google to begin.");
                }
                Way::Google {
                    client,
                    access: self.shared.accounts.google.clone(),
                }
            }
            _ => return Err("Everything stays on this device."),
        };
        let mut folders = Vec::new();
        if self.is_on("Sync logbook") {
            folders.push("logbook");
        }
        if self.is_on("Sync settings") {
            folders.extend(["memories", "settings", "designs"]);
        }
        if folders.is_empty() {
            return Err("Nothing is chosen to be copied.");
        }
        Ok(Target { way, folders })
    }

    /// Starts and stops the thread as the settings say; runs every two seconds.
    pub fn follow_sync(&mut self) {
        let finished = self.shared.waiting.as_ref().and_then(|w| {
            use std::sync::mpsc::TryRecvError;
            match w.result.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("The sign-in broke off".into())),
            }
        });
        if let Some(result) = finished {
            self.shared.waiting = None;
            match result {
                Ok(access) => {
                    self.shared.accounts.google = access;
                    self.save_accounts();
                    self.say("Signed in at Google");
                }
                Err(e) => self.complain("sync", e),
            }
        }
        // Not with half an address or password.
        if self
            .editing
            .is_some_and(|f| FIELDS.contains(&f) || SECRETS.contains(&f))
        {
            return;
        }
        let accounts = Accounts {
            password: self.text(PASSWORD).into(),
            transceiver: self.text(transceiver::PASSWORD).into(),
            google: self.shared.accounts.google.clone(),
        };
        if self.shared.accounts != accounts {
            self.shared.accounts = accounts;
            self.save_accounts();
        }
        let target = self.target().ok();
        if self.shared.target != target {
            self.shared.told = None;
            self.shared.agreed = None;
            self.shared.worker = match (&target, config::folder()) {
                (Some(target), Some(root)) => {
                    let device = self.config.device.clone();
                    Some(Worker::start(target.clone(), root, device))
                }
                _ => None,
            };
            self.shared.target = target;
            self.cards.changed = true;
        }
        if let Some(status) = self.shared.worker.as_ref().map(Worker::status) {
            if status.lost && self.shared.is_signed_in() {
                self.shared.accounts.google.clear();
                self.save_accounts();
            }
            if status.problem != self.shared.told {
                match &status.problem {
                    Some(problem) => {
                        log::error!(target: "sync", "{}: {problem}", self.option(PLACE));
                        self.say(format!("Sync: {problem}"));
                    }
                    None => log::info!(target: "sync", "{}: works again", self.option(PLACE)),
                }
                self.shared.told = status.problem;
            }
        }
    }

    pub fn sync_now(&mut self) -> Result<(), String> {
        // The settings may have changed a moment ago.
        self.follow_sync();
        match &self.shared.worker {
            Some(worker) => {
                let _ = worker.now.send(());
                Ok(())
            }
            None => Err(self.target().err().unwrap_or("Not ready yet.").into()),
        }
    }

    /// Opens the page of Google in the browser and returns its address.
    pub fn sign_in(&mut self) -> Result<String, String> {
        let client =
            google_client().ok_or("This version of the app is not registered at Google yet")?;
        let addresses = Addresses::default();
        let sign_in = SignIn::start(&addresses, &client)?;
        let page = sign_in.page.clone();
        let wanted = Arc::new(AtomicBool::new(true));
        let (sender, result) = channel();
        let goes_on = wanted.clone();
        std::thread::spawn(move || {
            let wanted = || goes_on.load(Ordering::Relaxed);
            let _ = sender.send(sign_in.finish(&agent(), &addresses, &client, wanted));
        });
        self.shared.waiting = Some(Waiting {
            page: page.clone(),
            wanted,
            result,
        });
        self.shared.open = Some(page.clone());
        Ok(page)
    }

    /// Forgets the access on this device. The files in the Drive stay there for the others.
    pub fn sign_out(&mut self) {
        self.shared.waiting = None;
        self.shared.accounts.google.clear();
        self.save_accounts();
        self.follow_sync();
    }

    /// One line about how it goes.
    pub fn sync_words(&self) -> String {
        if let Err(reason) = self.target() {
            return reason.into();
        }
        let status = self.shared.worker.as_ref().map(Worker::status);
        match status.unwrap_or_default() {
            Status { working: true, .. } => "Copying".into(),
            Status {
                problem: Some(problem),
                ..
            } => problem,
            Status {
                done: Some(time), ..
            } => format!("Up to date, {}", ago(now() - time)),
            _ => "Starting".into(),
        }
    }

    /// The state for the button at the top, in a word or two, and whether it is a problem.
    pub fn sync_short(&self) -> (String, bool) {
        let Some(worker) = &self.shared.worker else {
            return ("Sync off".into(), false);
        };
        let status = worker.status();
        match status {
            // The rounds that come by themselves every few seconds would only flicker.
            Status {
                working: true,
                asked: true,
                ..
            } => ("Syncing".into(), false),
            Status {
                problem: Some(_), ..
            } => ("Sync problem".into(), true),
            Status {
                done: Some(time), ..
            } => (format!("Sync  {}", ago(now() - time)), false),
            _ => ("Syncing".into(), false),
        }
    }

    /// The button at the top. Where it cannot help by itself, the settings say what is wrong.
    pub fn press_sync(&mut self) {
        let problem = self.sync_short().1;
        if self.sync_now().is_err() || problem {
            self.open_settings("Sync");
        }
    }

    /// For other programs. It never contains the password or the access to Google.
    pub fn sync_state(&self) -> Value {
        let status = self.shared.worker.as_ref().map(Worker::status);
        let status = status.unwrap_or_default();
        let target = self.target();
        json!({
            "keep_data_in": self.option(PLACE),
            "running": self.shared.worker.is_some(),
            "copied": target.as_ref().map_or(Vec::new(), |t| t.folders.clone()),
            "status": self.sync_words(),
            "problem": status.problem.or(target.err().map(String::from)),
            "seconds_since_last": status.done.map(|t| (now() - t).round()),
            "password_set": !self.text(PASSWORD).is_empty(),
            "google": {
                "available": google_client().is_some(),
                "signed_in": self.shared.is_signed_in(),
                "waiting_for_person_at": self.shared.waiting.as_ref().map(|w| &w.page),
            },
        })
    }

    /// Whether the settings can be compared now for the first time. Before the first look at the other side, a new
    /// device does not know that there are settings, and would put its own above them.
    pub fn settings_wait(&self) -> bool {
        let target = self.shared.target.as_ref();
        self.shared.agreed.is_none()
            && target.is_some_and(|t| t.folders.contains(&"settings"))
            && (self.records.knows_settings()
                || self
                    .shared
                    .worker
                    .as_ref()
                    .is_some_and(|w| w.status().done.is_some()))
    }

    /// Whether own card designs go to the other devices, and what those have was looked at in the last seconds.
    pub fn designs_can_be_shared(&self, seconds: f64) -> bool {
        let target = self.shared.target.as_ref();
        let status = self.shared.worker.as_ref().map(Worker::status);
        target.is_some_and(|t| t.folders.contains(&"designs"))
            && status
                .is_some_and(|s| s.problem.is_none() && s.done.is_some_and(|t| now() - t < seconds))
    }

    /// Writes changed settings into the file for the other devices, and uses those that came from them.
    /// The first time, what the others have counts more, and what only this device has is added.
    pub fn exchange_settings(&mut self) {
        if self.shared.agreed.is_none() && !self.settings_wait() {
            return;
        }
        if self.is_busy() {
            // Not every letter and every step of a slider. It is saved again when that is over.
            self.unsaved = true;
            return;
        }
        let mine = shared(&self.config);
        let [used, mut known] = self.shared.agreed.clone().unwrap_or_else(|| {
            let known = |(name, _): &(&String, &String)| self.records.knows_setting(name);
            let old: BTreeMap<_, _> = mine
                .iter()
                .filter(known)
                .map(|(n, v)| (n.clone(), v.clone()))
                .collect();
            [old.clone(), old]
        });
        let changes = differences(&used, &mine);
        if let Err(e) = self.records.save_settings(&changes) {
            self.notice = Some((e, self.ticks + 240));
            return;
        }
        for (name, value) in changes {
            match value {
                Some(value) => known.insert(name, value),
                None => known.remove(&name),
            };
        }
        let mut theirs = self.records.settings();
        theirs.retain(|name, _| is_shared(name));
        let news = differences(&known, &theirs);
        for (name, value) in &news {
            self.use_setting(name, value.as_deref());
        }
        let is_own = |name: &str| name.strip_prefix("set.").is_some_and(own::is_line);
        if news.iter().any(|n| is_own(&n.0)) {
            self.learn_callsigns();
        }
        if !news.is_empty() {
            self.note_controls();
            self.sync();
        }
        self.shared.agreed = Some([shared(&self.config), theirs]);
    }

    /// Sets one line of `desktop.conf` while the app runs; `None` is the first state.
    fn use_setting(&mut self, name: &str, value: Option<&str>) {
        let first = Config::default();
        let truth = |usual: bool| value.and_then(|v| v.parse().ok()).unwrap_or(usual);
        match (name, name.split_once('.')) {
            ("colors", _) => {
                let chosen = Palette::ALL
                    .into_iter()
                    .find(|p| Some(p.label()) == value)
                    .unwrap_or(first.palette);
                self.config.palette = chosen;
            }
            ("peak_hold", _) => self.config.peak_hold = truth(first.peak_hold),
            ("names", _) => self.config.names = truth(first.names),
            ("help", _) => self.config.help = truth(first.help),
            _ if name.starts_with(RADIO) => {
                // One that is gone elsewhere may still be wanted here.
                if value.is_some() {
                    self.offer_radio(&name[RADIO.len()..]);
                }
            }
            (_, Some(("set", name))) => self.set_control(name, value),
            (_, Some(("view", name))) => {
                match value {
                    Some(value) => _ = self.config.view.insert(name.into(), value.into()),
                    None => _ = self.config.view.remove(name),
                }
                if name == "Theme" {
                    themes::choose(value.unwrap_or(themes::DEFAULT));
                } else if let Some(switch) = VIEW_SWITCHES.into_iter().find(|s| *s == name) {
                    if value == Some("true") {
                        self.on.insert(switch);
                    } else {
                        self.on.remove(switch);
                    }
                } else if let Some(option) = VIEW_OPTIONS.into_iter().find(|o| *o == name) {
                    let entries = Self::entries(option);
                    let chosen = entries.into_iter().find(|e| Some(*e) == value);
                    if let Some(chosen) = chosen.or(self.defaults.option(option)) {
                        self.options.insert(option, chosen);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_ago() {
        let words = [-3.0, 12.7, 60.0, 3599.0, 7200.0, 200_000.0].map(ago);
        assert_eq!(
            words,
            [
                "0 s ago",
                "12 s ago",
                "1 min ago",
                "59 min ago",
                "2 h ago",
                "2 d ago"
            ]
        );
    }

    #[test]
    fn some_settings_stay_on_their_computer() {
        for name in [
            "device",
            "mcp",
            "address",
            "radio.2.gain",
            "window.map",
            "size.map",
            "view.Bandwidth",
            "set.Server password",
            "set.Send error reports",
            "set.Keep data in",
            "set.Microphone",
            "set.Morse text",
            "set.Speaker",
            "radio usb:1",
            "radio localhost:1234",
            "radio 127.0.0.1:1234",
            "radio nas",
        ] {
            assert!(!is_shared(name), "{name}");
        }
        for name in [
            "set.Callsign",
            "set.Callsign in use",
            "set.Own callsign 0",
            "view.Theme",
            "colors",
            "radio nas.local:1234",
        ] {
            assert!(is_shared(name), "{name}");
        }
    }

    /// Otherwise a new name for a setting would silently end its sync.
    #[test]
    fn every_shared_setting_exists() {
        for name in EVERYWHERE {
            let known = crate::commands::switches().any(|s| s == name)
                || crate::panels::CHOICES.iter().any(|c| c.0 == name)
                || !Station::entries(name).is_empty()
                || ["Callsign", "Grid locator", "Height, m"].contains(&name)
                || crate::cards::OWN.iter().any(|o| o.0 == name);
            assert!(known, "{name}");
        }
    }

    #[test]
    fn only_what_was_changed_is_shared() {
        let mut config = Config::default();
        assert!(shared(&config).is_empty());
        config.names = false;
        config.set.insert("Callsign".into(), "TA0ABC".into());
        config.set.insert("Speaker".into(), "Headphones".into());
        config.radios[0].address = "NAS.local".into();
        let mut now = shared(&config);
        assert!(now.remove("radio nas.local:1234").is_some());
        assert_eq!(now.len(), 2);
        assert_eq!(now["names"], "false");
        let old = BTreeMap::from([("help".to_string(), "true".to_string())]);
        assert_eq!(
            differences(&old, &now),
            [
                ("help".to_string(), None),
                ("names".into(), Some("false".into())),
                ("set.Callsign".into(), Some("TA0ABC".into())),
            ]
        );
    }

    #[test]
    fn notices_a_server_for_reports_from_before() {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        let path = folder.join("accounts.json");
        assert!(!had_own_server(&path));
        std::fs::create_dir_all(&folder).unwrap();
        for (text, had) in [
            (
                r#"{"google": "c", "reports": "https://key@radio.local/1"}"#,
                true,
            ),
            (r#"{"google": "c", "reports": ""}"#, false),
            (r#"{"google": "c"}"#, false),
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(had_own_server(&path), had, "{text}");
        }
        Accounts::load(&path).save(&path).unwrap();
        assert!(!had_own_server(&path));
        assert_eq!(Accounts::load(&path).google, "c");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn accounts_are_only_for_this_user() {
        let folder = std::env::temp_dir().join(perfect_sdr_logbook::new_id());
        let path = folder.join("accounts.json");
        let accounts = Accounts {
            password: "a \"b\"".into(),
            transceiver: "d".into(),
            google: "c".into(),
        };
        accounts.save(&path).unwrap();
        accounts.save(&path).unwrap();
        assert!(Accounts::load(&path) == accounts);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
        assert!(Accounts::load(&path) == Accounts::default());
    }
}
