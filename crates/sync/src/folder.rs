// SPDX-License-Identifier: MPL-2.0

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use perfect_sdr_logbook::write_safely;

use crate::{Remote, is_device_file, looks};

/// The names of all files, one in a line. An iPad shows the folders of some network drives as empty, and yet opens every
/// file there whose name it knows.
const NAMES: &str = "files.txt";

/// A folder that another program copies to the other devices: iCloud Drive, Google Drive, Dropbox, OneDrive, Syncthing,
/// or one on a server that is mounted.
pub struct Folder {
    outside: PathBuf,
    folder: PathBuf,
    /// The files that are there for certain, also if the system does not list them.
    known: BTreeSet<String>,
    /// Whether the system did not list a file that is there.
    pub(crate) blind: bool,
    #[cfg(test)]
    pub(crate) lists_nothing: bool,
}

impl Folder {
    /// Uses the folder `Perfect SDR` in this one.
    pub fn new(outside: &Path) -> Self {
        Self {
            outside: outside.into(),
            folder: outside.join("Perfect SDR"),
            known: BTreeSet::new(),
            blind: false,
            #[cfg(test)]
            lists_nothing: false,
        }
    }

    /// The names in the list. They come from outside, and a network drive can show a file half written.
    fn listed_names(&self) -> BTreeSet<String> {
        let text = std::fs::read(self.folder.join(NAMES)).unwrap_or_default();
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
    fn tell_names(&self) {
        let before = self.listed_names();
        if !self.known.is_subset(&before) {
            let all: Vec<&str> = before.union(&self.known).map(String::as_str).collect();
            // Without this file everything works as well, except on the devices that need it.
            let _ = write_safely(&self.folder.join(NAMES), (all.join("\n") + "\n").as_bytes());
        }
    }
}

impl Remote for Folder {
    fn list(&mut self, folders: &[&str]) -> Result<BTreeMap<String, String>, String> {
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
        #[cfg(test)]
        if self.lists_nothing {
            files.clear();
        }
        self.known.extend(files.keys().cloned());
        self.blind = false;
        for name in self.listed_names().union(&self.known) {
            let wanted = name.split_once('/').is_some_and(|n| folders.contains(&n.0));
            if !wanted || files.contains_key(name) {
                continue;
            }
            let path = self.folder.join(name);
            match std::fs::metadata(&path) {
                Ok(data) => {
                    self.blind = true;
                    files.insert(name.clone(), (data.len(), data.modified().ok()));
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
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn write(&mut self, name: &str, content: &[u8]) -> Result<(), String> {
        let path = self.folder.join(name);
        // A file that was not listed may have more in it than this device knows. The next round reads it first.
        if self.known.contains(name) || !path.exists() {
            write_safely(&path, content).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        self.known.insert(name.into());
        self.tell_names();
        Ok(())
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
