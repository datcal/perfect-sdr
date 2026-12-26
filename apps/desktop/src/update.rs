// SPDX-License-Identifier: MPL-2.0

//! Finds newer versions of the app on GitHub and puts them in the place of this one.
//!
//! The new version takes exactly the place of the old one, so there are never two. Whatever goes wrong before, the old
//! one stays. What a package manager installed is left to it.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui::Context;
use serde_json::{Value, json};

use crate::VERSION;
use crate::orbit_data::agent;
use crate::station::Station;

const LATEST: &str = "https://api.github.com/repos/perfect-sdr/perfect-sdr/releases/latest";
/// Where downloads may come from: the organization, and the place of the project before 0.20.
const DOWNLOADS: [&str; 2] = [
    "https://github.com/perfect-sdr/perfect-sdr/releases/download/",
    "https://github.com/datcal/perfect-sdr/releases/download/",
];
const PAGE: &str = "https://github.com/perfect-sdr/perfect-sdr/releases/latest";

/// Whether GitHub is asked for new versions. An app from the App Store gets them from there.
pub const ASKS: bool = !crate::MOBILE;
/// The switch for looking without being asked.
pub const BY_ITSELF: &str = "Look for new versions";
/// First look after the start, and time between two.
const SOON: Duration = Duration::from_secs(5);
const LATER: Duration = Duration::from_secs(6 * 3600);

/// No download is nearly as large, in bytes.
const LARGEST: u64 = 500 << 20;
/// Folder beside the app for the time of the update. Renaming only works on the same disk.
const WORK: &str = ".perfect-sdr-update";
/// Name of the old version in there.
const OLD: &str = "old";

/// What has to be replaced.
#[derive(Clone, Debug, PartialEq)]
enum Installed {
    /// The .app of macOS.
    Bundle(PathBuf),
    AppImage(PathBuf),
    /// Only the program file, from the archive for Linux or Windows.
    Program(PathBuf),
}

impl Installed {
    fn path(&self) -> &Path {
        match self {
            Self::Bundle(path) | Self::AppImage(path) | Self::Program(path) => path,
        }
    }

    /// End of the name of the download that fits.
    fn ending(&self) -> &'static str {
        match self {
            Self::AppImage(_) => "AppImage",
            Self::Program(_) if cfg!(target_os = "linux") => "tar.gz",
            _ => "zip",
        }
    }

    fn work(&self) -> Option<PathBuf> {
        Some(self.path().parent()?.join(WORK))
    }
}

/// Where this app is, or why it cannot replace itself. Looked up once, because the path changes with an update.
fn installed() -> &'static Result<Installed, &'static str> {
    static PLACE: OnceLock<Result<Installed, &str>> = OnceLock::new();
    PLACE.get_or_init(|| {
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        match std::env::current_exe() {
            Ok(program) => locate(
                &program,
                variable("APPDIR"),
                variable("APPIMAGE"),
                VERSION.contains('+'),
            ),
            Err(_) => Err("The app does not know where it is installed."),
        }
    })
}

fn locate(
    program: &Path,
    appdir: Option<PathBuf>,
    appimage: Option<PathBuf>,
    own_build: bool,
) -> Result<Installed, &'static str> {
    if cfg!(target_os = "android") {
        return Err("New versions come from the computer that has built this one.");
    }
    if cfg!(target_os = "ios") {
        return Err(
            "New versions come from the App Store, or from the computer that has built this one.",
        );
    }
    if own_build {
        return Err("This app was built from the source code. Build it again to update it.");
    }
    let folder = program.parent().unwrap_or(Path::new(""));
    if cfg!(target_os = "macos") {
        if program
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
        {
            return Err(
                "macOS runs the app from a protected copy. Move Perfect SDR into the Applications folder, and open it there.",
            );
        }
        return match program.ancestors().nth(3) {
            Some(bundle) if bundle.extension().is_some_and(|e| e == "app") => {
                Ok(Installed::Bundle(bundle.into()))
            }
            _ => Err("The app is not in its usual form, Perfect SDR.app."),
        };
    }
    if cfg!(windows) {
        return Ok(Installed::Program(program.into()));
    }
    // Other AppImages give these variables to the programs they start.
    if let (Some(appdir), Some(file)) = (appdir, appimage)
        && program.starts_with(appdir)
    {
        return Ok(Installed::AppImage(file));
    }
    if program.starts_with("/app") {
        return Err("Installed with Flatpak. Load the new .flatpak file and install it.");
    }
    if program.starts_with("/usr") && !program.starts_with("/usr/local") {
        return Err("Installed as a package. Load the new .deb or .rpm file and install it.");
    }
    if folder.ends_with("bin") {
        return Ok(Installed::Program(program.into()));
    }
    Err("The app is not in the folder it came with.")
}

