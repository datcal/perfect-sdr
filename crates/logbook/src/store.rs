// SPDX-License-Identifier: MPL-2.0

//! Records in a folder, in a form that several devices can share later.
//!
//! Every device has a file of its own, `DEVICE.jsonl`, and only ever adds lines to it. A line is one version of one
//! record, or says that it was deleted. Of all versions in all files the latest one counts. This has two advantages:
//!
//! - A crash or an empty battery can only damage the line that was being written, never an older record.
//! - To bring two devices together it is enough to copy the files, with whatever service. No file is written by two
//!   devices, so there are no conflicts, and the order in which files arrive does not matter.
//!
//! `docs/storage.md` describes the lines.

use std::collections::{BTreeMap, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{Read, Result, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::{Fields, settle};

/// The latest version of a record.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Milliseconds since 1970.
    time: u64,
    device: String,
    /// `None` once it is deleted.
    fields: Option<Fields>,
}

/// What a file looked like when it was read: its length and when it was changed.
type Look = (u64, Option<SystemTime>);

pub struct Store {
    folder: PathBuf,
    device: String,
    records: HashMap<String, Record>,
    files: BTreeMap<PathBuf, Look>,
    /// Lines that could not be read. They stay in their files.
    pub damaged: usize,
}

/// A name that no other device will choose.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn look(path: &Path) -> Option<Look> {
    let data = std::fs::metadata(path).ok()?;
    data.is_file().then(|| (data.len(), data.modified().ok()))
}

/// Without empty texts and spaces around them.
fn tidy(fields: Fields) -> Fields {
    fields
        .into_iter()
        .map(|(name, text)| (name, text.trim().to_string()))
        .filter(|(_, text)| !text.is_empty())
        .collect()
}

fn read_line(line: &str) -> Option<(String, u64, Option<Fields>)> {
    let line: Value = serde_json::from_str(line).ok()?;
    let id = line.get("id")?.as_str()?.to_string();
    let time = line.get("time")?.as_u64()?;
    if line.get("deleted").and_then(Value::as_bool) == Some(true) {
        return Some((id, time, None));
    }
    let fields = line.get("fields")?.as_object()?;
    let text = |(name, value): (&String, &Value)| Some((name.clone(), value.as_str()?.to_string()));
    Some((id, time, Some(fields.iter().filter_map(text).collect())))
}

impl Store {
    /// Reads all files of the folder, which is made when the first record is written.
    pub fn open(folder: PathBuf, device: &str) -> Result<Self> {
        let mut store = Self {
            folder,
            device: device.to_string(),
            records: HashMap::new(),
            files: BTreeMap::new(),
            damaged: 0,
        };
        store.read()?;
        Ok(store)
    }

    fn own(&self) -> PathBuf {
        self.folder.join(format!("{}.jsonl", self.device))
    }

