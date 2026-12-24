// SPDX-License-Identifier: MPL-2.0

//! Client for `rtl_tcp`, the network server of the rtl-sdr package.
//!
//! After connecting the server sends 12 bytes (`RTL0`, tuner type, number of gains) and then an endless stream of
//! unsigned 8-bit I/Q pairs. Commands are 5 bytes: a number and a big-endian argument.
//! The server has no login and serves one client at a time.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream};
use std::time::Duration;

use dns_lookup::{AddrInfoHints, getaddrinfo};
use num_complex::Complex32;

use crate::{Control, Gain, R82XX_GAINS, Receiver, ReceiverInfo, SampleStream, level};

pub const DEFAULT_PORT: u16 = 1234;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// 8 ms at 960 kS/s, 3 ms at 2.4 MS/s.
const BLOCK_BYTES: usize = 16 * 1024;

const SET_FREQUENCY: u8 = 0x01;
const SET_SAMPLE_RATE: u8 = 0x02;
const SET_GAIN_MODE: u8 = 0x03;
const SET_GAIN_INDEX: u8 = 0x0d;

/// Connects to `host`, `host:port` or `[ipv6]:port`.
pub fn connect(address: &str) -> io::Result<Receiver> {
    let (host, port) = split_address(address)?;
    let mut stream = open(&host, port)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    stream.set_write_timeout(Some(READ_TIMEOUT))?;

    let mut header = [0u8; 12];
    stream.read_exact(&mut header).map_err(|e| match e.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => io::Error::new(
            io::ErrorKind::TimedOut,
            "connected, but the server sends nothing (is another program using the receiver?)",
        ),
        _ => e,
    })?;
    let info = parse_header(&header)?;
    let control = RtlTcpControl {
        stream: stream.try_clone()?,
    };
    Ok(Receiver {
        info,
        stream: Box::new(RtlTcpStream {
            stream,
            bytes: vec![0; BLOCK_BYTES],
        }),
        control: Box::new(control),
    })
}

fn split_address(address: &str) -> io::Result<(String, u16)> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid address \"{address}\""),
        )
    };
    let address = address.trim();
    let address = address.strip_prefix("rtl_tcp://").unwrap_or(address);
    let (host, port) = if let Some(rest) = address.strip_prefix('[') {
        let (host, rest) = rest.split_once(']').ok_or_else(invalid)?;
        (host, rest.strip_prefix(':'))
    } else if address.parse::<IpAddr>().is_ok() {
        (address, None)
    } else {
        match address.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (address, None),
        }
    };
    let port = match port {
        Some(port) => port.parse().map_err(|_| invalid())?,
        None => DEFAULT_PORT,
    };
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(invalid());
    }
    Ok((host.to_string(), port))
}

/// Tries every address of the host, IPv4 first.
///
/// `rtl_tcp` usually listens on IPv4 only, while resolvers often return just the IPv6 address of a `.local` name.
/// Asking for the IPv4 addresses separately is what makes such names work.
fn open(host: &str, port: u16) -> io::Result<TcpStream> {
    let mut addresses: Vec<SocketAddr> = Vec::new();
    let mut lookup_error = None;
    for family in [dns_lookup::AddrFamily::Inet, dns_lookup::AddrFamily::Inet6] {
        let hints = AddrInfoHints {
            address: family.into(),
            socktype: dns_lookup::SockType::Stream.into(),
            ..Default::default()
        };
        match getaddrinfo(Some(host), Some(&port.to_string()), Some(hints)) {
            Ok(found) => addresses.extend(found.flatten().map(|a| a.sockaddr)),
            Err(e) => lookup_error = Some(io::Error::from(e)),
        }
    }
    addresses.dedup();
    let mut error =
        lookup_error.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "host not found"));
    // If nothing answers, report the first address: the IPv4 one is where the server most likely is.
    let mut first = true;
    for address in addresses {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(e) if first => {
                error = io::Error::new(e.kind(), format!("{address}: {e}"));
                first = false;
            }
            Err(_) => {}
        }
    }
    Err(error)
}

