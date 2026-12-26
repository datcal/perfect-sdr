// SPDX-License-Identifier: MPL-2.0

//! Loads the orbital elements of satellites and keeps them for the time without internet.
//!
//! They come from CelesTrak, whose rules (https://celestrak.org/usage-policy.php) this follows: only what is needed, as
//! CSV, not again within two hours, and no more requests after an error. Nothing about the user is sent.
//!
//! CelesTrak does not answer every connection. Then they come from the database of SatNOGS (https://db.satnogs.org), as TLE.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use perfect_sdr_orbit::Orbit;
use ureq::tls::{RootCerts, TlsConfig};

use crate::config;

/// CelesTrak answers like this for two hours after too many downloads. Each further question makes it longer.
pub const REFUSED: &str =
    "CelesTrak refuses downloads for two hours, because there were too many from this connection";
const SOURCE: &str = "https://celestrak.org/NORAD/elements/gp.php";
const SECOND: &str = "https://db.satnogs.org/api/tle/";
/// How long CelesTrak is left alone after an error.
const PAUSE: Duration = Duration::from_secs(2 * 60 * 60);
/// When CelesTrak failed last.
static FAILED: Mutex<Option<Instant>> = Mutex::new(None);

pub fn folder() -> Option<PathBuf> {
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

/// Finds a satellite in a table of CelesTrak or in the three lines of a TLE.
fn pick(text: &str, number: u64) -> Option<Orbit> {
    let lines: Vec<&str> = text.lines().collect();
    let tle = match lines[..] {
        [name, first, second] if first.starts_with("1 ") => Orbit::from_tle(name, first, second),
        _ => None,
    };
    tle.into_iter()
        .chain(Orbit::from_csv(text))
        .find(|o| o.number == number)
}

/// The lines of a TLE in an answer of SatNOGS, which is empty for a satellite it does not know.
fn lines(answer: &str) -> Option<String> {
    let all: serde_json::Value = serde_json::from_str(answer).ok()?;
    let line = |name: &str| all.get(0)?.get(name)?.as_str();
    let name = line("tle0")?;
    let name = name.strip_prefix("0 ").unwrap_or(name);
    Some(format!("{name}\n{}\n{}", line("tle1")?, line("tle2")?))
}

/// Orbits being loaded in a thread of their own.
pub struct Download(Receiver<Result<(), String>>);

impl Download {
    pub fn start(numbers: Vec<u64>) -> Self {
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let done = folder()
                .ok_or_else(|| "there is no home folder".to_string())
                .and_then(|folder| load([SOURCE, SECOND], &folder, &numbers, &FAILED));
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

#[cfg(not(target_os = "android"))]
fn root_certs() -> RootCerts {
    RootCerts::PlatformVerifier
}

/// Whom Android trusts. Its own check needs a part in Java.
#[cfg(target_os = "android")]
fn root_certs() -> RootCerts {
    use ureq::tls::Certificate;

    static TRUSTED: std::sync::LazyLock<Vec<Certificate<'static>>> =
        std::sync::LazyLock::new(|| {
            // Since Android 14 they are renewed with the first one.
            let folders = [
                "/apex/com.android.conscrypt/cacerts",
                "/system/etc/security/cacerts",
            ];
            let folder = folders.iter().find_map(|f| std::fs::read_dir(f).ok());
            let files = folder.into_iter().flatten().flatten();
            files
                .filter_map(|file| std::fs::read(file.path()).ok())
                .filter_map(|text| Certificate::from_pem(&text).ok().map(|c| c.to_owned()))
                .collect()
        });
    RootCerts::new_with_certs(&TRUSTED)
}

/// What asks other computers for files. It says which program it is and nothing else.
pub fn agent() -> ureq::Agent {
    // Deprecated because it has no keys that withstand a quantum computer. Orbits are public, and the other choice needs
    // more tools to build.
    #[expect(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder()
        .root_certs(root_certs())
        .unversioned_rustls_crypto_provider(Arc::new(provider))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("perfect-sdr/", env!("CARGO_PKG_VERSION")))
        .proxy(proxy())
        .build()
        .into()
}

/// The one the system names, if any.
fn proxy() -> Option<ureq::Proxy> {
    // Tests reach only this computer, or each run would bother the servers of others.
    #[cfg(test)]
    return ureq::Proxy::builder(ureq::ProxyProtocol::Http)
        .host("127.0.0.1")
        .port(1)
        .no_proxy("127.0.0.1")
        .build()
        .ok();
    #[cfg(not(test))]
    ureq::Proxy::try_from_env()
}

/// Keeps a file. It is written beside its place first, so that a crash leaves the old one.
pub fn keep(folder: &Path, name: &str, text: &str) -> Result<(), String> {
    let new = folder.join(format!("{name}.new"));
    std::fs::write(&new, text)
        .and_then(|()| std::fs::rename(&new, folder.join(name)))
        .map_err(|e| e.to_string())
}

/// What a source has about a satellite; nothing if it does not know it.
fn ask(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    match agent
        .get(url)
        .config()
        .timeout_connect(Some(Duration::from_secs(6)))
        .build()
        .call()
    {
        Ok(mut answer) => answer
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string()),
        // This satellite is not in the catalog any more; the others may be.
        Err(ureq::Error::StatusCode(404)) => Ok(String::new()),
        Err(ureq::Error::StatusCode(403)) => Err(REFUSED.into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Loads one satellite after the other and keeps those that arrived, also if a later one fails. After an error of the
/// first source the rest comes from the second one.
fn load(
    [first, second]: [&str; 2],
    folder: &Path,
    numbers: &[u64],
    failed: &Mutex<Option<Instant>>,
) -> Result<(), String> {
    let agent = agent();
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut missing = Vec::new();
    let mut failed = failed.lock().unwrap_or_else(|e| e.into_inner());
    let mut reason = None;
    for number in numbers {
        let mut text = None;
        if failed.is_none_or(|at| at.elapsed() > PAUSE) {
            match ask(&agent, &format!("{first}?CATNR={number}&FORMAT=csv")) {
                Ok(answer) => text = Some(answer),
                Err(e) => {
                    log::info!(target: "satellites", "CelesTrak: {e}. Asking SatNOGS");
                    *failed = Some(Instant::now());
                    reason = Some(e);
                }
            }
        }
        let text = match text {
            Some(text) => text,
            None => match ask(
                &agent,
                &format!("{second}?norad_cat_id={number}&format=json"),
            ) {
                Ok(answer) => lines(&answer).unwrap_or_default(),
                // What is wrong with the first source says more.
                Err(e) => return Err(reason.unwrap_or(format!("SatNOGS: {e}"))),
            },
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
        let nobody = "http://127.0.0.1:1/";
        let failed = Mutex::new(None);
        let result = load([&address, nobody], &folder, &[1, 2, 25544], &failed);
        assert_eq!(result, Err("there is none for catalog number 1, 2".into()));
        assert_eq!(
            asked.join().unwrap()[2],
            "GET /gp.php?CATNR=25544&FORMAT=csv HTTP/1.1"
        );
        assert_eq!(read(&folder, 25544).unwrap().0.name, "ISS (ZARYA)");

        // The second satellite is not asked for, and the kept orbit stays.
        let (address, asked) = server(vec![("403 Forbidden", "blocked")]);
        assert_eq!(
            load([&address, nobody], &folder, &[25544, 7530], &failed),
            Err(REFUSED.to_string())
        );
        assert_eq!(asked.join().unwrap().len(), 1);
        assert!(read(&folder, 25544).is_some() && read(&folder, 7530).is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_second_source_helps_when_the_first_fails() {
        const ANSWER: &str = r#"[{"tle0":"0 ISS (ZARYA)",
            "tle1":"1 25544U 98067A   26357.25255720  .00004839  00000-0  92815-4 0  9994",
            "tle2":"2 25544  51.6325  84.3206 0006709 158.3556 201.7718 15.49963127601068"}]"#;
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-second-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let failed = Mutex::new(None);
        let (first, asked_first) = server(vec![("500 Internal Server Error", "")]);
        let (second, asked) = server(vec![
            ("200 OK", ANSWER),
            ("200 OK", "[]"),
            ("200 OK", ANSWER),
        ]);
        assert_eq!(
            load([&first, &second], &folder, &[25544, 7], &failed),
            Err("there is none for catalog number 7".into())
        );
        let (orbit, _) = read(&folder, 25544).unwrap();
        assert_eq!((orbit.number, orbit.name.as_str()), (25544, "ISS (ZARYA)"));
        // The first source is left alone for a while.
        assert_eq!(load([&first, &second], &folder, &[25544], &failed), Ok(()));
        assert_eq!(asked_first.join().unwrap().len(), 1);
        assert_eq!(
            asked.join().unwrap()[0],
            "GET /gp.php?norad_cat_id=25544&format=json HTTP/1.1"
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
