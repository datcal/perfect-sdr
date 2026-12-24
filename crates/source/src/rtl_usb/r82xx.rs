// SPDX-License-Identifier: Apache-2.0
// Copyright 2013 Google Inc., 2024 Jacobo Tarrio Barreiro, and the authors of rtlsdr-nusb.
// Changed for Perfect SDR: rewritten without async, only for the R820T and its successors.

//! The Rafael Micro R820T, R820T2 and R860, for example in the RTL-SDR v3. Adapted from rtlsdr-nusb.

use std::io;

use super::chip::{Bus, CRYSTAL_HZ, Chip};
use crate::Gain;

const ADDRESS: u8 = 0x34;
/// The tuner puts the wanted frequency here.
pub const INTERMEDIATE_HZ: u64 = 3_570_000;

/// The first register that can be written.
const FIRST: u8 = 5;
const INITIAL: [u8; 27] = [
    0x83, 0x32, 0x75, 0xc0, 0x40, 0xd6, 0x6c, 0xf5, 0x63, 0x75, 0x68, 0x6c, 0x83, 0x80, 0x00, 0x0f,
    0x00, 0xc0, 0x30, 0x48, 0xcc, 0x60, 0x00, 0x54, 0xae, 0x4a, 0xc0,
];

/// Register, value and the bits it changes.
type Change = (u8, u8, u8);

const BEFORE_CALIBRATION: &[Change] = &[(0x0c, 0x00, 0x0f), (0x13, 0x31, 0x3f), (0x1d, 0x00, 0x38)];
const AFTER_CALIBRATION: &[Change] = &[
    (0x0b, 0x6b, 0xef),
    (0x07, 0x00, 0x80),
    (0x06, 0x10, 0x30),
    (0x1e, 0x40, 0x60),
    (0x05, 0x00, 0x80),
    (0x1f, 0x00, 0x80),
    (0x0f, 0x00, 0x80),
    (0x19, 0x60, 0x60),
    (0x1d, 0xe5, 0xc7),
    (0x1c, 0x24, 0xf8),
    (0x0d, 0x53, 0xff),
    (0x0e, 0x75, 0xff),
    (0x05, 0x00, 0x60),
    (0x06, 0x00, 0x08),
    (0x11, 0x38, 0x08),
    (0x17, 0x30, 0x30),
    (0x0a, 0x40, 0x60),
    (0x1d, 0x00, 0x38),
    (0x1c, 0x00, 0x04),
    (0x06, 0x00, 0x40),
    (0x1a, 0x30, 0x30),
    (0x1d, 0x18, 0x38),
    (0x1c, 0x24, 0x04),
    (0x1e, 0x0d, 0x1f),
    (0x1a, 0x20, 0x30),
];
const SLEEP: &[Change] = &[
    (0x06, 0xb1, 0xff),
    (0x05, 0xb3, 0xff),
    (0x07, 0x3a, 0xff),
    (0x08, 0x40, 0xff),
    (0x09, 0xc0, 0xff),
    (0x0a, 0x3a, 0xff),
    (0x0c, 0x35, 0xff),
    (0x0f, 0x68, 0xff),
    (0x11, 0x03, 0xff),
    (0x17, 0xf4, 0xff),
    (0x19, 0x0c, 0xff),
];

/// Input filters: from this frequency on, the values of the registers 0x17, 0x1a and 0x1b.
const FILTERS: &[(u64, u8, u8, u8)] = &[
    (0, 0x08, 0x02, 0xdf),
    (50_000_000, 0x08, 0x02, 0xbe),
    (55_000_000, 0x08, 0x02, 0x8b),
    (60_000_000, 0x08, 0x02, 0x7b),
    (65_000_000, 0x08, 0x02, 0x69),
    (70_000_000, 0x08, 0x02, 0x58),
    (75_000_000, 0x00, 0x02, 0x44),
    (90_000_000, 0x00, 0x02, 0x34),
    (110_000_000, 0x00, 0x02, 0x24),
    (140_000_000, 0x00, 0x02, 0x14),
    (180_000_000, 0x00, 0x02, 0x13),
    (250_000_000, 0x00, 0x02, 0x11),
    (280_000_000, 0x00, 0x02, 0x00),
    (310_000_000, 0x00, 0x41, 0x00),
    (588_000_000, 0x00, 0x40, 0x00),
];

