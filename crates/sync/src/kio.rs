// SPDX-License-Identifier: MPL-2.0
//! Network folders of KDE. The file manager shows them to other programs below a folder with a new random name after
//! every sign-in, and only after someone has asked for them.

use std::path::{Path, PathBuf};

/// The address behind a path such as `/run/user/1000/kio-fuse-AbCdEf/smb/nas/share/folder`.
#[cfg(any(target_os = "linux", test))]
fn address(path: &Path) -> Option<String> {
    let mut parts = path.to_str()?.strip_prefix("/run/user/")?.split('/');
    let _user = parts.next()?;
    parts.next()?.strip_prefix("kio-fuse-")?;
    let (kind, host) = (parts.next()?, parts.next()?);
    let mut address = format!("{kind}://{host}");
    for part in parts.filter(|p| !p.is_empty()) {
        address.push('/');
        address.push_str(&crate::escape(part));
    }
    Some(address)
}

/// Asks KDE for a folder that is no longer there. Returns where it is now.
#[cfg(target_os = "linux")]
pub fn reopen(path: &Path) -> Option<Result<PathBuf, String>> {
    let ask = |address: &str| -> zbus::Result<String> {
        let bus = zbus::blocking::connection::Builder::session()?
            // KDE may ask the person for the password.
            .method_timeout(std::time::Duration::from_secs(60))
            .build()?;
        let answer = bus.call_method(
            Some("org.kde.KIOFuse"),
            "/org/kde/KIOFuse",
            Some("org.kde.KIOFuse.VFS"),
            "mountUrl",
            &(address,),
        )?;
        answer.body().deserialize()
    };
    let address = address(path)?;
    let folder = ask(&address).map(PathBuf::from);
    Some(folder.map_err(|e| format!("KDE cannot open {address}: {e}")))
}

#[cfg(not(target_os = "linux"))]
pub fn reopen(_: &Path) -> Option<Result<PathBuf, String>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_address_behind_a_path() {
        let address = |path: &str| address(Path::new(path));
        assert_eq!(
            address("/run/user/1000/kio-fuse-AbCdEf/smb/nas/my files/sdr/").as_deref(),
            Some("smb://nas/my%20files/sdr")
        );
        assert_eq!(
            address("/run/user/1000/kio-fuse-AbCdEf/sftp/me@nas:22/a").as_deref(),
            Some("sftp://me@nas:22/a")
        );
        assert_eq!(address("/run/user/1000/kio-fuse-AbCdEf/smb"), None);
        assert_eq!(address("/run/user/1000/gvfs/smb-share:server=nas"), None);
        assert_eq!(address("/home/me/Dropbox"), None);
    }
}
