// SPDX-License-Identifier: MPL-2.0

//! Loads the orbital elements of satellites and keeps them for the time without internet.
//!
//! They come from CelesTrak, whose rules (https://celestrak.org/usage-policy.php) this follows: only what is needed, as
//! CSV, not again within two hours, and no more requests after an error. Nothing about the user is sent.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, UNIX_EPOCH};

use perfect_sdr_orbit::Orbit;
use ureq::tls::{RootCerts, TlsConfig};

use crate::config;

/// CelesTrak answers like this for two hours after too many downloads. Each further question makes it longer.
pub const REFUSED: &str =
    "CelesTrak refuses downloads for two hours, because there were too many from this connection";
const SOURCE: &str = "https://celestrak.org/NORAD/elements/gp.php";

fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join("orbits"))
}

/// The orbit of a satellite that was loaded last, and when that was in seconds since 1970.
pub fn kept(number: u64) -> Option<(Orbit, f64)> {
    read(&folder()?, number)
}

fn read(folder: &Path, number: u64) -> Option<(Orbit, f64)> {
    let path = folder.join(format!("{number}.csv"));
    let orbit = pick(&std::fs::read_to_string(&path).ok()?, number)?;
    let changed = path.metadata().ok()?.modified().ok()?;
    let time = changed.duration_since(UNIX_EPOCH).ok()?;
    Some((orbit, time.as_secs_f64()))
}

fn pick(text: &str, number: u64) -> Option<Orbit> {
    Orbit::from_csv(text)
        .into_iter()
        .find(|o| o.number == number)
}

/// Orbits being loaded in a thread of their own.
pub struct Download(Receiver<Result<(), String>>);

impl Download {
    pub fn start(numbers: Vec<u64>) -> Self {
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let done = folder()
                .ok_or_else(|| "there is no home folder".to_string())
                .and_then(|folder| load(SOURCE, &folder, &numbers));
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(done);
        });
        Self(result)
    }

    /// The result, once.
    pub fn finished(&self) -> Option<Result<(), String>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the download broke off".into())),
        }
    }
}

/// What asks other computers for files. It says which program it is and nothing else.
pub fn agent() -> ureq::Agent {
    // Deprecated because it has no keys that withstand a quantum computer. Orbits are public, and the other choice needs
    // more tools to build.
    #[expect(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(provider))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("perfect-sdr/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Keeps a file. It is written beside its place first, so that a crash leaves the old one.
pub fn keep(folder: &Path, name: &str, text: &str) -> Result<(), String> {
    let new = folder.join(format!("{name}.new"));
    std::fs::write(&new, text)
        .and_then(|()| std::fs::rename(&new, folder.join(name)))
        .map_err(|e| e.to_string())
}

/// Loads one satellite after the other and keeps those that arrived, also if a later one fails.
fn load(source: &str, folder: &Path, numbers: &[u64]) -> Result<(), String> {
    let agent = agent();
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut missing = Vec::new();
    for number in numbers {
        let answer = agent
            .get(format!("{source}?CATNR={number}&FORMAT=csv"))
            .call();
        let text = match answer {
            Ok(mut answer) => answer
                .body_mut()
                .read_to_string()
                .map_err(|e| e.to_string())?,
            // This satellite is not in the catalog any more; the others may be.
            Err(ureq::Error::StatusCode(404)) => String::new(),
            Err(ureq::Error::StatusCode(403)) => return Err(REFUSED.into()),
            Err(e) => return Err(e.to_string()),
        };
        if pick(&text, *number).is_none() {
            missing.push(number.to_string());
            continue;
        }
        keep(folder, &format!("{number}.csv"), &text)?;
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "there is none for catalog number {}",
            missing.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    const TABLE: &str = "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,\
        ARG_OF_PERICENTER,MEAN_ANOMALY,EPHEMERIS_TYPE,CLASSIFICATION_TYPE,NORAD_CAT_ID,ELEMENT_SET_NO,REV_AT_EPOCH,\
        BSTAR,MEAN_MOTION_DOT,MEAN_MOTION_DDOT\r\n\
        ISS (ZARYA),1998-067A,2026-12-23T06:03:40.942080,15.49963127,.0006709,51.6325,84.3206,158.3556,201.7718,0,U,\
        25544,999,60106,.92815E-4,.4839E-4,0\r\n";

    /// Gives these answers, one per connection, and returns what was asked for.
    fn server(
        answers: Vec<(&'static str, &'static str)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/gp.php", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let answer = |(status, body): (&str, &str)| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                stream
                    .write_all(format!("{head}{body}").as_bytes())
                    .unwrap();
                let request = String::from_utf8(request).unwrap();
                request.lines().next().unwrap().to_string()
            };
            answers.into_iter().map(answer).collect()
        });
        (address, thread)
    }

    #[test]
    fn keeps_what_arrives_and_stops_after_an_error() {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-orbits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        assert!(read(&folder, 25544).is_none());

        let (address, asked) = server(vec![
            ("404 Not Found", ""),
            ("200 OK", "No GP data found"),
            ("200 OK", TABLE),
        ]);
        let result = load(&address, &folder, &[1, 2, 25544]);
        assert_eq!(result, Err("there is none for catalog number 1, 2".into()));
        assert_eq!(
            asked.join().unwrap()[2],
            "GET /gp.php?CATNR=25544&FORMAT=csv HTTP/1.1"
        );
        assert_eq!(read(&folder, 25544).unwrap().0.name, "ISS (ZARYA)");

        // The second satellite is not asked for, and the kept orbit stays.
        let (address, asked) = server(vec![("403 Forbidden", "blocked")]);
        assert_eq!(
            load(&address, &folder, &[25544, 7530]),
            Err(REFUSED.to_string())
        );
        assert_eq!(asked.join().unwrap().len(), 1);
        assert!(read(&folder, 25544).is_some() && read(&folder, 7530).is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
