// SPDX-License-Identifier: MPL-2.0

//! RTL-SDR sticks on USB, without a server.
//!
//! An address is `usb`, the first stick, or `usb:SERIAL`. Many sticks have the same serial number; if two of them are
//! plugged in, the port tells them apart: `usb:SERIAL@BUS-PORT`.

mod chip;
mod fc0012;
mod r82xx;

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use num_complex::Complex32;
use nusb::transfer::{Bulk, ControlIn, ControlOut, ControlType, In, Recipient, TransferError};
use nusb::{DeviceInfo, Endpoint, ErrorKind, Interface, MaybeFuture};

use crate::{Control, Gain, R82XX_GAINS, Receiver, ReceiverInfo, SampleStream, level};
use chip::{Bus, Chip};
use fc0012::Fc0012;
use r82xx::R82xx;

const VENDOR: u16 = 0x0bda;
const PRODUCTS: [u16; 2] = [0x2832, 0x2838];

const CONTROL_TIMEOUT: Duration = Duration::from_millis(500);
/// 3 ms at 2.4 MS/s, as the network client.
const BLOCK_BYTES: usize = 16 * 1024;
/// Together a tenth of a second at 2.4 MS/s, in case this computer is busy.
const BLOCKS: usize = 32;
/// How long a stick may send nothing.
const SILENCE: Duration = Duration::from_secs(2);
/// How often a waiting read looks whether it should end.
const PATIENCE: Duration = Duration::from_millis(100);

/// A stick that is plugged in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stick {
    pub name: String,
    pub address: String,
}

/// The sticks that are plugged in, also those another program uses.
pub fn list() -> Vec<Stick> {
    let found = found().unwrap_or_default();
    let serials: Vec<String> = found.iter().map(serial).collect();
    found
        .iter()
        .zip(&serials)
        .map(|(info, serial)| {
            let twins = serials.iter().filter(|s| *s == serial).count();
            Stick {
                name: name(info),
                address: if twins > 1 {
                    format!("usb:{serial}@{}", port(info))
                } else {
                    format!("usb:{serial}")
                },
            }
        })
        .collect()
}

fn found() -> Result<Vec<DeviceInfo>, nusb::Error> {
    Ok(nusb::list_devices()
        .wait()?
        .filter(|d| d.vendor_id() == VENDOR && PRODUCTS.contains(&d.product_id()))
        .collect())
}

fn serial(info: &DeviceInfo) -> String {
    info.serial_number().unwrap_or_default().trim().to_string()
}

fn port(info: &DeviceInfo) -> String {
    let ports: Vec<String> = info.port_chain().iter().map(u8::to_string).collect();
    format!("{}-{}", info.bus_id(), ports.join("."))
}

/// Most sticks only give the name of the chip.
fn name(info: &DeviceInfo) -> String {
    let product = info.product_string().unwrap_or_default().trim();
    let maker = info.manufacturer_string().unwrap_or_default().trim();
    if product.is_empty() || product.starts_with("RTL28") {
        "RTL-SDR stick".into()
    } else if product.contains(maker) {
        product.into()
    } else {
        format!("{maker} {product}")
    }
}

/// Whether an address means a stick on USB: `usb` or `usb:SERIAL`.
pub fn is_address(address: &str) -> bool {
    let address = address.trim();
    address == "usb" || address.starts_with("usb:")
}

fn matches(info: &DeviceInfo, address: &str) -> bool {
    let Some(wanted) = address.trim().strip_prefix("usb:") else {
        return true;
    };
    match wanted.rsplit_once('@') {
        Some((wanted, place)) => serial(info) == wanted && port(info) == place,
        None => serial(info) == wanted,
    }
}

pub fn connect(address: &str) -> io::Result<Receiver> {
    let info = found()
        .map_err(explain)?
        .into_iter()
        .find(|info| matches(info, address))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the stick is not plugged in"))?;
    let device = info.open().wait().map_err(explain)?;
    // An own connection that has just been closed may need a moment to let go.
    let mut attempts = 5;
    let interface = loop {
        match device.detach_and_claim_interface(0).wait() {
            Err(e) if e.kind() == ErrorKind::Busy && attempts > 0 => attempts -= 1,
            result => break result.map_err(explain)?,
        }
        std::thread::sleep(PATIENCE);
    };
    let mut endpoint = interface.endpoint::<Bulk, In>(0x81).map_err(explain)?;
    let chip = Chip(interface);
    chip.start()?;
    let tuner = chip.with_tuner(|| Tuner::start(&chip))?;
    chip.set_intermediate(tuner.intermediate())?;
    let info = tuner.info();
    endpoint.clear_halt().wait().map_err(explain)?;
    chip.stream(true)?;
    for _ in 0..BLOCKS {
        endpoint.submit(endpoint.allocate(BLOCK_BYTES));
    }
    let closed = Arc::new(AtomicBool::new(false));
    Ok(Receiver {
        info,
        stream: Box::new(UsbStream {
            endpoint,
            closed: closed.clone(),
        }),
        control: Box::new(UsbControl {
            chip,
            tuner,
            closed,
        }),
    })
}

