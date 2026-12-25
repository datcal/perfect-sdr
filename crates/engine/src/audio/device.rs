// SPDX-License-Identifier: MPL-2.0

//! Which speakers and microphones there are, and the connection to the chosen speaker.
//!
//! On Linux the names come from PulseAudio or PipeWire, which know them as the person does. The system default is still
//! opened through ALSA, because that one moves along when another default is chosen on the desktop.

use std::sync::atomic::{AtomicBool, Ordering};

use cpal::traits::{DeviceTrait, HostTrait};

static NO_DEVICES: AtomicBool = AtomicBool::new(false);

/// From now on the program behaves as on a computer without speakers and microphones. For tests, which should neither
/// be heard nor listen.
pub fn use_no_devices() {
    NO_DEVICES.store(true, Ordering::Relaxed);
}

fn no_devices() -> bool {
    NO_DEVICES.load(Ordering::Relaxed)
}

/// A speaker, headphones or a microphone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Stays the same after a restart.
    pub id: String,
    /// As the system calls it.
    pub name: String,
}

pub(super) struct Host {
    /// Knows the default.
    usual: cpal::Host,
    /// Knows the names, if it is another one.
    #[cfg(target_os = "linux")]
    named: Option<cpal::Host>,
}

impl Host {
    pub fn new() -> Self {
        #[cfg(target_os = "linux")]
        {
            // Not fatal: without it only the names of ALSA are there.
            if let Some(home) = std::env::home_dir() {
                let _ = make_cookie(&home);
            }
            Self {
                usual: cpal::host_from_id(cpal::HostId::Alsa)
                    .unwrap_or_else(|_| cpal::default_host()),
                named: cpal::host_from_id(cpal::HostId::PulseAudio).ok(),
            }
        }
        #[cfg(not(target_os = "linux"))]
        Self {
            usual: cpal::default_host(),
        }
    }

    fn named(&self) -> &cpal::Host {
        #[cfg(target_os = "linux")]
        if let Some(named) = &self.named {
            return named;
        }
        &self.usual
    }

    pub fn default_speaker(&self) -> Option<cpal::Device> {
        if no_devices() {
            return None;
        }
        self.usual.default_output_device()
    }

    pub fn default_microphone(&self) -> Option<cpal::Device> {
        if no_devices() {
            return None;
        }
        self.usual.default_input_device()
    }

    /// The speakers and the microphones; `None` if the system does not answer.
    pub fn list(&self) -> Option<(Vec<Device>, Vec<Device>)> {
        let (mut speakers, mut microphones) = (Vec::new(), Vec::new());
        if no_devices() {
            return Some((speakers, microphones));
        }
        for device in self.named().devices().ok()? {
            let (Ok(id), Ok(about)) = (device.id(), device.description()) else {
                continue;
            };
            let entry = Device {
                id: id.to_string(),
                name: about.name().to_string(),
            };
            if !is_real(&entry.id) {
                continue;
            }
            if about.supports_output() {
                speakers.push(entry.clone());
            }
            if about.supports_input() {
                microphones.push(entry);
            }
        }
        number_doubles(&mut speakers);
        number_doubles(&mut microphones);
        Some((speakers, microphones))
    }

    pub fn find(&self, id: &str) -> Option<cpal::Device> {
        if no_devices() {
            return None;
        }
        let is_it = |d: &cpal::Device| d.id().is_ok_and(|i| i.to_string() == id);
        self.named().devices().ok()?.find(is_it)
    }
}

/// PulseAudio and PipeWire turn away a program that shows no cookie, even where any would do. Their own library makes the
/// file if there is none, as in a fresh home or a Flatpak, and so does this. One that is there stays as it is.
#[cfg(target_os = "linux")]
fn make_cookie(home: &std::path::Path) -> std::io::Result<()> {
    use std::io::{Read, Write};
    use std::os::unix::fs::OpenOptionsExt;

    let (folder, old) = (home.join(".config/pulse"), home.join(".pulse-cookie"));
    if std::env::var_os("PULSE_COOKIE").is_some() || old.exists() {
        return Ok(());
    }
    let mut cookie = [0; 256];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut cookie)?;
    std::fs::create_dir_all(&folder)?;
    let mut new = std::fs::OpenOptions::new();
    new.write(true).create_new(true).mode(0o600);
    new.open(folder.join("cookie"))?.write_all(&cookie)
}

/// Leaves out what PulseAudio offers to record the sound of a speaker, and the many other names ALSA has for each card.
fn is_real(id: &str) -> bool {
    match id.split_once(':') {
        Some(("pulseaudio", name)) => !name.ends_with(".monitor"),
        Some(("alsa", name)) => name.starts_with("sysdefault:"),
        _ => true,
    }
}

/// Two of the same model would look the same in a list.
fn number_doubles(devices: &mut [Device]) {
    let names: Vec<String> = devices.iter().map(|d| d.name.clone()).collect();
    for (i, device) in devices.iter_mut().enumerate() {
        let before = names[..i].iter().filter(|n| **n == names[i]).count();
        if before > 0 {
            device.name += &format!(" ({})", before + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn makes_a_cookie_only_if_there_is_none() {
        let home = std::env::temp_dir().join(format!("perfect-sdr-cookie-{}", std::process::id()));
        let file = home.join(".config/pulse/cookie");
        make_cookie(&home).unwrap();
        let first = std::fs::read(&file).unwrap();
        assert_eq!(first.len(), 256);
        assert!(make_cookie(&home).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), first);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn lists_only_what_a_person_would_choose() {
        assert!(is_real("pulseaudio:alsa_output.usb-headset"));
        assert!(!is_real("pulseaudio:alsa_output.usb-headset.monitor"));
        assert!(is_real("alsa:sysdefault:CARD=PCH"));
        assert!(!is_real("alsa:surround51:CARD=PCH,DEV=0"));
        assert!(is_real("coreaudio:BuiltInSpeakerDevice"));

        let device = |id: &str| Device {
            id: id.into(),
            name: "Headset".into(),
        };
        let mut two = [device("a"), device("b")];
        number_doubles(&mut two);
        assert_eq!((&*two[0].name, &*two[1].name), ("Headset", "Headset (2)"));
    }
}
