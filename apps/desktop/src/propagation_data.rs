// SPDX-License-Identifier: MPL-2.0

//! Loads what is known about shortwave conditions and keeps it for the time without internet.
//!
//! Sun and magnetic field come from NOAA's Space Weather Prediction Center (public domain). Who heard whom comes from
//! <https://wspr.live>, which is free for projects that are free themselves. Both are asked rarely and for no more than
//! is shown. The questions are the same for everybody, so they do not tell where the user is.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::UNIX_EPOCH;

use perfect_sdr_propagation::reports::{self, History, Reports};
use perfect_sdr_propagation::space;

use crate::{config, orbit_data};

const NOAA: &str = "https://services.swpc.noaa.gov";
const WSPR: &str = "https://db1.wspr.live";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum File {
    Kp,
    Scales,
    Sun,
    Reports,
    History,
}

impl File {
    pub const ALL: [File; 5] = [
        File::Kp,
        File::Scales,
        File::Sun,
        File::Reports,
        File::History,
    ];

    fn name(self) -> &'static str {
        match self {
            File::Kp => "kp.json",
            File::Scales => "scales.json",
            File::Sun => "sun.txt",
            File::Reports => "reports.tsv",
            File::History => "history.tsv",
        }
    }

    /// Age in seconds at which it is worth loading again.
    pub fn lasts(self) -> f64 {
        match self {
            File::Kp | File::Scales | File::Reports => 1800.0,
            File::Sun => 6.0 * 3600.0,
            File::History => 3.0 * 3600.0,
        }
    }

    fn address(self, noaa: &str, wspr: &str) -> String {
        match self {
            File::Kp => format!("{noaa}/products/noaa-planetary-k-index-forecast.json"),
            File::Scales => format!("{noaa}/products/noaa-scales.json"),
            File::Sun => format!("{noaa}/text/daily-solar-indices.txt"),
            File::Reports => format!("{wspr}/?query={}", escape(&reports::question())),
            File::History => format!("{wspr}/?query={}", escape(&reports::history_question())),
        }
    }

    /// Whether this is what was asked for, and not a page that says sorry.
    fn makes_sense(self, text: &str) -> bool {
        match self {
            File::Kp => !space::read_kp(text).is_empty(),
            File::Scales => space::read_scales(text).is_some(),
            File::Sun => !space::read_sun(text).is_empty(),
            File::Reports => !Reports::read(text).is_empty(),
            File::History => !History::read(text).is_empty(),
        }
    }
}

/// A text as part of an address.
fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn folder() -> Option<PathBuf> {
    Some(config::folder()?.join("propagation"))
}

/// What was loaded last, and when that was in seconds since 1970.
pub fn kept(file: File) -> Option<(String, f64)> {
    read(&folder()?, file)
}

fn read(folder: &Path, file: File) -> Option<(String, f64)> {
    let path = folder.join(file.name());
    let text = std::fs::read_to_string(&path).ok()?;
    let changed = path.metadata().ok()?.modified().ok()?;
    Some((text, changed.duration_since(UNIX_EPOCH).ok()?.as_secs_f64()))
}

/// Files being loaded in a thread of their own.
pub struct Download(Receiver<Result<(), String>>);

impl Download {
    pub fn start(files: Vec<File>) -> Self {
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let done = folder()
                .ok_or_else(|| "there is no home folder".to_string())
                .and_then(|folder| load(NOAA, WSPR, &folder, &files));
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

/// Loads one file after the other. If one of the two sources fails, it is left alone and the other still asked.
fn load(noaa: &str, wspr: &str, folder: &Path, files: &[File]) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let agent = orbit_data::agent();
    let mut problems: Vec<(bool, String)> = Vec::new();
    for file in files {
        let from_wspr = matches!(file, File::Reports | File::History);
        if problems.iter().any(|p| p.0 == from_wspr) {
            continue;
        }
        let answer = agent
            .get(file.address(noaa, wspr))
            .call()
            .and_then(|mut answer| answer.body_mut().read_to_string());
        let result = match answer {
            Ok(text) if file.makes_sense(&text) => orbit_data::keep(folder, file.name(), &text),
            Ok(_) => Err("the answer makes no sense".into()),
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = result {
            let source = if from_wspr { "wspr.live" } else { "NOAA" };
            problems.push((from_wspr, format!("{source}: {e}")));
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    let texts: Vec<String> = problems.into_iter().map(|p| p.1).collect();
    Err(texts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Gives these answers, one per connection, and returns what was asked for.
    fn server(
        answers: Vec<(&'static str, &'static str)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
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
    fn keeps_what_makes_sense_and_leaves_a_broken_source_alone() {
        let folder =
            std::env::temp_dir().join(format!("perfect-sdr-propagation-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (noaa, noaa_asked) = server(vec![("200 OK", "<html>Down for maintenance</html>")]);
        let (wspr, wspr_asked) = server(vec![
            ("200 OK", "14\tJO\tFN\t40\t6600\t51.0\t9.0\t41.0\t-74.0\n"),
            ("500 Internal Server Error", ""),
        ]);
        let error = load(&noaa, &wspr, &folder, &File::ALL).unwrap_err();
        assert!(
            error.contains("NOAA: the answer makes no sense") && error.contains("wspr.live: "),
            "{error}"
        );
        // The other two files of NOAA were not asked for.
        let asked = noaa_asked.join().unwrap();
        assert_eq!(
            asked,
            ["GET /products/noaa-planetary-k-index-forecast.json HTTP/1.1"]
        );
        let asked = wspr_asked.join().unwrap();
        assert!(asked[0].starts_with("GET /?query=SELECT%20band%2C%20substring%28tx_loc"));
        assert!(read(&folder, File::Reports).is_some());
        assert!(read(&folder, File::Kp).is_none() && read(&folder, File::History).is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
