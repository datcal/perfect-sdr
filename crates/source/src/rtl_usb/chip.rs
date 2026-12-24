// SPDX-License-Identifier: Apache-2.0
// Copyright 2013 Google Inc., 2024 Jacobo Tarrio Barreiro, and the authors of rtlsdr-nusb.
// Changed for Perfect SDR: rewritten without async, reduced to receiving, tuners without an intermediate
// frequency.

//! The RTL2832U: registers over USB, sample rate and digital mixer. Adapted from rtlsdr-nusb.

use std::io;

/// Clock of the chip and, on these sticks, of the tuner too.
pub const CRYSTAL_HZ: u64 = 28_800_000;

/// The two kinds of USB requests everything else is made of.
pub trait Bus {
    fn read(&self, value: u16, index: u16, length: u16) -> io::Result<Vec<u8>>;
    fn write(&self, value: u16, index: u16, data: &[u8]) -> io::Result<()>;
}

const USB: u16 = 0x100;
const SYSTEM: u16 = 0x200;
const I2C: u16 = 0x600;
const WRITE: u16 = 0x10;

/// Page, register and value: spectrum and gain control off, filter coefficients, output of raw samples.
const START: &[(u8, u8, u8)] = &[
    (1, 0x01, 0x14),
    (1, 0x01, 0x10),
    (1, 0x15, 0x00),
    (1, 0x16, 0x00),
    (1, 0x17, 0x00),
    (1, 0x18, 0x00),
    (1, 0x19, 0x00),
    (1, 0x1a, 0x00),
    (1, 0x1b, 0x00),
    (1, 0x1c, 0xca),
    (1, 0x1d, 0xdc),
    (1, 0x1e, 0xd7),
    (1, 0x1f, 0xd8),
    (1, 0x20, 0xe0),
    (1, 0x21, 0xf2),
    (1, 0x22, 0x0e),
    (1, 0x23, 0x35),
    (1, 0x24, 0x06),
    (1, 0x25, 0x50),
    (1, 0x26, 0x9c),
    (1, 0x27, 0x0d),
    (1, 0x28, 0x71),
    (1, 0x29, 0x11),
    (1, 0x2a, 0x14),
    (1, 0x2b, 0x71),
    (1, 0x2c, 0x74),
    (1, 0x2d, 0x19),
    (1, 0x2e, 0x41),
    (1, 0x2f, 0xa5),
    (0, 0x19, 0x05),
    (1, 0x93, 0xf0),
    (1, 0x94, 0x0f),
    (1, 0x11, 0x00),
    (1, 0x04, 0x00),
    (0, 0x61, 0x60),
    (0, 0x06, 0x80),
    (1, 0xb1, 0x1b),
    (0, 0x0d, 0x83),
];

/// Where the signal comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// The tuner puts it on this frequency on one input, upside down.
    Intermediate(u64),
    /// The tuner puts it around zero on both inputs.
    Zero,
    /// The antenna itself, on the second input. This frequency is received.
    Direct(u64),
}

pub struct Chip<B>(pub B);

impl<B: Bus> Chip<B> {
    pub fn start(&self) -> io::Result<()> {
        self.0.write(0x2000, USB | WRITE, &[0x09])?;
        self.0
            .write(0x2158, USB | WRITE, &0x0200u16.to_le_bytes())?;
        self.stream(false)?;
        self.system(0x300b, 0x22)?;
        self.system(0x3000, 0xe8)?;
        for &(page, register, value) in START {
            self.demod(page, register, &[value])?;
        }
        Ok(())
    }

    /// Converters and clock off. The stick gets warm otherwise.
    pub fn sleep(&self) -> io::Result<()> {
        self.stream(false)?;
        self.system(0x3000, 0x20)
    }

    /// Holds back the samples, or empties the buffer of the chip and lets them out.
    pub fn stream(&self, on: bool) -> io::Result<()> {
        self.0
            .write(0x2148, USB | WRITE, &0x0210u16.to_le_bytes())?;
        if on {
            self.0.write(0x2148, USB | WRITE, &[0, 0])?;
        }
        Ok(())
    }

    fn system(&self, register: u16, value: u8) -> io::Result<()> {
        self.0.write(register, SYSTEM | WRITE, &[value])
    }

    fn demod(&self, page: u8, register: u8, value: &[u8]) -> io::Result<()> {
        let address = u16::from(register) << 8 | 0x20;
        self.0.write(address, u16::from(page) | WRITE, value)?;
        // The chip takes over the value with the next read.
        self.0.read(0x0120, 0x0a, 1).map(|_| ())
    }

    /// Runs `f` while the tuner is reachable. Its lines are cut off otherwise, because their traffic is audible.
    pub fn with_tuner<T>(&self, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        self.demod(1, 0x01, &[0x18])?;
        let result = f();
        self.demod(1, 0x01, &[0x10])?;
        result
    }

    pub fn write_tuner(&self, address: u8, register: u8, value: u8) -> io::Result<()> {
        self.0
            .write(address.into(), I2C | WRITE, &[register, value])
    }

    pub fn read_tuner(&self, address: u8, register: u8, length: u16) -> io::Result<Vec<u8>> {
        self.0.write(address.into(), I2C | WRITE, &[register])?;
        self.0.read(address.into(), I2C, length)
    }