fn parse_header(header: &[u8; 12]) -> io::Result<ReceiverInfo> {
    if &header[..4] != b"RTL0" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "this is not an rtl_tcp server",
        ));
    }
    let tuner = u32::from_be_bytes(header[4..8].try_into().unwrap());
    let gain_count = u32::from_be_bytes(header[8..12].try_into().unwrap()) as usize;
    let name = match tuner {
        1 => "E4000",
        2 => "FC0012",
        3 => "FC0013",
        4 => "FC2580",
        5 => "R820T",
        6 => "R828D",
        _ => "unknown tuner",
    };
    let gains = if matches!(tuner, 5 | 6) && gain_count == R82XX_GAINS.len() {
        R82XX_GAINS.to_vec()
    } else {
        Vec::new()
    };
    Ok(ReceiverInfo::rtl_sdr(name, gain_count, gains))
}

struct RtlTcpStream {
    stream: TcpStream,
    bytes: Vec<u8>,
}

impl SampleStream for RtlTcpStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        self.stream
            .read_exact(&mut self.bytes)
            .map_err(|e| match e.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the server stopped sending samples",
                ),
                io::ErrorKind::UnexpectedEof => io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the server closed the connection",
                ),
                _ => e,
            })?;
        samples.clear();
        samples.extend(
            self.bytes
                .chunks_exact(2)
                .map(|iq| Complex32::new(level(iq[0]), level(iq[1]))),
        );
        Ok(())
    }
}

struct RtlTcpControl {
    stream: TcpStream,
}

impl RtlTcpControl {
    fn send(&mut self, command: u8, argument: u32) -> io::Result<()> {
        let mut packet = [command, 0, 0, 0, 0];
        packet[1..].copy_from_slice(&argument.to_be_bytes());
        self.stream.write_all(&packet)
    }
}

impl Control for RtlTcpControl {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let hz = u32::try_from(hz)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frequency too high"))?;
        self.send(SET_FREQUENCY, hz)
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        self.send(SET_SAMPLE_RATE, rate)
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        match gain {
            Gain::Auto => self.send(SET_GAIN_MODE, 0),
            Gain::Step(step) => {
                self.send(SET_GAIN_MODE, 1)?;
                self.send(SET_GAIN_INDEX, step as u32)
            }
        }
    }

    fn close(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn addresses() {
        let ok = |a: &str| split_address(a).unwrap();
        assert_eq!(ok("sdrbox.local"), ("sdrbox.local".into(), 1234));
        assert_eq!(ok(" sdrbox.local:4000 "), ("sdrbox.local".into(), 4000));
        assert_eq!(ok("rtl_tcp://10.0.0.2:1"), ("10.0.0.2".into(), 1));
        assert_eq!(ok("[::1]:99"), ("::1".into(), 99));
        assert_eq!(ok("fe80::1"), ("fe80::1".into(), 1234));
        for bad in ["", "host:", "host:99999", ":1234", "a b"] {
            assert!(split_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn talks_to_a_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d").unwrap();
            let mut commands = [0u8; 20];
            s.read_exact(&mut commands).unwrap();
            s.write_all(&[255, 0].repeat(BLOCK_BYTES / 2)).unwrap();
            commands
        });
        let mut receiver = connect(&address).unwrap();
        assert_eq!(receiver.info.name, "RTL-SDR (R820T)");
        assert_eq!(receiver.info.gains.len(), 29);
        receiver.control.set_sample_rate(960_000).unwrap();
        receiver.control.set_frequency(100_000_000).unwrap();
        receiver.control.set_gain(Gain::Step(7)).unwrap();
        let mut samples = Vec::new();
        receiver.stream.read(&mut samples).unwrap();
        assert_eq!(samples.len(), BLOCK_BYTES / 2);
        assert_eq!(samples[0], Complex32::new(1.0, -1.0));
        let expected = [
            [&[2u8][..], &960_000u32.to_be_bytes()].concat(),
            [&[1u8][..], &100_000_000u32.to_be_bytes()].concat(),
            vec![3, 0, 0, 0, 1],
            vec![13, 0, 0, 0, 7],
        ]
        .concat();
        assert_eq!(server.join().unwrap().to_vec(), expected);
        assert!(
            receiver.stream.read(&mut samples).is_err(),
            "the server is gone"
        );
    }

    #[test]
    fn rejects_other_servers() {
        assert!(parse_header(b"HTTP/1.1 400").is_err());
    }
}
