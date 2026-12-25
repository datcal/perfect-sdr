// SPDX-License-Identifier: MPL-2.0

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use perfect_sdr_logbook::write_safely;

use crate::{Look, Remote, is_device_file, looks};

/// The names of all files, one in a line. An iPad shows the folders of some network drives as empty, and yet opens every
/// file there whose name it knows.
const NAMES: &str = "files.txt";
/// An iPad makes this folder if it needs it. Then every file is also here, once for each length that it had last. iPadOS
/// goes on with the old content of a file that another device changed, but it knows the length, and it reads files right
/// that it has never opened.
const COPIES: &str = "copies";
/// Copies of each file.
const KEPT: usize = 2;

/// A folder that another program copies to the other devices: iCloud Drive, Google Drive, Dropbox, OneDrive, Syncthing,
/// or one on a server that is mounted.
pub struct Folder {
    outside: PathBuf,
    folder: PathBuf,
    /// The files that are there for certain, also if the system does not list them.
    known: BTreeSet<String>,
    /// Every name that was ever in the list. It can be read half written or not at all, and must not become shorter then.
    told: BTreeSet<String>,
    /// Whether the system did not list a file that is there.
    pub(crate) blind: bool,
    /// The copies that this device has written: an iPad cannot list them to clean up.
    copied: BTreeMap<String, Vec<PathBuf>>,
    #[cfg(test)]
    pub(crate) lists_nothing: bool,
    /// What was read first, if this device goes on with the old content.
    #[cfg(test)]
    pub(crate) old: Option<std::cell::RefCell<BTreeMap<PathBuf, Vec<u8>>>>,
}

impl Folder {
    /// Uses the folder `Perfect SDR` in this one.
    pub fn new(outside: &Path) -> Self {
        Self {
            outside: outside.into(),
            folder: outside.join("Perfect SDR"),
            known: BTreeSet::new(),
            told: BTreeSet::new(),
            blind: false,
            copied: BTreeMap::new(),
            #[cfg(test)]
            lists_nothing: false,
            #[cfg(test)]
            old: None,
        }
    }

    /// The names in the list. They come from outside, and a network drive can show a file half written.
    fn listed_names(&self) -> BTreeSet<String> {
        let text = self.whole(NAMES).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let fits = |name: &&str| {
            name.split_once('/').is_some_and(|(folder, file)| {
                !folder.is_empty()
                    && folder.bytes().all(|b| b.is_ascii_lowercase())
                    && is_device_file(file)
            })
        };
        text.lines().filter(fits).map(String::from).collect()
    }

    /// Tells the other devices the names of the files. Nothing is lost if two do it at once: the next round adds the rest.
    fn tell_names(&mut self) {
        let before = self.listed_names();
        self.told.extend(before.iter().chain(&self.known).cloned());
        if !self.known.is_subset(&before) {
            let all: Vec<&str> = self.told.iter().map(String::as_str).collect();
            // Without this file everything works as well, except on the devices that need it.
            let _ = self.save(NAMES, (all.join("\n") + "\n").as_bytes());
        }
    }

    /// Whether the system can show the old content of a file that another device changed.
    fn goes_on_with_old(&self) -> bool {
        #[cfg(test)]
        if self.old.is_some() {
            return true;
        }
        cfg!(target_os = "ios")
    }

    fn open(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let content = std::fs::read(path)?;
        #[cfg(test)]
        if let Some(old) = &self.old {
            let mut old = old.borrow_mut();
            return Ok(old.entry(path.into()).or_insert(content).clone());
        }
        Ok(content)
    }

    /// Reads a file to its end. Nothing may be written to a file of another device for that, not even its length: it would
    /// cut a file that has just grown.
    fn whole(&self, name: &str) -> std::io::Result<Vec<u8>> {
        let path = reachable(self.folder.join(name));
        let content = self.open(&path)?;
        let length = std::fs::metadata(&path)?.len();
        if !self.goes_on_with_old() || is_whole(&content, length) {
            return Ok(content);
        }
        let copy = self.copy_of(name, length);
        // This asks the computers for copies. If it is refused, the message below stays.
        let _ = std::fs::create_dir_all(self.folder.join(COPIES));
        look_again(&copy);
        match self.open(&copy) {
            Ok(content) if is_whole(&content, length) => Ok(content),
            _ => Err(std::io::Error::other(
                "there is more in it than can be read here. It comes when a computer with the newest Perfect SDR syncs with this folder",
            )),
        }
    }

