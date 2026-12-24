// SPDX-License-Identifier: MPL-2.0

//! The folders of the desktop in which the app puts files for the person.

use std::path::{Path, PathBuf};

use gpui::App;

#[derive(Clone, Copy)]
pub enum Folder {
    Documents,
    Music,
    Pictures,
}

/// The app's own folder in one of the folders of the desktop.
pub fn folder(folder: Folder) -> Result<PathBuf, String> {
    Ok(desktop(folder)?.join("Perfect SDR"))
}

/// Opens a folder in the file manager.
pub fn show(folder: &Path, cx: &App) {
    if cfg!(target_os = "ios") {
        let place = folder.to_string_lossy().replace(' ', "%20");
        cx.open_url(&format!("shareddocuments://{place}"));
    } else {
        cx.open_with_system(folder);
    }
}

/// A message without the long path of the app's folder on an iPad, which nobody can use. Says where the Files app has it.
pub fn short(message: &str) -> String {
    let own = desktop(Folder::Documents)
        .ok()
        .filter(|_| cfg!(target_os = "ios"));
    match own {
        Some(own) => message.replace(&*own.to_string_lossy(), "Files, Perfect SDR"),
        None => message.into(),
    }
}

/// A folder of the desktop, whatever it is called in the person's language.
pub fn desktop(folder: Folder) -> Result<PathBuf, String> {
    let (key, name) = match folder {
        Folder::Documents => ("XDG_DOCUMENTS_DIR", "Documents"),
        Folder::Music => ("XDG_MUSIC_DIR", "Music"),
        Folder::Pictures => ("XDG_PICTURES_DIR", "Pictures"),
    };
    let home = std::env::home_dir().ok_or("There is no home folder")?;
    if cfg!(target_os = "ios") {
        // The only place an app on an iPad may write to that the Files app shows.
        return Ok(home.join("Documents"));
    }
    let settings = std::env::var_os("XDG_CONFIG_HOME")
        .map_or_else(|| home.join(".config"), PathBuf::from)
        .join("user-dirs.dirs");
    let named = std::fs::read_to_string(settings)
        .ok()
        .and_then(|text| named(&text, key, &home));
    Ok(named.unwrap_or_else(|| home.join(name)))
}

fn named(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let value = text
        .lines()
        .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))?
        .trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(PathBuf::from(value)).filter(|p| p.is_absolute()),
    }
}

/// A callsign such as `TA0/DL0ABC` has letters that no file name may have.
pub fn clean(name: &str) -> String {
    name.chars()
        .map(|c| {
            let wrong = c.is_control() || r#"<>:"/\|?*"#.contains(c);
            if wrong { '-' } else { c }
        })
        .take(100)
        .collect()
}

/// A name in this folder that no file has yet.
pub fn free(folder: &Path, name: &str, ending: &str) -> PathBuf {
    let numbered = (2..).map(|n| folder.join(format!("{name} {n}.{ending}")));
    std::iter::once(folder.join(format!("{name}.{ending}")))
        .chain(numbered)
        .find(|p| p.symlink_metadata().is_err())
        .expect("there is always a next number")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_folders_of_the_desktop() {
        let home = Path::new(if cfg!(windows) { r"C:\home" } else { "/home" });
        let text = "# comment\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\nXDG_DOCUMENTS_DIR=\"docs\"\n";
        assert_eq!(
            named(text, "XDG_PICTURES_DIR", home),
            Some(home.join("Bilder"))
        );
        assert_eq!(named(text, "XDG_DOCUMENTS_DIR", home), None);
        assert_eq!(named(text, "XDG_MUSIC_DIR", home), None);
    }

    #[test]
    fn makes_safe_names() {
        assert_eq!(clean("TA0/DL0ABC"), "TA0-DL0ABC");
        assert_eq!(clean("../x\n"), "..-x-");
    }
}