pub struct R82xx {
    /// What was written: reading gives only the first few registers.
    registers: [u8; 27],
}

impl R82xx {
    pub fn find<B: Bus>(chip: &Chip<B>) -> bool {
        chip.read_tuner(ADDRESS, 0, 1).is_ok_and(|id| id[0] == 0x69)
    }

    pub fn start<B: Bus>(chip: &Chip<B>) -> io::Result<Self> {
        let mut tuner = Self { registers: INITIAL };
        for (register, value) in (FIRST..).zip(INITIAL) {
            chip.write_tuner(ADDRESS, register, value)?;
        }
        tuner.change(chip, BEFORE_CALIBRATION)?;
        let filter = tuner.calibrate(chip)?;
        tuner.change(chip, &[(0x0a, 0x10 | filter, 0x1f)])?;
        tuner.change(chip, AFTER_CALIBRATION)?;
        Ok(tuner)
    }

    pub fn sleep<B: Bus>(&mut self, chip: &Chip<B>) -> io::Result<()> {
        self.change(chip, SLEEP)
    }

    pub fn set_gain<B: Bus>(
        &mut self,
        chip: &Chip<B>,
        gain: Gain,
        gains: &[i32],
    ) -> io::Result<()> {
        match gain {
            Gain::Auto => self.change(
                chip,
                &[(0x05, 0, 0x10), (0x07, 0x10, 0x10), (0x0c, 0x0b, 0x9f)],
            ),
            Gain::Step(step) => {
                let (amplifier, mixer) = steps(gains.get(step).or(gains.last()).map_or(0, |g| *g));
                self.change(
                    chip,
                    &[
                        (0x05, 0x10 | amplifier, 0x1f),
                        (0x07, mixer, 0x1f),
                        (0x0c, 0x08, 0x9f),
                    ],
                )
            }
        }
    }

    pub fn tune<B: Bus>(&mut self, chip: &Chip<B>, hz: u64) -> io::Result<()> {
        let oscillator = hz + INTERMEDIATE_HZ;
        let filter = FILTERS.iter().rev().find(|f| f.0 <= oscillator);
        let &(_, drain, input, corner) = filter.expect("starts at zero");
        self.change(
            chip,
            &[
                (0x17, drain, 0x08),
                (0x1a, input, 0xc3),
                (0x1b, corner, 0xff),
                (0x10, 0, 0x0b),
                (0x08, 0, 0x3f),
                (0x09, 0, 0x3f),
            ],
        )?;
        self.set_oscillator(chip, oscillator)
    }

    /// Lets the tuner measure its own filter.
    fn calibrate<B: Bus>(&mut self, chip: &Chip<B>) -> io::Result<u8> {
        for _ in 0..2 {
            self.change(chip, &[(0x0b, 0x60, 0x60), (0x0f, 4, 4), (0x10, 0, 3)])?;
            self.set_oscillator(chip, 56_000_000)?;
            self.change(chip, &[(0x0b, 0x10, 0x10), (0x0b, 0, 0x10), (0x0f, 0, 4)])?;
            let code = Self::read(chip, 5)?[4] & 0x0f;
            if code != 0 && code != 15 {
                return Ok(code);
            }
        }
        Ok(0)
    }

