// SPDX-License-Identifier: MPL-2.0

//! A made-up QO-100 with dish and converter, served like a network radio, to try the app without them.
//!
//! cargo run --release -p perfect-sdr-engine --example qo100 -- [port] [drift in Hz]
//!
//! Follow QO-100 in the app and connect it to 127.0.0.1:1234. At 10489.690 MHz somebody talks who is too strong: every
//! 20 seconds LEILA's siren sounds on that voice for 6 seconds. Nothing is transmitted.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use perfect_sdr_dsp::qo100::test_signal::{Station, Transponder};

const BEACON: f64 = 739_750_000.0;

fn main() {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().map_or(1234, |a| a.parse().expect("port"));
    let drift: f64 = args.next().map_or(23_400.0, |a| a.parse().expect("drift"));
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("the port is in use");
    println!("Connect to 127.0.0.1:{port}. The converter is off by {drift} Hz.");
    for socket in listener.incoming().flatten() {
        println!("connected");
        if let Err(e) = serve(socket, drift) {
            println!("{e}");
        }
    }
}

fn serve(mut socket: TcpStream, drift: f64) -> std::io::Result<()> {
    socket.write_all(b"RTL0\0\0\0\x05\0\0\0\x1d")?;
    socket.set_read_timeout(Some(Duration::from_millis(1)))?;
    let (mut rate, mut center) = (2_400_000, 0.0);
    let mut sky = Transponder::new(rate, 0.0, 45.0);
    let (mut started, mut anew) = (Instant::now(), true);
    let begin = Instant::now();
    loop {
        let mut packet = [0u8; 5];
        match socket.read_exact(&mut packet) {
            Ok(()) => {
                let value = u32::from_be_bytes(packet[1..].try_into().expect("four bytes"));
                match packet[0] {
                    1 => center = value as f64,
                    2 => rate = value,
                    _ => continue,
                }
                anew = true;
                continue;
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(e),
        }
        if std::mem::take(&mut anew) {
            sky = Transponder::new(rate, BEACON + drift - center, 45.0);
            sky.crowd();
            sky.creep = 5.0;
            started = Instant::now();
        }
        sky.station = Some(Station {
            offset: -60_000.0,
            over_beacon_db: 4.0,
            siren: (begin.elapsed().as_secs() % 20 >= 14).then_some((1000.0, 1600.0, 0.25)),
        });
        // Not for longer, because the app may have asked for something else meanwhile.
        for _ in 0..8 {
            if sky.seconds() >= started.elapsed().as_secs_f64() {
                break;
            }
            let step = |x: f32| (127.5 + 127.5 * x).round().clamp(0.0, 255.0) as u8;
            let block: Vec<u8> = sky
                .block(16_384)
                .iter()
                .flat_map(|x| [step(x.re), step(x.im)])
                .collect();
            socket.write_all(&block)?;
        }
    }
}
