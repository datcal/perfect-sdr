// SPDX-License-Identifier: MPL-2.0

//! Tells the app its version, and puts the icon into the program file on Windows.

use std::path::Path;
use std::process::Command;

fn main() {
    let mut version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets the version");
    // Between two releases the number stays the same, so other builds also name their commit, as in 0.6.2+84e5d7a.
    if let Some(commit) = commit() {
        version = format!("{version}+{commit}");
    }
    println!("cargo:rustc-env=PERFECT_SDR_VERSION={version}");

    // Number 1 is the icon GPUI gives its windows.
    println!("cargo:rerun-if-changed=assets/icon/windows");
    #[cfg(windows)]
    embed_resource::compile("assets/icon/windows/perfect-sdr.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("cannot add the icon");
}

/// Nothing for a release, and for sources that are not a git clone.
fn commit() -> Option<String> {
    println!("cargo:rerun-if-env-changed=PERFECT_SDR_RELEASE");
    let release = std::env::var("PERFECT_SDR_RELEASE").is_ok_and(|tag| !tag.is_empty());
    // Unpacked sources can lie in the repository of something else.
    if release || !Path::new("../../.git").exists() {
        return None;
    }
    // Gets a line with every commit and checkout.
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"])
        && Path::new(&log).exists()
    {
        println!("cargo:rerun-if-changed={log}");
    }
    git(&["rev-parse", "--short=7", "HEAD"])
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (output.status.success() && !text.is_empty()).then(|| text.to_string())
}