    fn set_oscillator<B: Bus>(&mut self, chip: &Chip<B>, hz: u64) -> io::Result<()> {
        self.change(
            chip,
            &[(0x10, 0, 0x10), (0x1a, 0, 0x0c), (0x12, 0x80, 0xe0)],
        )?;
        let fine = Self::read(chip, 5)?[4] >> 4 & 3;
        let plan = plan(hz, fine)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "frequency out of range"))?;
        self.change(
            chip,
            &[
                (0x10, plan.divider << 5, 0xe0),
                (0x14, plan.integer, 0xff),
                (0x12, if plan.fraction == 0 { 8 } else { 0 }, 8),
                (0x16, (plan.fraction >> 8) as u8, 0xff),
                (0x15, plan.fraction as u8, 0xff),
            ],
        )?;
        for more_current in [true, false] {
            if Self::read(chip, 3)?[2] & 0x40 != 0 {
                return self.change(chip, &[(0x1a, 8, 8)]);
            }
            if more_current {
                self.change(chip, &[(0x12, 0x60, 0xe0)])?;
            }
        }
        Err(io::Error::other("the tuner does not settle"))
    }

    /// The tuner sends its bits in reverse order when it is read.
    fn read<B: Bus>(chip: &Chip<B>, count: u16) -> io::Result<Vec<u8>> {
        let bytes = chip.read_tuner(ADDRESS, 0, count)?;
        Ok(bytes.into_iter().map(u8::reverse_bits).collect())
    }

    fn change<B: Bus>(&mut self, chip: &Chip<B>, changes: &[Change]) -> io::Result<()> {
        for &(register, value, mask) in changes {
            let kept = &mut self.registers[usize::from(register - FIRST)];
            let new = *kept & !mask | value & mask;
            chip.write_tuner(ADDRESS, register, new)?;
            *kept = new;
        }
        Ok(())
    }
}

/// Splits a gain in tenths of a dB between amplifier and mixer, whose steps are about 2.3 and 1.2 dB.
fn steps(gain: i32) -> (u8, u8) {
    let mixer = (gain / 35).clamp(0, 15);
    let more = i32::from(mixer < 15 && gain - mixer * 35 >= 23);
    ((mixer + more) as u8, mixer as u8)
}

struct Plan {
    divider: u8,
    integer: u8,
    fraction: u16,
}

/// The oscillator runs at up to 1.77 GHz and is divided down. `fine` is what the tuner says about the divider.
fn plan(hz: u64, fine: u8) -> Option<Plan> {
    if !(20_000_000..=1_770_000_000).contains(&hz) {
        return None;
    }
    let halvings = (1_770_000_000 / hz).ilog2().min(6);
    let divider = match fine {
        0 | 1 => halvings as u8 + 1,
        2 => halvings as u8,
        _ => (halvings as u8).checked_sub(1)?,
    };
    let (oscillator, step) = (hz << (halvings + 1), 2 * CRYSTAL_HZ);
    let whole = oscillator / step;
    if !(13..=63).contains(&whole) {
        return None;
    }
    let part = whole - 13;
    Some(Plan {
        divider,
        integer: (part / 4 + ((part % 4) << 6)) as u8,
        fraction: ((oscillator % step) * 65536 / step) as u16,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_every_frequency() {
        for hz in (24_000_000 + INTERMEDIATE_HZ..=1_766_000_000 + INTERMEDIATE_HZ).step_by(777_777)
        {
            let plan = plan(hz, 2).expect("in range");
            // Undo what the tuner does with the values.
            let whole = 13 + u64::from(plan.integer & 0x3f) * 4 + u64::from(plan.integer >> 6);
            let parts = whole * 65536 + u64::from(plan.fraction);
            let got = (2 * CRYSTAL_HZ * parts / 65536) >> (plan.divider + 1);
            assert!(hz.abs_diff(got) < 500, "{hz} {got}");
        }
        assert!(plan(5_000_000, 2).is_none());
    }

    #[test]
    fn splits_the_gain() {
        assert_eq!(steps(0), (0, 0));
        assert_eq!(steps(23), (1, 0));
        assert_eq!(steps(35), (1, 1));
        assert_eq!(steps(496), (14, 14));
    }
}
