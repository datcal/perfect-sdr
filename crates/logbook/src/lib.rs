// SPDX-License-Identifier: MPL-2.0

//! The logbook: contacts, how they are kept on the disk, and ADIF files.
//!
//! [`Store`] keeps any records that are made of named texts, so the memories use it too. [`Contact`] is such a record
//! with the field names of ADIF, and [`adif`] reads and writes the files that other logbooks understand.

pub mod adif;
mod contact;
mod line;
mod store;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

pub use contact::{Card, Contact, band_of};
pub use line::{Line, capital_calls, capitals, is_call};
pub use store::{Record, Store, new_id};

/// Named texts. An empty text is the same as none.
pub type Fields = BTreeMap<String, String>;

/// Waits until a file is on the disk.
///
/// On a Mac the standard library also asks the drive to empty its own cache. Servers in the network, for example a NAS
/// with SMB, do not know that request and refuse it although the file is fine. For them the usual request has to do.
pub fn settle(file: &std::fs::File) -> std::io::Result<()> {
    let done = file.sync_all();
    #[cfg(target_os = "macos")]
    if done.as_ref().is_err_and(is_unknown_request) {
        return Ok(rustix::fs::fsync(file)?);
    }
    done
}

/// Whether the place of the file does not know the request, unlike a disk that is broken or full.
#[cfg(target_os = "macos")]
fn is_unknown_request(error: &std::io::Error) -> bool {
    use rustix::io::Errno;
    let unknown = [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::INVAL, Errno::NOTTY];
    unknown
        .iter()
        .any(|e| error.raw_os_error() == Some(e.raw_os_error()))
}

/// Writes a file so that there is always a complete one: the old one until the new one is on the disk.
pub fn write_safely(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // A link, for example into a folder with settings, stays a link.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.new", std::process::id()));
    let new = path.with_file_name(name);
    let written = std::fs::File::create(&new).and_then(|mut file| {
        file.write_all(content)?;
        settle(&file)
    });
    let done = written.and_then(|()| std::fs::rename(&new, &path));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

#[cfg(test)]
pub(crate) mod test {
    use std::path::PathBuf;

    /// An empty folder that is gone after the test.
    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new() -> Self {
            Self(std::env::temp_dir().join(format!("perfect-sdr-{}", super::new_id())))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// What a share with SMB answers on a Mac.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_server_without_a_cache_to_empty_is_no_error() {
        let error = std::io::Error::from_raw_os_error;
        assert!(super::is_unknown_request(&error(45)));
        // A broken disk and a full one are.
        assert!(!super::is_unknown_request(&error(5)));
        assert!(!super::is_unknown_request(&error(28)));
    }

    #[test]
    fn replaces_a_file_and_leaves_nothing_behind() {
        let folder = Folder::new();
        let path = folder.0.join("deep/settings");
        super::write_safely(&path, b"old").unwrap();
        super::write_safely(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }
}