fn explain(error: nusb::Error) -> io::Error {
    let text = match error.kind() {
        ErrorKind::Busy => "another program uses the stick",
        ErrorKind::PermissionDenied => "no permission to use the stick",
        ErrorKind::Disconnected | ErrorKind::NotFound => "the stick was unplugged",
        _ => return io::Error::other(error),
    };
    io::Error::other(text)
}

fn explain_transfer(error: TransferError) -> io::Error {
    match error {
        TransferError::Disconnected => io::Error::other("the stick was unplugged"),
        e => io::Error::other(format!("USB: {e}")),
    }
}

impl Bus for Interface {
    fn read(&self, value: u16, index: u16, length: u16) -> io::Result<Vec<u8>> {
        let request = ControlIn {
            control_type: ControlType::Vendor,
            recipient: Recipient::Device,
            request: 0,
            value,
            index,
            length,
        };
        let answer = self
            .control_in(request, CONTROL_TIMEOUT)
            .wait()
            .map_err(explain_transfer)?;
        if answer.len() < length.into() {
            return Err(io::Error::other("USB: short answer"));
        }
        Ok(answer)
    }

    fn write(&self, value: u16, index: u16, data: &[u8]) -> io::Result<()> {
        let request = ControlOut {
            control_type: ControlType::Vendor,
            recipient: Recipient::Device,
            request: 0,
            value,
            index,
            data,
        };
        self.control_out(request, CONTROL_TIMEOUT)
            .wait()
            .map_err(explain_transfer)
    }
}

enum Tuner {
    R82xx(R82xx),
    Fc0012(Fc0012),
}

impl Tuner {
    fn start<B: Bus>(chip: &Chip<B>) -> io::Result<Self> {
        if R82xx::find(chip) {
            R82xx::start(chip).map(Self::R82xx)
        } else if Fc0012::find(chip)? {
            Fc0012::start(chip).map(Self::Fc0012)
        } else {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this stick has a tuner that is not supported yet",
            ))
        }
    }

    fn intermediate(&self) -> Option<u64> {
        match self {
            Self::R82xx(_) => Some(r82xx::INTERMEDIATE_HZ),
            Self::Fc0012(_) => None,
        }
    }

    fn info(&self) -> ReceiverInfo {
        let (name, gains) = match self {
            Self::R82xx(_) => ("R820T", R82XX_GAINS.to_vec()),
            Self::Fc0012(_) => ("FC0012", fc0012::GAINS.to_vec()),
        };
        ReceiverInfo::rtl_sdr(name, gains.len(), gains)
    }
}

struct UsbStream {
    endpoint: Endpoint<Bulk, In>,
    closed: Arc<AtomicBool>,
}

impl SampleStream for UsbStream {
    fn read(&mut self, samples: &mut Vec<Complex32>) -> io::Result<()> {
        let mut waited = Duration::ZERO;
        let done = loop {
            if self.closed.load(Relaxed) {
                return Err(io::Error::other("closed"));
            }
            if let Some(done) = self.endpoint.wait_next_complete(PATIENCE) {
                break done;
            }
            waited += PATIENCE;
            if waited >= SILENCE {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the stick stopped sending samples",
                ));
            }
        };
        done.status.map_err(explain_transfer)?;
        samples.clear();
        samples.extend(
            done.buffer[..done.actual_len]
                .chunks_exact(2)
                .map(|iq| Complex32::new(level(iq[0]), level(iq[1]))),
        );
        self.endpoint.submit(done.buffer);
        Ok(())
    }
}

struct UsbControl {
    chip: Chip<Interface>,
    tuner: Tuner,
    closed: Arc<AtomicBool>,
}

impl Control for UsbControl {
    fn set_frequency(&mut self, hz: u64) -> io::Result<()> {
        let (chip, tuner) = (&self.chip, &mut self.tuner);
        chip.with_tuner(|| match tuner {
            Tuner::R82xx(tuner) => tuner.tune(chip, hz),
            Tuner::Fc0012(tuner) => tuner.tune(chip, hz),
        })
    }

    fn set_sample_rate(&mut self, rate: u32) -> io::Result<()> {
        self.chip.set_sample_rate(rate)
    }

    fn set_gain(&mut self, gain: Gain) -> io::Result<()> {
        let (chip, tuner) = (&self.chip, &mut self.tuner);
        chip.with_tuner(|| match tuner {
            Tuner::R82xx(tuner) => tuner.set_gain(chip, gain, &R82XX_GAINS),
            Tuner::Fc0012(tuner) => tuner.set_gain(chip, gain),
        })
    }

    fn close(&mut self) {
        if !self.closed.swap(true, Relaxed) {
            // Fails if the stick was unplugged, and then there is nothing to switch off.
            if let Tuner::R82xx(tuner) = &mut self.tuner {
                let _ = self.chip.with_tuner(|| tuner.sleep(&self.chip));
            }
            let _ = self.chip.sleep();
        }
    }
}

impl Drop for UsbControl {
    fn drop(&mut self) {
        self.close();
    }
}
