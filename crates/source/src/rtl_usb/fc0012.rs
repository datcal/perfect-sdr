// SPDX-License-Identifier: MPL-2.0

//! The Fitipower FC0012, in many cheap DVB-T sticks. It receives 22 to 948 MHz.
//!
//! It mixes the wanted frequency straight down to zero. Its oscillator runs at about 2.7 to 3.6 GHz (less below 28 MHz), held at a multiple of
//! half the crystal frequency, and is divided down by 4 to 96.
//!
//! There is no public data sheet. What the registers mean and which values work is known from existing free drivers. The
//! code here is written anew and not a translation of one of them.

use std::io;

use super::chip::{Bus, CRYSTAL_HZ, Chip};
use crate::Gain;

const ADDRESS: u8 = 0xc6;
const ID: u8 = 0xa1;
/// The oscillator moves in these steps, and in 32768ths of them.
const STEP_HZ: u64 = CRYSTAL_HZ / 2;
/// From here on the oscillator needs its upper range.
const UPPER_RANGE_HZ: u64 = 3_060_000_000;
const HIGHEST_OSCILLATOR_HZ: u64 = 3_560_000_000;

/// Gains in tenths of a dB with the values of [`AMPLIFIER`].
pub const GAINS: [i32; 5] = [-99, -40, 71, 179, 192];
const AMPLIFIERS: [u8; 5] = [0x02, 0x00, 0x08, 0x17, 0x10];

/// Registers 1 to 6 set the frequency.
const DIVIDER: u8 = 0x05;
const RANGE: u8 = 0x06;
const CALIBRATION: u8 = 0x0e;
const AMPLIFIER: u8 = 0x13;

/// 28.8 MHz crystal, output for both inputs of the RTL2832U, no signal to a second tuner, amplifier set by hand and
/// everything after it by the tuner.
const START: &[(u8, u8)] = &[
    (0x07, 0x20),
    (0x08, 0xff),
    (0x09, 0x6e),
    (0x0a, 0xb8),
    (0x0b, 0x82),
    (0x0c, 0xfe),
    (0x0d, 0x02),
    (0x0e, 0x00),
    (0x0f, 0x00),
    (0x10, 0x00),
    (0x11, 0x00),
    (0x12, 0x1f),
    (AMPLIFIER, 0x08),
    (0x14, 0x00),
    (0x15, 0x04),
];

/// Divider of the oscillator with its bits in the registers 5 and 6.
const DIVIDERS: [(u64, u8, u8); 10] = [
    (96, 0x82, 0),
    (64, 0x82, 2),
    (48, 0x42, 0),
    (32, 0x42, 2),
    (24, 0x22, 0),
    (16, 0x22, 2),
    (12, 0x12, 0),
    (8, 0x12, 2),
    (6, 0x0a, 0),
    (4, 0x0a, 2),
];

pub struct Fc0012;

impl Fc0012 {
    /// The tuner answers only after a reset, which hangs on pin 5 of the RTL2832U.
    pub fn find<B: Bus>(chip: &Chip<B>) -> io::Result<bool> {
        chip.pin(5, true)?;
        chip.pin(5, false)?;
        Ok(chip.read_tuner(ADDRESS, 0, 1).is_ok_and(|id| id[0] == ID))
    }

    pub fn start<B: Bus>(chip: &Chip<B>) -> io::Result<Self> {
        for &(register, value) in START {
            chip.write_tuner(ADDRESS, register, value)?;
        }
        Ok(Self)
    }

    pub fn set_gain<B: Bus>(&self, chip: &Chip<B>, gain: Gain) -> io::Result<()> {
        let step = match gain {
            // The tuner only controls what comes after the amplifier. The middle suits most antennas.
            Gain::Auto => 2,
            Gain::Step(step) => step.min(AMPLIFIERS.len() - 1),
        };
        chip.write_tuner(ADDRESS, AMPLIFIER, AMPLIFIERS[step])
    }

