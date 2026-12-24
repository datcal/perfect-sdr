// SPDX-License-Identifier: MPL-2.0

//! The connection to an Icom, tried with a small imitation of an IC-705 that also loses packets.

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use perfect_sdr_rig::{Address, Connection, Mode, Rig, Status};

const NAME: &[u8] = b"IC-705";
const ADDRESS: u8 = 0xa4;
/// "beer" and "beerbeer", the usual example, as the radio gets to see them.
const USER: [u8; 4] = [0x2b, 0x3f, 0x55, 0x5c];
const TOKEN: [u8; 4] = [0x7f, 0x91, 0x00, 0x4f];

#[derive(Default)]
struct Radio {
    /// As in CI-V.
    frequency: Vec<u8>,
    mode: u8,
    /// Every command after the two addresses.
    told: Vec<Vec<u8>>,
    /// Whether somebody is logged in.
    taken: bool,
    /// Whether sound to the radio was asked for.
    sound: Option<u8>,
    asked_again: usize,
}

type Shared = Arc<Mutex<Radio>>;

fn packet(kind: u8, number: u16, to: &[u8], content: &[u8]) -> Vec<u8> {
    let mut packet = ((16 + content.len()) as u32).to_le_bytes().to_vec();
    packet.extend([kind, 0]);
    packet.extend(number.to_le_bytes());
    packet.extend([9, 9, 9, 9]);
    packet.extend(to);
    packet.extend(content);
    packet
}

/// What both ports do alike. Returns true if there is nothing more to do for this packet.
fn common(socket: &UdpSocket, from: SocketAddr, p: &[u8]) -> bool {
    let send = |packet: Vec<u8>| _ = socket.send_to(&packet, from);
    match p[4] {
        3 => send(packet(4, 0, &p[8..12], &[])),
        6 => send(packet(6, 1, &p[8..12], &[])),
        7 if p[16] == 0 => {
            let content = [1, p[17], p[18], p[19], p[20]];
            send(packet(
                7,
                u16::from_le_bytes([p[6], p[7]]),
                &p[8..12],
                &content,
            ));
        }
        0 => return p.len() == 16,
        _ => {}
    }
    true
}

fn serve() -> (Address, Shared, Arc<AtomicBool>) {
    let (control, civ) = (
        UdpSocket::bind("127.0.0.1:0").unwrap(),
        UdpSocket::bind("127.0.0.1:0").unwrap(),
    );
    let address = Address::Icom {
        host: control.local_addr().unwrap().to_string(),
        user: "beer".into(),
        password: "beerbeer".into(),
    };
    let port = civ.local_addr().unwrap().port();
    let radio = Arc::new(Mutex::new(Radio {
        frequency: vec![0x00, 0x00, 0x10, 0x07, 0x00],
        ..Default::default()
    }));
    let silent = Arc::new(AtomicBool::new(false));

    let (shared, off) = (radio.clone(), silent.clone());
    std::thread::spawn(move || {
        let mut buffer = [0; 2048];
        while let Ok((length, from)) = control.recv_from(&mut buffer) {
            let p = &buffer[..length];
            if off.load(Ordering::Relaxed) || common(&control, from, p) {
                continue;
            }
            let send = |content: &[u8]| {
                control
                    .send_to(&packet(0, 1, &p[8..12], content), from)
                    .unwrap();
            };
            let mut radio = shared.lock().unwrap();
            match (length, p[0x15]) {
                (0x80, 0) => {
                    let mut answer = vec![0; 0x50];
                    answer[12..16].copy_from_slice(&TOKEN);
                    if p[0x40..0x44] != USER || p[0x50..0x54] != USER || p[0x54] == 0 {
                        answer[0x20..0x24].copy_from_slice(&[0xff, 0xff, 0xff, 0xfe]);
                    }
                    send(&answer);
                }
                (0x40, what) => {
                    assert_eq!(p[0x1c..0x20], TOKEN);
                    match what {
                        1 => radio.taken = false,
                        2 => {
                            let mut list = vec![0; 0x98];
                            list[5] = 2;
                            list[0x32..0x42].copy_from_slice(&[7; 16]);
                            list[0x42..0x48].copy_from_slice(NAME);
                            list[0x84] = ADDRESS;
                            send(&list);
                        }
                        _ => {}
                    }
                }
                (0x90, 3) => {
                    assert_eq!(p[0x20..0x30], [7; 16]);
                    assert_eq!(&p[0x40..0x46], NAME);
                    radio.sound = Some(p[0x71]);
                    let mut answer = vec![0; 0x40];
                    if radio.taken {
                        answer[0x20..0x24].copy_from_slice(&[0xff; 4]);
                    } else {
                        radio.taken = true;
                        answer[0x32..0x34].copy_from_slice(&port.to_be_bytes());
                    }
                    send(&answer);
                }
                _ => panic!("unknown packet of {length} bytes"),
            }
        }
    });

    let (shared, off) = (radio.clone(), silent.clone());
    std::thread::spawn(move || {
        let mut buffer = [0; 2048];
        let (mut count, mut open) = (0, false);
        while let Ok((length, from)) = civ.recv_from(&mut buffer) {
            let p = &buffer[..length];
            if off.load(Ordering::Relaxed) || common(&civ, from, p) {
                continue;
            }
            if p[16] == 0xc0 {
                open = p[21] == 4;
                continue;
            }
            assert!(open && p[16] == 0xc1 && usize::from(p[17]) == length - 21);
            count += 1;
            let mut radio = shared.lock().unwrap();
            // Loses some, and asks for them once more as a real one does.
            if count % 5 == 0 {
                radio.asked_again += 1;
                let number = u16::from_le_bytes([p[6], p[7]]);
                civ.send_to(&packet(1, number, &p[8..12], &[]), from)
                    .unwrap();
                continue;
            }
            let frame = &p[21..];
            assert_eq!(frame[..4], [0xfe, 0xfe, ADDRESS, 0xe0]);
            assert_eq!(frame.last(), Some(&0xfd));
            let command = &frame[4..frame.len() - 1];
            radio.told.push(command.to_vec());
            let answer = match command {
                [0x03] => [&[0x03], radio.frequency.as_slice()].concat(),
                [0x04] => vec![0x04, radio.mode, 0x01],
                [0x15, 0x02] => vec![0x15, 0x02, 0x01, 0x20],
                [0x05, digits @ ..] => {
                    radio.frequency = digits.to_vec();
                    vec![0xfb]
                }
                // This one has no broadcast FM.
                [0x06, mode] if *mode != 6 => {
                    radio.mode = *mode;
                    vec![0xfb]
                }
                _ => vec![0xfa],
            };
            let answer = [&[0xfe, 0xfe, 0xe0, ADDRESS], answer.as_slice(), &[0xfd]].concat();
            // The echo of the command comes first.
            for frame in [frame, &answer] {
                let content = [&[0xc1, frame.len() as u8, 0, 0, 0], frame].concat();
                civ.send_to(&packet(0, 1, &p[8..12], &content), from)
                    .unwrap();
            }
        }
    });
    (address, radio, silent)
}

