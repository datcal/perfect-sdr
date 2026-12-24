// SPDX-License-Identifier: MPL-2.0

//! The client for rigctld, as its manual page describes it. Other programs offer the same protocol.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::{Error, Link, Mode, RadioMode, Reading, Result, host_and_port, lost};

pub const PORT: u16 = 4532;

/// Hamlib itself waits for a slow radio and tries several times.
const TIMEOUT: Duration = Duration::from_secs(6);

pub struct Rigctld {
    stream: BufReader<TcpStream>,
    /// The server was started with `--vfo` and wants to know which one is meant.
    vfo: &'static str,
    /// Whether the radio has a signal meter that Hamlib can read.
    meter: bool,
}

/// With which mode a receiver hears the same as a radio in this mode of Hamlib.
fn like(name: &str) -> Option<Mode> {
    Some(match name {
        "LSB" | "PKTLSB" | "ECSSLSB" => Mode::Lsb,
        "USB" | "PKTUSB" | "ECSSUSB" => Mode::Usb,
        "CW" | "CWR" | "CWN" => Mode::Cw,
        "AM" | "AMN" | "AMS" | "PKTAM" => Mode::Am,
        "FM" | "FMN" | "PKTFM" | "PKTFMN" => Mode::Fm,
        "WFM" => Mode::Wfm,
        _ => return None,
    })
}

fn name(mode: Mode) -> &'static str {
    match mode {
        Mode::Lsb => "LSB",
        Mode::Usb => "USB",
        Mode::Cw => "CW",
        Mode::Am => "AM",
        Mode::Fm => "FM",
        Mode::Wfm => "WFM",
    }
}

impl Rigctld {
    pub fn connect(address: &str) -> Result<Self> {
        let (host, port) = host_and_port(address, PORT)?;
        let mut last = lost(format!("{host} is unknown"));
        let places = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|_| last.clone())?;
        for place in places {
            match TcpStream::connect_timeout(&place, Duration::from_secs(3)) {
                Ok(stream) => return Self::greet(stream),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    last = lost(format!("rigctld does not run on {host}, port {port}"));
                }
                Err(e) => last = lost(e),
            }
        }
        Err(last)
    }

    fn greet(stream: TcpStream) -> Result<Self> {
        stream.set_nodelay(true).map_err(lost)?;
        stream.set_read_timeout(Some(TIMEOUT)).map_err(lost)?;
        stream.set_write_timeout(Some(TIMEOUT)).map_err(lost)?;
        let mut link = Self {
            stream: BufReader::new(stream),
            vfo: "",
            meter: true,
        };
        // Has to come first: with --vfo the server reads the other commands differently. The answer is 1, or
        // CHKVFO 1 in some versions. Programs that only imitate rigctld may not know it.
        match link.ask("\\chk_vfo") {
            Ok(answer) if answer.ends_with('1') => link.vfo = " currVFO",
            Ok(_) | Err(Error::Rejected) => {}
            Err(e) => return Err(e),
        }
        Ok(link)
    }

    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        match self.stream.read_line(&mut line) {
            Ok(0) => Err(lost("rigctld has closed the connection")),
            Ok(_) => Ok(line.trim().to_string()),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Err(lost("rigctld does not answer"))
            }
            Err(e) => Err(lost(e)),
        }
    }

    /// Sends a command and returns the first line of the answer.
    fn ask(&mut self, command: &str) -> Result<String> {
        let stream = self.stream.get_mut();
        stream
            .write_all(format!("{command}\n").as_bytes())
            .map_err(lost)?;
        let answer = self.line()?;
        match answer.strip_prefix("RPRT ") {
            None | Some("0") => Ok(answer),
            // The codes of Hamlib for a radio that is off or not plugged in: IO error, timeout, broken bus.
            Some("-5" | "-6" | "-13" | "-14") => {
                Err(lost("rigctld runs, but the radio does not answer it"))
            }
            Some(_) => Err(Error::Rejected),
        }
    }
}

impl Link for Rigctld {
    fn name(&self) -> Option<String> {
        None
    }

    fn read(&mut self) -> Result<Reading> {
        let vfo = self.vfo;
        let frequency = self.ask(&format!("f{vfo}"))?;
        let frequency = frequency
            .parse()
            .ok()
            .filter(|f: &f64| f.is_finite() && *f >= 0.0)
            .ok_or_else(|| lost("this is no rigctld"))?;
        let mode = match self.ask(&format!("m{vfo}")) {
            Ok(name) => {
                // The width of the filter.
                self.line()?;
                Some(RadioMode {
                    like: like(&name),
                    name,
                })
            }
            Err(Error::Rejected) => None,
            Err(e) => return Err(e),
        };
        let level = match self.meter {
            true => match self.ask(&format!("l{vfo} STRENGTH")) {
                Ok(level) => level.parse().ok(),
                Err(Error::Rejected) => {
                    self.meter = false;
                    None
                }
                Err(e) => return Err(e),
            },
            false => None,
        };
        Ok(Reading {
            frequency,
            mode,
            level,
        })
    }

    fn set_frequency(&mut self, hz: f64) -> Result<()> {
        self.ask(&format!("F{} {hz:.0}", self.vfo)).map(|_| ())
    }

    fn set_mode(&mut self, mode: Mode) -> Result<()> {
        // -1 leaves the filter as it is.
        self.ask(&format!("M{} {} -1", self.vfo, name(mode)))
            .map(|_| ())
    }

    fn idle(&mut self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_is_like_itself() {
        for mode in [
            Mode::Lsb,
            Mode::Usb,
            Mode::Cw,
            Mode::Am,
            Mode::Fm,
            Mode::Wfm,
        ] {
            assert_eq!(like(name(mode)), Some(mode));
        }
        assert_eq!(like("RTTY"), None);
    }
}
