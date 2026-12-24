// SPDX-License-Identifier: MPL-2.0

//! Takes the place of `rtl_usb` on systems that give apps no access to USB devices, such as iPadOS.

use std::io;

use crate::Receiver;

/// A stick that is plugged in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stick {
    pub name: String,
    pub address: String,
}

pub fn list() -> Vec<Stick> {
    Vec::new()
}

/// Whether an address means a stick on USB: `usb` or `usb:SERIAL`. Settings from another computer can contain one.
pub fn is_address(address: &str) -> bool {
    let address = address.trim();
    address == "usb" || address.starts_with("usb:")
}

pub fn connect(_address: &str) -> io::Result<Receiver> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this device cannot use sticks on USB, only radios in the network",
    ))
}