    /// Sets an output pin of the chip.
    pub fn pin(&self, pin: u8, high: bool) -> io::Result<()> {
        let mask = 1 << pin;
        let change = |register: u16, set: bool| {
            let old = self.0.read(register, SYSTEM, 1)?[0];
            self.system(register, if set { old | mask } else { old & !mask })
        };
        change(0x3001, high)?;
        change(0x3004, false)?;
        change(0x3003, true)
    }

    pub fn set_sample_rate(&self, rate: u32) -> io::Result<()> {
        let ratio = ratio(rate);
        self.demod(1, 0x9f, &((ratio >> 16) as u16).to_be_bytes())?;
        self.demod(1, 0xa1, &(ratio as u16).to_be_bytes())?;
        self.demod(1, 0x01, &[0x14])?;
        self.demod(1, 0x01, &[0x10])
    }

    /// Tells the chip where the signal comes from.
    pub fn set_input(&self, input: Input) -> io::Result<()> {
        let (hz, mixer, inputs, mirrored, path) = match input {
            Input::Intermediate(hz) => (hz, 0x1a, 0x4d, 1, 0x80),
            Input::Zero => (0, 0x1b, 0xcd, 0, 0x80),
            Input::Direct(hz) => (hz, 0x1a, 0x4d, 0, 0x90),
        };
        self.set_mixer(hz)?;
        self.demod(1, 0xb1, &[mixer])?;
        self.demod(0, 0x08, &[inputs])?;
        self.demod(1, 0x15, &[mirrored])?;
        self.demod(0, 0x06, &[path])
    }

    /// The frequency that the digital mixer brings to zero. Above half the clock it uses the mirror image of the signal
    /// below, which has the right orientation again.
    pub fn set_mixer(&self, hz: u64) -> io::Result<()> {
        let word = (-(((hz << 22) / CRYSTAL_HZ) as i64) & 0x3f_ffff) as u32;
        let [_, high, middle, low] = word.to_be_bytes();
        self.demod(1, 0x19, &[high])?;
        self.demod(1, 0x1a, &[middle])?;
        self.demod(1, 0x1b, &[low])
    }

    /// Lets the chip amplify weak signals after its filters.
    pub fn set_digital_gain(&self, on: bool) -> io::Result<()> {
        self.demod(0, 0x19, &[if on { 0x25 } else { 0x05 }])
    }
}

fn ratio(rate: u32) -> u32 {
    ((CRYSTAL_HZ << 22) / u64::from(rate)) as u32 & 0x0fff_fffc
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    /// A stick made of its registers. Tuner registers are kept as written.
    #[derive(Default)]
    pub struct FakeStick {
        pub address: u8,
        pub tuner: RefCell<HashMap<u8, u8>>,
        pub demod: RefCell<HashMap<(u8, u8), Vec<u8>>>,
        pub selected: Cell<u8>,
    }

    impl Bus for FakeStick {
        fn read(&self, value: u16, index: u16, length: u16) -> io::Result<Vec<u8>> {
            let mut answer = vec![0; length.into()];
            if index == I2C {
                if value != self.address.into() {
                    return Err(io::Error::other("no answer"));
                }
                for (i, byte) in answer.iter_mut().enumerate() {
                    let register = self.selected.get() + i as u8;
                    *byte = self.tuner.borrow().get(&register).copied().unwrap_or(0);
                }
            }
            Ok(answer)
        }

        fn write(&self, value: u16, index: u16, data: &[u8]) -> io::Result<()> {
            match index & !WRITE {
                I2C if value != self.address.into() => return Err(io::Error::other("no answer")),
                I2C => {
                    self.selected.set(data[0]);
                    if let Some(value) = data.get(1) {
                        self.tuner.borrow_mut().insert(data[0], *value);
                    }
                }
                page @ 0..=1 => {
                    let register = (page as u8, (value >> 8) as u8);
                    self.demod.borrow_mut().insert(register, data.to_vec());
                }
                _ => {}
            }
            Ok(())
        }
    }

    #[test]
    fn sets_rate_and_mixer() {
        let chip = Chip(FakeStick::default());
        chip.start().unwrap();
        chip.set_sample_rate(2_400_000).unwrap();
        chip.set_input(Input::Intermediate(3_600_000)).unwrap();
        let get = |page, register| chip.0.demod.borrow()[&(page, register)].clone();
        // 28.8 / 2.4 = 12, with 22 bits after the point.
        assert_eq!([get(1, 0x9f), get(1, 0xa1)].concat(), [0x03, 0, 0, 0]);
        // An eighth of the clock, negative, in 22 bits.
        assert_eq!(
            [get(1, 0x19), get(1, 0x1a), get(1, 0x1b)].concat(),
            [0x38, 0, 0]
        );
        chip.set_input(Input::Zero).unwrap();
        assert_eq!([get(1, 0x19), get(1, 0xb1)].concat(), [0, 0x1b]);
        for rate in [960_000, 1_920_000, 2_400_000] {
            assert_eq!(ratio(rate) as u64 * rate as u64, CRYSTAL_HZ << 22, "exact");
        }
    }
}