    fn copy_of(&self, name: &str, length: u64) -> PathBuf {
        let name = format!("{}-{length}", name.replace('/', "-"));
        self.folder.join(COPIES).join(name)
    }

    fn save(&mut self, name: &str, content: &[u8]) -> std::io::Result<()> {
        if self.folder.join(COPIES).is_dir() {
            // First the copy: whoever sees the new length finds it.
            let copy = self.copy_of(name, content.len() as u64);
            write_safely(&copy, content)?;
            let copied = self.copied.entry(name.into()).or_default();
            copied.retain(|c| *c != copy);
            copied.push(copy);
            if copied.len() > KEPT {
                let _ = std::fs::remove_file(copied.remove(0));
            }
        }
        write_safely(&self.folder.join(name), content)
    }

    /// Makes the copies that are missing, also of files from devices with an older version, and removes the old ones.
    /// What fails here is done in the next round.
    fn keep_copies(&self, files: &BTreeMap<String, Look>) {
        let Ok(entries) = std::fs::read_dir(self.folder.join(COPIES)) else {
            return;
        };
        let there: Vec<(String, Option<SystemTime>)> = entries
            .flatten()
            .map(|e| {
                let time = e.metadata().and_then(|d| d.modified()).ok();
                (e.file_name().to_string_lossy().into_owned(), time)
            })
            .collect();
        let names = std::fs::metadata(self.folder.join(NAMES)).map(|d| d.len());
        let all = files.iter().map(|(name, look)| (name.as_str(), look.0));
        for (name, length) in all.chain(names.ok().map(|length| (NAMES, length))) {
            let copy = self.copy_of(name, length);
            if !copy.exists()
                && let Ok(content) = self.open(&self.folder.join(name))
                && is_whole(&content, length)
            {
                let _ = write_safely(&copy, &content);
            }
            let start = name.replace('/', "-") + "-";
            let mut old: Vec<_> = there
                .iter()
                .filter(|(file, _)| {
                    file.strip_prefix(&start)
                        .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()))
                })
                .map(|(file, time)| (time, self.folder.join(COPIES).join(file)))
                .filter(|(_, path)| *path != copy)
                .collect();
            old.sort();
            // The one before may be read right now.
            for (_, path) in old.iter().rev().skip(KEPT - 1) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

impl Remote for Folder {
    fn list(&mut self, folders: &[&str]) -> Result<BTreeMap<String, String>, String> {
        if !self.outside.is_dir()
            && let Some(now) = crate::kio::reopen(&self.outside)
        {
            self.outside = now?;
            self.folder = self.outside.join("Perfect SDR");
        }
        // It is not made if it is missing: a disk that is not mounted must not look like an empty one.
        if !self.outside.is_dir() {
            return Err(format!(
                "The folder {} is not there",
                self.outside.display()
            ));
        }
        for folder in folders {
            let entries = std::fs::read_dir(self.folder.join(folder));
            let waiting = entries.into_iter().flatten().flatten().any(|e| {
                // What older versions of macOS leave in place of a file that is only in iCloud.
                let name = e.file_name();
                let name = name.to_string_lossy();
                name.starts_with('.') && name.ends_with(".jsonl.icloud")
            });
            if waiting {
                return Err(
                    "iCloud has not loaded all files yet. Choose Keep Downloaded for the folder Perfect SDR in Finder"
                        .into(),
                );
            }
        }
        let mark = |time: Option<std::time::SystemTime>| {
            let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            time.map_or(0, |t| t.as_nanos())
        };
        let mut files = looks(&self.folder, folders)?;
        if !self.goes_on_with_old() {
            self.keep_copies(&files);
        }
        #[cfg(test)]
        if self.lists_nothing {
            files.clear();
        }
        self.known.extend(files.keys().cloned());
        self.blind = false;
        self.told.extend(self.listed_names());
        // A device that has one file can have the others too. The versions up to 0.12.0 do not tell the names of theirs.
        let devices: BTreeSet<&str> = self
            .told
            .union(&self.known)
            .filter_map(|n| Some(n.split_once('/')?.1))
            .collect();
        let names = folders
            .iter()
            .flat_map(|folder| devices.iter().map(move |file| format!("{folder}/{file}")));
        for name in names {
            if files.contains_key(&name) {
                continue;
            }
            let path = reachable(self.folder.join(&name));
            if cfg!(target_os = "ios") && !self.known.contains(&name) {
                look_again(&path);
            }
            match std::fs::metadata(&path) {
                Ok(data) => {
                    self.blind = true;
                    files.insert(name, (data.len(), data.modified().ok()));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
        self.known = files.keys().cloned().collect();
        self.tell_names();
        Ok(files
            .into_iter()
            .map(|(name, (length, time))| (name, format!("{length} {}", mark(time))))
            .collect())
    }

    fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let path = self.folder.join(name);
        self.whole(name)
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    fn write(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        let path = self.folder.join(name);
        let there = reachable(path.clone()).exists();
        // A file that was not listed may have more in it than this device knows. The next round reads it first.
        if self.known.contains(name) || !there {
            self.save(name, content)
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        self.known.insert(name.into());
        self.tell_names();
        Ok(())
    }

    /// On a network drive an iPad misses files for a while after another device has replaced them. When it then wrote its
    /// copy of such a file, the file on the drive was deleted.
    fn lists_all(&self) -> bool {
        !self.blind && !cfg!(target_os = "ios")
    }

    fn problem(&self) -> Option<String> {
        let mut devices: Vec<&str> = self
            .known
            .iter()
            .filter_map(|n| n.split('/').nth(1))
            .collect();
        devices.sort_unstable();
        devices.dedup();
        (self.blind && devices.len() < 2).then(|| {
            "This device cannot list the files on that drive. Update Perfect SDR on your other devices and let one of them sync, then theirs are found"
                .into()
        })
    }
}

/// What has not arrived yet reads as zeros, which these files never contain.
fn is_whole(content: &[u8], length: u64) -> bool {
    content.len() as u64 >= length && !content.contains(&0)
}

/// If an iPad opens a file on a network drive in the moment in which another device replaces it, the name leads to the
/// deleted file until the app is closed.
fn reachable(path: PathBuf) -> PathBuf {
    let stuck = |path: &PathBuf| {
        std::fs::metadata(path)
            .is_err_and(|e| e.kind() == std::io::ErrorKind::StaleNetworkFileHandle)
    };
    if !cfg!(target_os = "ios") || !stuck(&path) {
        return path;
    }
    let mut others = (0..64).map(|_| respelled(&path));
    others.find(|p| !stuck(p)).unwrap_or(path)
}

/// The same file under a name that was not used for a long time. Network drives do not tell large letters from small
/// ones, but iPadOS does.
fn respelled(path: &Path) -> PathBuf {
    static NUMBER: AtomicU32 = AtomicU32::new(1);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(spelled(&name, NUMBER.fetch_add(1, Ordering::Relaxed)))
}

/// The name with other letters large: every number gives another spelling.
pub(crate) fn spelled(name: &str, number: u32) -> String {
    let mut left = number;
    let change = |c: char| {
        if !c.is_ascii_alphabetic() {
            return c;
        }
        let large = left & 1 == 1;
        left >>= 1;
        if large { c.to_ascii_uppercase() } else { c }
    };
    name.chars().map(change).collect()
}

/// iPadOS keeps in mind that a file on a network drive was not there, until something changes in the folder.
fn look_again(path: &Path) {
    let Some(folder) = path.parent() else { return };
    if std::fs::metadata(path).is_err() && folder.is_dir() {
        let mark = folder.join(format!(".look-{}", std::process::id()));
        // If this is refused, the file is found later.
        let _ = std::fs::write(&mark, b"");
        let _ = std::fs::remove_file(&mark);
    }
}
