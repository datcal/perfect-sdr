// SPDX-License-Identifier: MPL-2.0

//! Brings the records of several devices together.
//!
//! Every device only adds lines to its own `DEVICE.jsonl` (see `docs/storage.md`), and the order of the lines does not
//! matter. So a [`Remote`] only has to keep files, and [`Copier::round`] makes sure that every line that exists on one
//! side is on the other side too. A line is never taken away.

mod folder;
mod google;
mod kio;
mod webdav;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use perfect_sdr_logbook::{settle, write_safely};

pub use folder::Folder;
pub use google::{Addresses, Client, Drive, SignIn};
pub use webdav::{WebDav, is_private};

/// Largest answer that is read; a million contacts are less.
const LARGEST: u64 = 500 << 20;

/// A place that keeps files for all devices. Names look like `logbook/DEVICE.jsonl`.
pub trait Remote: Send {
    /// Every file in these folders, with a mark that changes when the file does.
    fn list(&mut self, folders: &[&str]) -> Result<BTreeMap<String, String>, String>;
    fn read(&mut self, name: &str) -> Result<Vec<u8>, String>;
    fn write(&mut self, name: &str, content: &[u8]) -> Result<(), String>;
    /// Whether a file that is not in the list is not there for certain.
    fn lists_all(&self) -> bool {
        true
    }
    /// What is wrong although files can be copied.
    fn problem(&self) -> Option<String> {
        None
    }
}

/// Whether this is a file of a device. Names come from outside, so nothing else may become a path here.
/// It also leaves out the copies that some services make of a file, such as `X (conflicted copy).jsonl`.
fn is_device_file(name: &str) -> bool {
    name.strip_suffix(".jsonl").is_some_and(|device| {
        !device.is_empty()
            && device
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

/// How many files a round has copied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    pub received: usize,
    pub sent: usize,
}

type Look = (u64, Option<SystemTime>);

/// The files of the device in these folders, with their looks.
pub fn looks(root: &Path, folders: &[&str]) -> Result<BTreeMap<String, Look>, String> {
    let mut files = BTreeMap::new();
    for folder in folders {
        let path = root.join(folder);
        let entries = match std::fs::read_dir(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            entries => entries.map_err(|e| format!("{}: {e}", path.display()))?,
        };
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", path.display()))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // Not `DirEntry::metadata`, because a file may be a link.
            if is_device_file(&name)
                && let Ok(data) = std::fs::metadata(entry.path())
                && data.is_file()
            {
                files.insert(
                    format!("{folder}/{name}"),
                    (data.len(), data.modified().ok()),
                );
            }
        }
    }
    Ok(files)
}

/// The complete lines. The rest is still being written or copied, and comes in a later round.
fn lines(content: &[u8]) -> impl Iterator<Item = &[u8]> {
    content
        .split_inclusive(|b| *b == b'\n')
        .filter_map(|line| line.strip_suffix(b"\n"))
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter(|line| !line.is_empty())
}

/// The lines of `new` that `old` does not have.
fn missing(old: &[u8], new: &[u8]) -> Vec<u8> {
    let mut known: HashSet<&[u8]> = lines(old).collect();
    let mut more = Vec::new();
    for line in lines(new).filter(|line| known.insert(line)) {
        more.extend_from_slice(line);
        more.push(b'\n');
    }
    more
}

/// Copies between the folder of this device and a [`Remote`].
pub struct Copier {
    root: PathBuf,
    device: String,
    /// How both sides of a file looked when they last had the same lines.
    same: HashMap<String, (String, Look)>,
}

impl Copier {
    pub fn new(root: PathBuf, device: &str) -> Self {
        Self {
            root,
            device: device.into(),
            same: HashMap::new(),
        }
    }

    /// Copies what is missing on either side in these folders. A file that cannot be copied does not stop the others, and
    /// the first problem is told in the end.
    pub fn round(&mut self, remote: &mut dyn Remote, folders: &[&str]) -> Result<Copied, String> {
        let mut copied = Copied::default();
        let mut problem = None;
        let there = remote.list(folders)?;
        let here = looks(&self.root, folders)?;
        let names: BTreeSet<&String> = there.keys().chain(here.keys()).collect();
        for name in names {
            let Some((folder, file)) = name.split_once('/') else {
                continue;
            };
            if !folders.contains(&folder) || !is_device_file(file) {
                continue;
            }
            let sides = (there.get(name), here.get(name));
            if let Err(e) = self.copy(remote, name, (folder, file), sides, &mut copied) {
                problem.get_or_insert(e);
            }
        }
        match problem {
            Some(e) => Err(e),
            None => Ok(copied),
        }
    }

    fn copy(
        &mut self,
        remote: &mut dyn Remote,
        name: &str,
        (folder, file): (&str, &str),
        (mark, look): (Option<&String>, Option<&Look>),
        copied: &mut Copied,
    ) -> Result<(), String> {
        let own = file.strip_suffix(".jsonl") == Some(&self.device);
        if let (Some(mark), Some(look)) = (mark, look)
            && self
                .same
                .get(name)
                .is_some_and(|s| s.0 == *mark && s.1 == *look)
        {
            return Ok(());
        }
        let path = self.root.join(folder).join(file);
        let ours = match look {
            Some(_) => std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?,
            None => Vec::new(),
        };
        let theirs = match mark {
            Some(_) => remote.read(name)?,
            None => Vec::new(),
        };
        let new = missing(&ours, &theirs);
        if !new.is_empty() {
            let done = if own {
                // The app adds lines to this file at the same time, so it must not be replaced.
                append(&path, &ours, &new)
            } else {
                write_safely(&path, &joined(&ours, &new))
            };
            done.map_err(|e| format!("{}: {e}", path.display()))?;
            copied.received += 1;
        }
        // Only its own device changes a file. Another one helps out if the file is not there at all, for example
        // because the person has just moved to another service.
        let wanted = if own {
            !missing(&theirs, &ours).is_empty()
        } else {
            mark.is_none() && remote.lists_all() && lines(&ours).next().is_some()
        };
        if wanted {
            let mut whole = missing(&[], &ours);
            whole.extend(new);
            remote.write(name, &whole)?;
            // The next round reads it back, so nothing counts as sent that did not arrive.
            self.same.remove(name);
            copied.sent += 1;
        } else if new.is_empty()
            && let (Some(mark), Some(look)) = (mark, look)
        {
            self.same.insert(name.into(), (mark.clone(), *look));
        }
        Ok(())
    }
}

/// The new lines after the old ones. A line that broke off must not spoil the first new one.
fn joined(old: &[u8], new: &[u8]) -> Vec<u8> {
    let mut whole = old.to_vec();
    if whole.last().is_some_and(|b| *b != b'\n') {
        whole.push(b'\n');
    }
    whole.extend_from_slice(new);
    whole
}

fn append(path: &Path, old: &[u8], new: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let text = &joined(old, new)[old.len()..];
    file.write_all(text)?;
    settle(&file)
}

/// The text of an answer, or what went wrong in words.
fn answer(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, Vec<u8>), String> {
    let mut answer = result.map_err(|e| e.to_string())?;
    let status = answer.status().as_u16();
    let body = answer
        .body_mut()
        .with_config()
        .limit(LARGEST)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    Ok((status, body))
}

/// A text as part of an address.
fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod test;