    pub fn tune<B: Bus>(&self, chip: &Chip<B>, hz: u64) -> io::Result<()> {
        let plan = plan(hz)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "frequency out of range"))?;
        // Pin 6 switches between the input filters below and above 300 MHz.
        chip.pin(6, hz > 300_000_000)?;
        let mut range = plan.range;
        for (register, value) in (1..).zip(plan.registers) {
            chip.write_tuner(ADDRESS, register, value)?;
        }
        // The control voltage of the oscillator is at its end if the other range would be better.
        let voltage = Self::calibrate(chip, range)?;
        let upper = range & 0x08 != 0;
        if (upper && voltage > 0x3c) || (!upper && voltage < 0x02) {
            range ^= 0x08;
            Self::calibrate(chip, range)?;
        }
        Ok(())
    }

    fn calibrate<B: Bus>(chip: &Chip<B>, range: u8) -> io::Result<u8> {
        chip.write_tuner(ADDRESS, RANGE, range)?;
        chip.write_tuner(ADDRESS, CALIBRATION, 0x80)?;
        chip.write_tuner(ADDRESS, CALIBRATION, 0x00)?;
        Ok(chip.read_tuner(ADDRESS, CALIBRATION, 1)?[0] & 0x3f)
    }
}

struct Plan {
    /// The registers 1 to [`DIVIDER`].
    registers: [u8; DIVIDER as usize],
    range: u8,
}

fn plan(hz: u64) -> Option<Plan> {
    if !(22_000_000..=948_600_000).contains(&hz) {
        return None;
    }
    let &(divider, low, high) = DIVIDERS
        .iter()
        .find(|d| hz * d.0 < HIGHEST_OSCILLATOR_HZ)
        .unwrap_or(&DIVIDERS[9]);
    let oscillator = hz * divider;
    let whole = (oscillator + STEP_HZ / 2) / STEP_HZ;
    let rest = oscillator as i64 - (whole * STEP_HZ) as i64;
    let fraction = (rest * 32768 / STEP_HZ as i64) as i16;
    // Counted in eights and ones, of which there must be at least two.
    let (mut eights, mut ones) = (whole / 8, whole % 8);
    if ones < 2 {
        (eights, ones) = (eights - 1, ones + 8);
    }
    if eights > 31 {
        (eights, ones) = (31, ones + 8 * (eights - 31));
    }
    let [fraction_high, fraction_low] = fraction.to_be_bytes();
    let upper = if oscillator >= UPPER_RANGE_HZ {
        0x08
    } else {
        0
    };
    Some(Plan {
        registers: [
            ones as u8,
            eights as u8,
            fraction_high,
            fraction_low,
            low | 0x05,
        ],
        // The narrowest filter, 6 MHz.
        range: 0x80 | 0x20 | high | upper,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rtl_usb::chip::tests::FakeStick;

    #[test]
    fn plans_every_frequency() {
        for hz in (22_000_000..=948_000_000).step_by(333_333) {
            let plan = plan(hz).expect("in range");
            let [ones, eights, high, low, _] = plan.registers.map(i64::from);
            assert!((2..=15).contains(&ones) && eights <= 31, "{hz}");
            let fraction = i64::from((high << 8 | low) as u16 as i16);
            let oscillator =
                (eights * 8 + ones) * STEP_HZ as i64 + fraction * STEP_HZ as i64 / 32768;
            assert!((2_100_000_000..3_800_000_000).contains(&oscillator), "{hz}");
            let divider = DIVIDERS
                .iter()
                .find(|d| (d.1 | 5, d.2) == (plan.registers[4], plan.range & 2))
                .unwrap()
                .0;
            assert!(
                (oscillator / divider as i64 - hz as i64).abs() < 200,
                "{hz}"
            );
        }
        assert!(plan(1_090_000_000).is_none());
    }

    #[test]
    fn changes_the_range_when_the_voltage_is_at_its_end() {
        let chip = Chip(FakeStick {
            address: ADDRESS,
            ..Default::default()
        });
        chip.0.tuner.borrow_mut().insert(0, ID);
        assert!(Fc0012::find(&chip).unwrap());
        let tuner = Fc0012::start(&chip).unwrap();
        // The fake answers with the zero that was written last, so the lower range counts as at its end.
        tuner.tune(&chip, 100_000_000).unwrap();
        let range = |hz| plan(hz).unwrap().range & 0x08;
        assert_eq!(range(90_000_000), 0);
        assert_eq!(chip.0.tuner.borrow()[&RANGE] & 0x08, 0x08);
    }
}