    fn looks(&self) -> Result<BTreeMap<PathBuf, Look>> {
        let entries = match std::fs::read_dir(&self.folder) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            entries => entries?,
        };
        let mut files = BTreeMap::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "jsonl")
                && let Some(look) = look(&path)
            {
                files.insert(path, look);
            }
        }
        Ok(files)
    }

    fn read(&mut self) -> Result<()> {
        let files = self.looks()?;
        let mut texts = Vec::new();
        for path in files.keys() {
            let mut bytes = Vec::new();
            File::open(path)?.read_to_end(&mut bytes)?;
            let device = path.file_stem().unwrap_or_default().to_string_lossy();
            texts.push((device.into_owned(), bytes));
        }
        // Only now, so that an error leaves everything as it was.
        self.files = files;
        self.records.clear();
        self.damaged = 0;
        for (device, bytes) in &texts {
            for line in bytes.split_inclusive(|b| *b == b'\n') {
                let whole = line.ends_with(b"\n");
                let line = String::from_utf8_lossy(line);
                if line.trim().is_empty() {
                    continue;
                }
                match read_line(&line) {
                    Some((id, time, fields)) => {
                        let device = device.clone();
                        self.take(
                            id,
                            Record {
                                time,
                                device,
                                fields,
                            },
                        );
                    }
                    // The end of a file that is still being written or copied is not damaged.
                    None => self.damaged += usize::from(whole),
                }
            }
        }
        Ok(())
    }

    /// Keeps the later version. At the same time the device decides, so that all devices choose the same one.
    fn take(&mut self, id: String, new: Record) {
        let newer = |old: &Record| (new.time, &new.device) >= (old.time, &old.device);
        if self.records.get(&id).is_none_or(newer) {
            self.records.insert(id, new);
        }
    }

    /// Reads the files again if another program has changed them, and says whether it did.
    pub fn refresh(&mut self) -> Result<bool> {
        if self.looks()? == self.files {
            return Ok(false);
        }
        self.read()?;
        Ok(true)
    }

    /// Whether nothing was ever kept here, not even something that is deleted now.
    pub fn is_new(&self) -> bool {
        self.files.is_empty()
    }

    /// Whether this record was ever there, also if it is deleted now.
    pub fn knows(&self, id: &str) -> bool {
        self.records.contains_key(id)
    }

    pub fn get(&self, id: &str) -> Option<&Fields> {
        self.records.get(id)?.fields.as_ref()
    }

    /// Every record there ever was, in no order; those without fields are deleted.
    pub fn every(&self) -> impl Iterator<Item = (&str, Option<&Fields>)> {
        self.records
            .iter()
            .map(|(id, r)| (id.as_str(), r.fields.as_ref()))
    }

    /// Everything that is not deleted, in no order.
    pub fn all(&self) -> impl Iterator<Item = (&str, &Fields)> {
        self.records
            .iter()
            .filter_map(|(id, r)| Some((id.as_str(), r.fields.as_ref()?)))
    }

    /// Keeps these records under these ids. After an error nothing has changed.
    pub fn put(&mut self, records: Vec<(String, Fields)>) -> Result<()> {
        self.write(
            records
                .into_iter()
                .map(|(id, f)| (id, Some(tidy(f))))
                .collect(),
            now(),
        )
    }

    /// Like [`Store::put`] for what comes with the app: any change by the person counts more, on whatever device.
    pub fn put_first(&mut self, records: Vec<(String, Fields)>) -> Result<()> {
        self.write(
            records
                .into_iter()
                .map(|(id, f)| (id, Some(tidy(f))))
                .collect(),
            0,
        )
    }

    pub fn delete(&mut self, ids: &[String]) -> Result<()> {
        let known = ids.iter().filter(|id| self.get(id).is_some());
        self.write(known.map(|id| (id.clone(), None)).collect(), now())
    }

    fn write(&mut self, changes: Vec<(String, Option<Fields>)>, now: u64) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut text = String::new();
        let mut records = Vec::new();
        for (id, fields) in changes {
            // The clock of the device that wrote the version before may be ahead of this one.
            let time = self.records.get(&id).map_or(now, |r| now.max(r.time + 1));
            let line = match &fields {
                Some(fields) => json!({"id": id, "time": time, "fields": fields}),
                None => json!({"id": id, "time": time, "deleted": true}),
            };
            text += &format!("{line}\n");
            let device = self.device.clone();
            records.push((
                id,
                Record {
                    time,
                    device,
                    fields,
                },
            ));
        }
        let new = !self.folder.exists();
        std::fs::create_dir_all(&self.folder)?;
        let path = self.own();
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)?;
        let length = file.metadata()?.len();
        let mut last = *b"\n";
        if length > 0 {
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
        }
        if last != *b"\n" {
            // The app was stopped while it wrote. What is left of that line must not spoil this one.
            text.insert(0, '\n');
        }
        // In one piece, so that lines of a second window of the app cannot get between.
        file.write_all(text.as_bytes())?;
        settle(&file)?;
        #[cfg(unix)]
        if new || length == 0 {
            // Otherwise the file itself could be missing after a power failure.
            for folder in self.folder.ancestors().take(2) {
                settle(&File::open(folder)?)?;
            }
        }
        #[cfg(not(unix))]
        let _ = new;
        // If something else was added in between, the next look at the files finds a difference and reads them again.
        let known = self.files.get(&path).map_or(0, |look| look.0);
        if let Some(look) =
            look(&path).filter(|l| known == length && l.0 == length + text.len() as u64)
        {
            self.files.insert(path, look);
        }
        for (id, record) in records {
            self.take(id, record);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test::Folder;

    fn fields(call: &str) -> Fields {
        Fields::from([("CALL".into(), call.into()), ("NAME".into(), " ".into())])
    }

    fn calls(store: &Store) -> Vec<String> {
        let mut all: Vec<_> = store.all().map(|(_, f)| f["CALL"].clone()).collect();
        all.sort();
        all
    }

    #[test]
    fn keeps_changes_and_deletions() {
        let folder = Folder::new();
        let mut store = Store::open(folder.0.clone(), "a").unwrap();
        assert!(store.is_new());
        store
            .put(vec![
                ("1".into(), fields("ONE")),
                ("2".into(), fields("TWO")),
            ])
            .unwrap();
        store.put(vec![("1".into(), fields("UNO"))]).unwrap();
        store.delete(&["2".into(), "3".into()]).unwrap();
        assert!(!store.refresh().unwrap());
        let again = Store::open(folder.0.clone(), "a").unwrap();
        for store in [&store, &again] {
            assert_eq!(calls(store), ["UNO"]);
            // Empty texts are not kept.
            assert_eq!(store.get("1").unwrap().len(), 1);
            assert!(!store.is_new());
        }
        assert_eq!(again.damaged, 0);
    }

    #[test]
    fn survives_a_line_that_was_cut_off() {
        let folder = Folder::new();
        let mut store = Store::open(folder.0.clone(), "a").unwrap();
        store.put(vec![("1".into(), fields("ONE"))]).unwrap();
        let path = store.own();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"{\"id\":\"2\",\"ti").unwrap();
        drop(file);
        let mut store = Store::open(folder.0.clone(), "a").unwrap();
        assert_eq!((calls(&store), store.damaged), (vec!["ONE".into()], 0));
        store.put(vec![("3".into(), fields("THREE"))]).unwrap();
        let store = Store::open(folder.0.clone(), "a").unwrap();
        assert_eq!(calls(&store), ["ONE", "THREE"]);
        assert_eq!(store.damaged, 1);
    }

    #[test]
    fn brings_devices_together() {
        let folder = Folder::new();
        let mut a = Store::open(folder.0.clone(), "a").unwrap();
        a.put(vec![
            ("1".into(), fields("ONE")),
            ("2".into(), fields("TWO")),
        ])
        .unwrap();
        let mut b = Store::open(folder.0.clone(), "b").unwrap();
        // The clock of the first device is far ahead, yet a later change wins.
        a.write(vec![("1".into(), Some(fields("AHEAD")))], now() + 1_000_000)
            .unwrap();
        assert!(b.refresh().unwrap());
        b.put(vec![("1".into(), fields("LATER"))]).unwrap();
        b.delete(&["2".into()]).unwrap();
        assert!(a.refresh().unwrap());
        assert_eq!(calls(&a), ["LATER"]);
        assert_eq!(calls(&b), ["LATER"]);
        // Two devices that start at the same time agree on what comes with the app, and a deletion wins.
        a.put_first(vec![("s".into(), fields("START"))]).unwrap();
        b.delete(&["s".into()]).unwrap();
        b.refresh().unwrap();
        assert_eq!(calls(&b), ["LATER", "START"]);
        b.delete(&["s".into()]).unwrap();
        a.refresh().unwrap();
        assert_eq!(calls(&a), ["LATER"]);
    }

    #[test]
    fn two_windows_with_one_file_lose_nothing() {
        let folder = Folder::new();
        let mut one = Store::open(folder.0.clone(), "a").unwrap();
        let mut two = Store::open(folder.0.clone(), "a").unwrap();
        one.put(vec![("1".into(), fields("ONE"))]).unwrap();
        two.put(vec![("2".into(), fields("TWO"))]).unwrap();
        assert!(one.refresh().unwrap() && two.refresh().unwrap());
        assert_eq!(calls(&one), ["ONE", "TWO"]);
        assert_eq!(calls(&two), ["ONE", "TWO"]);
    }

    #[test]
    fn says_when_it_cannot_write_and_keeps_nothing() {
        let folder = Folder::new();
        std::fs::write(&folder.0, "a file where the folder should be").unwrap();
        // Reading fails too, or the app would take the logbook for an empty one.
        assert!(Store::open(folder.0.clone(), "a").is_err());
        let mut store = Store {
            folder: folder.0.clone(),
            device: "a".into(),
            records: HashMap::new(),
            files: BTreeMap::new(),
            damaged: 0,
        };
        assert!(store.put(vec![("1".into(), fields("ONE"))]).is_err());
        assert_eq!(store.all().count(), 0);
        std::fs::remove_file(&folder.0).unwrap();
    }
}
