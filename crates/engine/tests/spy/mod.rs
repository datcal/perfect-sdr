// SPDX-License-Identifier: MPL-2.0

//! A small SpyServer for tests. It makes up a station that whistles in narrow FM.

use std::f64::consts::TAU;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Server {
    /// Where the station is, in Hz.
    pub station: f64,
    /// The full sample rate.
    pub rate: u32,
    /// Lowest and highest frequency.
    pub range: (u32, u32),
    /// Middle of the band if the owner has fixed it. Then nobody may set the gain either.
    pub fixed: Option<u32>,
}

/// The settings that clients have sent, with their numbers in the protocol.
pub type Asked = Arc<Mutex<Vec<(u32, u32)>>>;

fn bytes(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

fn message(kind: u32, body: &[u8]) -> Vec<u8> {
    let header = bytes(&[2 << 24 | 1922, kind, 0, 0, body.len() as u32]);
    [&header, body].concat()
}

impl Server {
    /// Starts it and returns its address.
    pub fn start(self) -> (String, Asked) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("sdr://{}", listener.local_addr().unwrap());
        let asked = Asked::default();
        let all = asked.clone();
        std::thread::spawn(move || {
            while let Ok((mut socket, _)) = listener.accept() {
                let _ = self.serve(&mut socket, &all);
            }
        });
        (address, asked)
    }

    fn state(&self, halvings: Option<u32>, center: u32) -> Vec<u8> {
        // As the real one, it names the middle of the band that may be chosen at this rate, but in its greeting the edges
        // of the band.
        let half = self.rate / 2;
        let (low, high) = match self.fixed {
            Some(middle) => (middle - half, middle + half),
            None => self.range,
        };
        let part = halvings.map_or(0, |h| half >> h);
        let may_control = u32::from(self.fixed.is_none());
        let state = [
            may_control,
            5,
            center,
            center,
            center,
            low + part,
            high - part,
        ];
        message(1, &bytes(&state))
    }

    fn serve(&self, socket: &mut TcpStream, asked: &Asked) -> std::io::Result<()> {
        let device = [
            3,
            1,
            self.rate,
            self.rate,
            8,
            0,
            20,
            self.range.0,
            self.range.1,
            8,
            0,
            0,
        ];
        socket.write_all(&message(0, &bytes(&device)))?;
        let mut center = self.fixed.unwrap_or(100_000_000);
        let (mut halvings, mut on) = (0, false);
        socket.write_all(&self.state(None, center))?;
        socket.set_read_timeout(Some(Duration::from_millis(1)))?;
        let (mut carrier, mut tone, mut seed) = (0.0f64, 0.0f64, 1u32);
        let mut time = Instant::now();
        loop {
            let mut head = [0; 8];
            match socket.read_exact(&mut head) {
                Ok(()) => {
                    let number = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
                    let mut body = vec![0; number(&head[4..]) as usize];
                    socket.read_exact(&mut body)?;
                    match number(&head) {
                        2 => {
                            let (setting, value) = (number(&body), number(&body[4..]));
                            asked.lock().unwrap().push((setting, value));
                            match setting {
                                1 => (on, time) = (value == 1, Instant::now()),
                                101 => center = value,
                                102 => {
                                    halvings = value;
                                    socket.write_all(&self.state(Some(halvings), center))?;
                                }
                                _ => {}
                            }
                        }
                        3 => socket.write_all(&message(2, &body))?,
                        _ => {}
                    }
                    continue;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => return Err(e),
            }
            let rate = f64::from(self.rate) / f64::from(1 << halvings);
            let count = (time.elapsed().as_secs_f64() * rate) as usize;
            if !on || count < 2000 {
                continue;
            }
            time += Duration::from_secs_f64(count as f64 / rate);
            let away = self.station - f64::from(center);
            let mut block = Vec::with_capacity(count * 2);
            for _ in 0..count {
                tone = (tone + 1000.0 / rate).fract();
                carrier = (carrier + (away + 2500.0 * (tone * TAU).sin()) / rate).fract();
                let (sin, cos) = (carrier * TAU).sin_cos();
                for part in [cos, sin] {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let noise = f64::from(seed >> 24) / 32.0 - 4.0;
                    let signal = if away.abs() < rate / 2.0 {
                        part * 40.0
                    } else {
                        0.0
                    };
                    block.push((128.0 + signal + noise) as u8);
                }
            }
            // Lifted by 20 dB, in parts that are not longer than a message may be.
            for part in block.chunks(65_536) {
                socket.write_all(&message(20 << 16 | 100, part))?;
            }
        }
    }
}
