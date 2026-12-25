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
    /// Every name that was ever in the list. It can be read half written or not at all, and must not become shorter then.
    told: BTreeSet<String>,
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
            told: BTreeSet::new(),
            blind: false,
            #[cfg(test)]
            lists_nothing: false,
        }
    }

    /// The names in the list. They come from outside, and a network drive can show a file half written.
    fn listed_names(&self) -> BTreeSet<String> {
        let text = read_whole(&self.folder.join(NAMES)).unwrap_or_default();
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
            let _ = write_safely(&self.folder.join(NAMES), (all.join("\n") + "\n").as_bytes());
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
            let path = self.folder.join(&name);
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
        read_whole(&path).map_err(|e| format!("{}: {e}", path.display()))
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

/// Reads a file to its end. If another device made a file on a network drive longer, iPadOS knows the new length and yet
/// ends at the old one, until the length is set. Then the new part is zeros for ever, until the old pages are dropped.
fn read_whole(path: &Path) -> std::io::Result<Vec<u8>> {
    #[cfg(target_os = "ios")]
    return until_whole(
        || {
            use std::io::Read;
            let mut file = std::fs::File::open(path)?;
            rustix::fs::fcntl_nocache(&file, true)?;
            let mut content = Vec::new();
            file.read_to_end(&mut content)?;
            Ok((content, std::fs::metadata(path)?.len()))
        },
        |length| renew(path, length),
    );
    #[cfg(not(target_os = "ios"))]
    std::fs::read(path)
}

/// Sets the length that the file has, and makes the system read it from the drive again. Should the file grow right now,
/// its device sends the lost lines again.
#[cfg(target_os = "ios")]
fn renew(path: &Path, length: u64) -> std::io::Result<()> {
    use rustix::mm;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    file.set_len(length)?;
    let length = (length as usize).max(1);
    // SAFETY: the system chooses a free place, nobody reads from it, and it is given back below.
    unsafe {
        let place = mm::mmap(
            std::ptr::null_mut(),
            length,
            mm::ProtFlags::READ,
            mm::MapFlags::SHARED,
            &file,
            0,
        )?;
        let dropped = mm::msync(place, length, mm::MsyncFlags::INVALIDATE);
        mm::munmap(place, length)?;
        Ok(dropped?)
    }
}

/// Reads until everything is there. `read` returns the content and the length that the file should have.
#[cfg(any(test, target_os = "ios"))]
pub(crate) fn until_whole(
    mut read: impl FnMut() -> std::io::Result<(Vec<u8>, u64)>,
    mut renew: impl FnMut(u64) -> std::io::Result<()>,
) -> std::io::Result<Vec<u8>> {
    for turn in 0..8 {
        let (content, length) = read()?;
        // What has not arrived yet reads as zeros, which these files never contain.
        if content.len() as u64 >= length && !content.contains(&0) {
            return Ok(content);
        }
        if turn > 0 {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        renew(length)?;
    }
    Err(std::io::Error::other("only a part of the file can be read"))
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