fn wait(rig: &Rig, wanted: impl Fn(&Status) -> bool) -> Status {
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        let status = rig.status();
        if wanted(&status) {
            return status;
        }
        assert!(Instant::now() < end, "still {status:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn reads_and_sets_and_says_goodbye() {
    let (address, radio, _) = serve();
    let rig = Rig::connect(address.clone());
    let status = wait(&rig, |s| s.settled);
    assert_eq!(status.connection, Connection::Connected);
    assert_eq!(status.name.as_deref(), Some("IC-705"));
    assert_eq!(status.frequency, Some(7.1e6));
    assert_eq!(status.mode.unwrap().like, Some(Mode::Lsb));
    assert_eq!(status.level, Some(0.0));

    // Only one program at a time.
    let second = Rig::connect(address.clone());
    let status = wait(&second, |s| s.connection != Connection::Connecting);
    assert!(matches!(status.connection, Connection::Retrying(r) if r.contains("another program")));
    second.close();
    // The imitation does not tell apart who gives the access back.
    radio.lock().unwrap().taken = true;

    rig.set_frequency(145_500_123.0);
    rig.set_mode(Mode::Fm);
    let status = wait(&rig, |s| s.settled);
    assert_eq!(status.frequency, Some(145_500_123.0));
    assert_eq!(status.mode.unwrap().name, "FM");
    assert_eq!(rig.take_rejected(), None);
    rig.set_mode(Mode::Wfm);
    wait(&rig, |s| s.settled);
    assert!(rig.take_rejected().is_some());

    rig.close();
    let radio = radio.lock().unwrap();
    assert!(!radio.taken, "the radio still counts us as connected");
    assert!(radio.asked_again > 0);
    assert_eq!(radio.sound, Some(0), "sound to the radio");
    for command in &radio.told {
        assert!(
            [0x03, 0x04, 0x05, 0x06, 0x15].contains(&command[0]),
            "{command:x?}"
        );
    }
}

#[test]
fn a_wrong_password_is_not_tried_again() {
    let (address, ..) = serve();
    let Address::Icom { host, user, .. } = address else {
        unreachable!()
    };
    let rig = Rig::connect(Address::Icom {
        host,
        user,
        password: "wrong".into(),
    });
    let status = wait(&rig, |s| s.connection != Connection::Connecting);
    assert!(matches!(status.connection, Connection::Refused(r) if r.contains("password")));
}

#[test]
fn notices_that_the_radio_is_gone() {
    let (address, _, silent) = serve();
    let rig = Rig::connect(address);
    wait(&rig, |s| s.settled);
    silent.store(true, Ordering::Relaxed);
    let status = wait(&rig, |s| s.connection != Connection::Connected);
    assert!(matches!(status.connection, Connection::Retrying(_)));
    assert_eq!(status.frequency, None);
}
