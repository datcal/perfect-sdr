// SPDX-License-Identifier: MPL-2.0

//! Puts the icon into the program file on Windows. Number 1 is the one GPUI gives its windows.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/windows");
    #[cfg(windows)]
    embed_resource::compile("assets/icon/windows/perfect-sdr.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("cannot add the icon");
}
