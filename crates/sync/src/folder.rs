// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use perfect_sdr_logbook::write_safely;

use crate::{Remote, looks};

/// A folder that another program copies to the other devices: iCloud Drive, Google Drive, Dropbox, OneDrive, Syncthing,
/// or one on a server that is mounted.
pub struct Folder {
    outside: PathBuf,
    folder: PathBuf,
}

impl Folder {
    /// Uses the folder `Perfect SDR` in this one.
    pub fn new(outside: &Path) -> Self {
        Self {
            outside: outside.into(),
            folder: outside.join("Perfect SDR"),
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
        Ok(looks(&self.folder, folders)?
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
        write_safely(&path, content).map_err(|e| format!("{}: {e}", path.display()))
    }
}