/// The three numbers of a version such as `v0.7.1`; nothing for any other text.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let version = version.split('+').next()?;
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
    parts?.try_into().ok()
}

fn is_newer(version: &str, than: &str) -> bool {
    match (numbers(version), numbers(than)) {
        (Some(new), Some(old)) => new > old,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Asset {
    name: String,
    address: String,
    size: u64,
    /// SHA-256 in hexadecimal digits.
    sum: String,
}

impl Asset {
    fn is_ours(&self) -> bool {
        DOWNLOADS.iter().any(|d| self.address.starts_with(d))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Release {
    /// Without the v.
    version: String,
    assets: Vec<Asset>,
}

impl Release {
    fn parse(text: &str) -> Option<Self> {
        let all: Value = serde_json::from_str(text).ok()?;
        let tag = all["tag_name"].as_str()?;
        numbers(tag)?;
        let assets = all["assets"].as_array()?.iter().filter_map(|asset| {
            Some(Asset {
                name: asset["name"].as_str()?.into(),
                address: asset["browser_download_url"].as_str()?.into(),
                size: asset["size"].as_u64()?,
                sum: asset["digest"].as_str()?.strip_prefix("sha256:")?.into(),
            })
        });
        Some(Self {
            version: tag.trim_start_matches('v').into(),
            assets: assets.collect(),
        })
    }

    /// The name of a download without its ending; also that of the folder in it.
    fn name(&self) -> String {
        let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
        format!("perfect-sdr-v{}-{system}-{processor}", self.version)
    }

    fn asset(&self, ending: &str) -> Option<&Asset> {
        let name = format!("{}.{ending}", self.name());
        self.assets.iter().find(|a| a.name == name)
    }
}

fn latest(source: &str) -> Result<Release, String> {
    let text = agent()
        .get(source)
        .header("Accept", "application/vnd.github+json")
        .call()
        .and_then(|mut answer| answer.body_mut().read_to_string())
        .map_err(|e| format!("GitHub cannot be asked: {e}"))?;
    Release::parse(&text).ok_or_else(|| "GitHub gave an answer that makes no sense".into())
}

/// Loads a file and compares it with its checksum. Counts the bytes that have arrived.
fn load(asset: &Asset, to: &Path, arrived: &AtomicU64) -> Result<(), String> {
    if asset.size > LARGEST {
        return Err("the download is too large".into());
    }
    let mut answer = agent()
        .get(&asset.address)
        .config()
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .build()
        .call()
        .map_err(|e| e.to_string())?;
    // One more, to notice a file that is too long.
    let mut body = answer.body_mut().as_reader().take(asset.size + 1);
    let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let mut part = vec![0; 64 << 10];
    loop {
        let count = body.read(&mut part).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        sum.update(&part[..count]);
        file.write_all(&part[..count]).map_err(|e| e.to_string())?;
        arrived.fetch_add(count as u64, Ordering::Relaxed);
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let sum = sum.finish();
    let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if sum != asset.sum {
        return Err("the download is damaged".into());
    }
    Ok(())
}

/// Runs a program to its end and returns what it wrote.
fn run(command: &mut Command) -> Result<String, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command.output().map_err(|e| format!("{name}: {e}"))?;
    if !output.status.success() {
        let words = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{name}: {} {}", output.status, words.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Unpacks a download with what the system has, and returns what takes the place of the old version.
fn unpack(what: &Installed, file: &Path, into: &Path, name: &str) -> Result<PathBuf, String> {
    match what {
        Installed::AppImage(_) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
            Ok(file.into())
        }
        Installed::Bundle(_) => {
            // Like the Finder; keeps what the signature needs.
            let mut ditto = Command::new("/usr/bin/ditto");
            run(ditto.args(["-x", "-k"]).arg(file).arg(into))?;
            Ok(into.join(name).join("Perfect SDR.app"))
        }
        Installed::Program(_) => {
            // The tar of Windows also reads zip files. Another one may be found first in the path.
            let root = std::env::var_os("SystemRoot").filter(|_| cfg!(windows));
            let tar = root.map_or("tar".into(), |r| {
                PathBuf::from(r).join("System32").join("tar.exe")
            });
            run(Command::new(tar).arg("-xf").arg(file).arg("-C").arg(into))?;
            let program = if cfg!(windows) {
                "perfect-sdr.exe"
            } else {
                "bin/perfect-sdr"
            };
            Ok(into.join(name).join(program))
        }
    }
}

/// Starts the new version once, so that one that does not run here never replaces one that does.
fn try_out(what: &Installed, new: &Path, version: &str) -> Result<(), String> {
    let program = match what {
        Installed::Bundle(_) => new.join("Contents/MacOS/perfect-sdr"),
        _ => new.into(),
    };
    let words = run(Command::new(program).arg("--version"))
        .map_err(|e| format!("the new version does not run here: {e}"))?;
    if words.trim() != format!("perfect-sdr {version}") {
        return Err("the download is not the version it should be".into());
    }
    Ok(())
}

/// Puts the new version where the old one is. The old one goes into the folder `work`, and back if that fails.
fn swap(place: &Path, new: &Path, work: &Path) -> std::io::Result<()> {
    let old = work.join(OLD);
    std::fs::rename(place, &old)?;
    std::fs::rename(new, place).inspect_err(|_| _ = std::fs::rename(&old, place))
}

fn install(release: &Release, what: &Installed, arrived: &AtomicU64) -> Result<(), String> {
    let asset = release
        .asset(what.ending())
        .ok_or("this version has no download for this computer")?;
    let work = what.work().ok_or("there is no folder")?;
    let refused = |e: std::io::Error| {
        let help = match e.kind() {
            std::io::ErrorKind::PermissionDenied if cfg!(target_os = "macos") => {
                ". Allow Perfect SDR in System Settings, Privacy & Security, App Management"
            }
            std::io::ErrorKind::PermissionDenied => ". You may not change the folder of the app",
            _ => "",
        };
        format!("{}: {e}{help}", what.path().display())
    };
    // From an update that broke off.
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir(&work).map_err(refused)?;
    let steps = || {
        let file = work.join(&asset.name);
        load(asset, &file, arrived)?;
        let new = unpack(what, &file, &work, &release.name())?;
        try_out(what, &new, &release.version)?;
        swap(what.path(), &new, &work).map_err(refused)
    };
    let result = steps();
    // Windows keeps the old program until it ends; then `tidy` removes it.
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Removes the version before this one, if that was not possible while it ran.
fn tidy() {
    if let Ok(what) = installed()
        && let Some(work) = what.work()
        && work.join(OLD).exists()
    {
        let _ = std::fs::remove_dir_all(work);
    }
}

enum Job {
    /// Also whether somebody asked for it.
    Look(Receiver<Result<Release, String>>, bool),
    Install(Receiver<Result<(), String>>, Arc<AtomicU64>),
}

pub struct Updates {
    /// A version that is newer than this one.
    found: Option<Release>,
    job: Option<Job>,
    next: Instant,
    /// GitHub was asked and has nothing newer.
    newest: bool,
    problem: Option<String>,
    /// The new version is in its place and starts with the next start.
    ready: bool,
    restart: bool,
}

impl Updates {
    pub fn new() -> Self {
        tidy();
        Self {
            found: None,
            job: None,
            next: Instant::now() + SOON,
            newest: false,
            problem: None,
            ready: false,
            restart: false,
        }
    }

    fn look(&mut self, asked: bool) {
        let (sender, result) = channel();
        std::thread::spawn(move || _ = sender.send(latest(LATEST)));
        self.job = Some(Job::Look(result, asked));
        self.next = Instant::now() + LATER;
        self.problem = None;
    }

    fn percent(&self) -> Option<u64> {
        let Some(Job::Install(_, arrived)) = &self.job else {
            return None;
        };
        let what = installed().as_ref().ok()?;
        let size = self.found.as_ref()?.asset(what.ending())?.size.max(1);
        Some((arrived.load(Ordering::Relaxed) * 100 / size).min(100))
    }

    /// Why a new version has to be installed by hand.
    pub fn by_hand(&self) -> &'static str {
        installed().as_ref().err().copied().unwrap_or("")
    }

    /// For the settings.
    pub fn words(&self) -> String {
        let version = self.found.as_ref().map_or("", |r| &r.version);
        match (&self.job, &self.problem) {
            (Some(Job::Look(..)), _) => "Looking".into(),
            (Some(Job::Install(..)), _) => match self.percent() {
                Some(100) => format!("Installing {version}"),
                percent => format!("Loading {version}, {} %", percent.unwrap_or(0)),
            },
            (None, Some(problem)) => problem.clone(),
            (None, None) if self.ready => format!("{version} is installed"),
            (None, None) if self.found.is_some() => format!("{version} is available"),
            (None, None) if self.newest => "This is the newest version".into(),
            _ => String::new(),
        }
    }

    /// Label of the button for the next step, if there is one now.
    pub fn step(&self) -> Option<&'static str> {
        match (&self.job, &self.found) {
            _ if !ASKS => None,
            (Some(_), _) => None,
            (None, None) => Some("Look now"),
            (None, Some(_)) if self.ready => Some("Restart"),
            (None, Some(_)) if installed().is_ok() => Some("Update"),
            (None, Some(_)) => Some("Download"),
        }
    }

    /// For the bar at the top; only there if there is a new version.
    pub fn button(&self) -> Option<String> {
        let version = &self.found.as_ref()?.version;
        Some(match &self.job {
            Some(Job::Install(..)) => self.words(),
            _ if self.ready => "Restart to update".into(),
            _ => format!("Update to {version}"),
        })
    }
}

impl Station {
    /// Does what the button says.
    pub fn update_step(&mut self) {
        let done = match self.updates.step() {
            Some("Look now") => {
                self.updates.look(true);
                Ok(())
            }
            Some("Restart") => self.restart_updated(),
            Some("Update") => self.install_update(),
            Some(_) => {
                self.shared.open = Some(PAGE.into());
                Ok(())
            }
            None => Ok(()),
        };
        if let Err(e) = done {
            self.say(e);
        }
    }

    pub fn look_for_update(&mut self) -> Result<(), String> {
        if !ASKS {
            return Err(self.updates.by_hand().into());
        }
        if self.updates.job.is_some() || self.updates.ready {
            return Err(format!("Not now: {}", self.updates.words()));
        }
        self.updates.look(true);
        Ok(())
    }

    pub fn install_update(&mut self) -> Result<(), String> {
        let updates = &mut self.updates;
        if updates.job.is_some() || updates.ready {
            return Err(format!("Not now: {}", updates.words()));
        }
        let release = updates
            .found
            .clone()
            .ok_or("No newer version is known. Look for one first")?;
        let what = installed().clone()?;
        // The checksum comes from the same answer, so the file has to be from this project too.
        if release.asset(what.ending()).is_some_and(|a| !a.is_ours()) {
            return Err("The download is not on the page of the project".into());
        }
        let arrived = Arc::new(AtomicU64::new(0));
        let (sender, result) = channel();
        let count = arrived.clone();
        std::thread::spawn(move || _ = sender.send(install(&release, &what, &count)));
        updates.problem = None;
        updates.job = Some(Job::Install(result, arrived));
        Ok(())
    }

    pub fn restart_updated(&mut self) -> Result<(), String> {
        if !self.updates.ready {
            return Err("No new version is installed yet".into());
        }
        self.updates.restart = true;
        Ok(())
    }

    /// Looks at GitHub now and then, and notices what has finished; runs twice a second.
    pub fn follow_updates(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.updates.restart)
            && let Ok(what) = installed()
        {
            cx.set_restart_path(what.path().into());
            cx.set_restart_arguments(std::env::args_os().skip(1).collect());
            cx.restart();
            return;
        }
        let by_itself = ASKS && self.is_on(BY_ITSELF) && !VERSION.contains('+');
        let updates = &mut self.updates;
        let mut news = None;
        match &updates.job {
            None if by_itself && !updates.ready && Instant::now() >= updates.next => {
                updates.look(false);
            }
            None => {}
            Some(Job::Look(result, asked)) => {
                let result = match result.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    result => result.unwrap_or_else(|_| Err("GitHub cannot be asked".into())),
                };
                match result {
                    Ok(release) => {
                        updates.newest = !is_newer(&release.version, VERSION);
                        updates.found = (!updates.newest).then_some(release);
                    }
                    // Without internet nobody wants to hear about it at every start.
                    Err(e) if *asked => updates.problem = Some(e),
                    Err(_) => {}
                }
                updates.job = None;
            }
            Some(Job::Install(result, _)) => {
                let result = match result.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    result => result.unwrap_or_else(|_| Err("it broke off".into())),
                };
                updates.job = None;
                match result {
                    Ok(()) => updates.ready = true,
                    Err(e) => {
                        log::error!(target: "update", "Not updated: {e}");
                        updates.problem = Some(format!("Not updated: {e}"));
                    }
                }
                news = Some(updates.words());
            }
        }
        if let Some(news) = news {
            self.say(news);
        }
    }

    pub fn update_state(&self) -> Value {
        let updates = &self.updates;
        json!({
            "version": VERSION,
            "newer": updates.found.as_ref().map(|r| &r.version),
            "state": updates.words(),
            "installed": updates.ready,
            "by_hand": Some(updates.by_hand()).filter(|w| !w.is_empty()),
            "busy": updates.job.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("0.7.2", "0.7.1+4d1e661"));
        assert!(!is_newer("0.7.1", "0.7.1+4d1e661"));
        assert!(!is_newer("0.7.0", "0.7.1"));
        assert!(!is_newer("nightly", "0.7.1"));
        assert!(!is_newer("0.8.0-beta", "0.7.1"));
    }

    #[test]
    fn reads_an_answer_of_github() {
        let text = r#"{"tag_name": "v0.7.0", "assets": [
            {"name": "SHA256SUMS.txt", "size": 1, "browser_download_url": "https://x", "digest": null},
            {"name": "a.zip", "size": 7, "browser_download_url": "https://y", "digest": "sha256:ab"}]}"#;
        let release = Release::parse(text).unwrap();
        assert_eq!(release.version, "0.7.0");
        assert_eq!(release.assets.len(), 1);
        assert_eq!(release.assets[0].sum, "ab");
        assert!(Release::parse(r#"{"message": "rate limit"}"#).is_none());
    }

    #[test]
    fn takes_downloads_only_from_the_project() {
        let ours = |address: &str| {
            let (name, sum) = (String::new(), String::new());
            let address = address.into();
            Asset {
                name,
                address,
                size: 1,
                sum,
            }
            .is_ours()
        };
        assert!(ours(
            "https://github.com/datcal/perfect-sdr/releases/download/v1.0.0/a.zip"
        ));
        assert!(ours(
            "https://github.com/perfect-sdr/perfect-sdr/releases/download/v1.0.0/a.zip"
        ));
        assert!(!ours(
            "https://github.com/perfect-sdr/other/releases/download/v1.0.0/a.zip"
        ));
        assert!(!ours(
            "https://github.com.example.org/perfect-sdr/perfect-sdr/releases/download/a.zip"
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn knows_how_it_was_installed() {
        let at = |program: &str| locate(Path::new(program), None, None, false);
        let program = "/home/me/.local/bin/perfect-sdr";
        assert_eq!(at(program), Ok(Installed::Program(program.into())));
        assert!(at("/usr/bin/perfect-sdr").unwrap_err().contains(".deb"));
        assert!(at("/app/bin/perfect-sdr").unwrap_err().contains("Flatpak"));
        assert!(at("/home/me/perfect-sdr/target/release/perfect-sdr").is_err());
        let image = |program: &str| {
            let (folder, file) = ("/tmp/.mount_x".into(), "/home/me/p.AppImage".into());
            locate(Path::new(program), Some(folder), Some(file), false)
        };
        let expected = Installed::AppImage("/home/me/p.AppImage".into());
        assert_eq!(image("/tmp/.mount_x/usr/bin/perfect-sdr"), Ok(expected));
        // Started from the terminal of another AppImage.
        assert_eq!(image(program), at(program));
        assert!(locate(Path::new(program), None, None, true).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finds_the_bundle() {
        let at = |program: &str| locate(Path::new(program), None, None, false);
        let expected = Installed::Bundle("/Applications/Perfect SDR.app".into());
        let program = "Perfect SDR.app/Contents/MacOS/perfect-sdr";
        assert_eq!(at(&format!("/Applications/{program}")), Ok(expected));
        assert!(
            at(&format!(
                "/private/var/folders/x/AppTranslocation/y/d/{program}"
            ))
            .is_err()
        );
        assert!(at("/Users/me/target/release/perfect-sdr").is_err());
    }

    /// Gives this file to everyone who asks.
    #[cfg(target_os = "linux")]
    fn server(file: Vec<u8>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    file.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(&file).unwrap();
            }
        });
        address
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn replaces_the_old_version_and_leaves_nothing_behind() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("perfect-sdr-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |path: &Path, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let place = root.join("home/bin/perfect-sdr");
        let what = Installed::Program(place.clone());
        write(&place, "old");

        let mut release = Release {
            version: "9.0.0".into(),
            assets: Vec::new(),
        };
        let name = release.name();
        let new = "#!/bin/sh\necho perfect-sdr 9.0.0\n";
        write(&root.join(&name).join("bin/perfect-sdr"), new);
        let archive = root.join("archive");
        run(Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&root)
            .arg(&name))
        .unwrap();
        let file = std::fs::read(&archive).unwrap();
        let sum = ring::digest::digest(&ring::digest::SHA256, &file);
        let good = Asset {
            name: format!("{name}.tar.gz"),
            size: file.len() as u64,
            address: server(file),
            sum: sum.as_ref().iter().map(|b| format!("{b:02x}")).collect(),
        };
        let try_it = |release: &Release| {
            let result = install(release, &what, &AtomicU64::new(0));
            let files = std::fs::read_dir(place.parent().unwrap()).unwrap().count();
            assert_eq!(files, 1, "something was left behind");
            (result, std::fs::read_to_string(&place).unwrap())
        };

        // Another file than GitHub said.
        release.assets = vec![Asset {
            sum: "00".repeat(32),
            ..good.clone()
        }];
        let (result, there) = try_it(&release);
        assert_eq!(result, Err("the download is damaged".into()));
        assert_eq!(there, "old");

        // A program that is not the version it should be.
        let wrong = Release {
            version: "9.0.1".into(),
            assets: Vec::new(),
        };
        let unpacked = root.join(&name).join("bin/perfect-sdr");
        assert!(try_out(&what, &unpacked, &wrong.version).is_err());
        assert!(try_it(&wrong).0.is_err());

        release.assets = vec![good];
        assert_eq!(try_it(&release), (Ok(()), new.into()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_old_version_comes_back_if_the_new_one_cannot_take_its_place() {
        let root = std::env::temp_dir().join(format!("perfect-sdr-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join(WORK);
        std::fs::create_dir_all(&work).unwrap();
        let place = root.join("app");
        std::fs::write(&place, "old").unwrap();
        assert!(swap(&place, &work.join("missing"), &work).is_err());
        assert_eq!(std::fs::read_to_string(&place).unwrap(), "old");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
