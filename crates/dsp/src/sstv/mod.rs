// SPDX-License-Identifier: MPL-2.0

//! Slow scan television: pictures sent as sound.
//!
//! The brightness of a point is a tone from 1500 Hz (black) to 2300 Hz (white), and every line has a pulse of 1200 Hz.
//! A header before the picture says in which [`Mode`] it is sent. The timings are those of "Proposal for SSTV Mode
//! Specifications" by JL Barber, N7CXI, presented at the Dayton SSTV forum in 2000.

mod decoder;
mod header;
mod line;
pub mod test_signal;

pub use decoder::{Decoder, Picture};

/// Tones in Hz.
const SYNC: f64 = 1200.0;
const BLACK: f64 = 1500.0;
const LEADER: f64 = 1900.0;
const WHITE: f64 = 2300.0;

/// How a picture is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Robot36,
    Robot72,
    Martin1,
    Martin2,
    Scottie1,
    Scottie2,
    ScottieDx,
    Pd50,
    Pd90,
    Pd120,
    Pd160,
    Pd180,
    Pd240,
    Pd290,
    PasokonP3,
    PasokonP5,
    PasokonP7,
    WraaseSc2120,
    WraaseSc2180,
}

/// A color of a line: where it starts and how long it takes, in ms.
#[derive(Clone, Copy, Debug)]
struct Scan {
    start: f64,
    length: f64,
}

const fn scan(start: f64, length: f64) -> Scan {
    Scan { start, length }
}

/// What a line consists of.
#[derive(Clone, Copy, Debug)]
enum Colors {
    /// Red, green and blue.
    Rgb([Scan; 3]),
    /// Brightness and one of two color differences, in turns. The tone at `kind` says which one.
    Alternating {
        bright: Scan,
        difference: Scan,
        kind: Scan,
    },
    /// Brightness, red difference and blue difference.
    Differences([Scan; 3]),
    /// Two rows with a brightness each, the first and the last, that share the color differences between them.
    Pair([Scan; 4]),
}

/// The timing of a mode, in ms.
#[derive(Clone, Copy, Debug)]
struct Timing {
    /// Number of the mode in the header.
    code: u8,
    width: usize,
    height: usize,
    line: f64,
    /// The pulse in every line.
    sync: Scan,
    /// Between the header and the first line.
    before: f64,
    colors: Colors,
}

impl Mode {
    pub const ALL: [Mode; 19] = [
        Mode::Robot36,
        Mode::Robot72,
        Mode::Martin1,
        Mode::Martin2,
        Mode::Scottie1,
        Mode::Scottie2,
        Mode::ScottieDx,
        Mode::Pd50,
        Mode::Pd90,
        Mode::Pd120,
        Mode::Pd160,
        Mode::Pd180,
        Mode::Pd240,
        Mode::Pd290,
        Mode::PasokonP3,
        Mode::PasokonP5,
        Mode::PasokonP7,
        Mode::WraaseSc2120,
        Mode::WraaseSc2180,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Robot36 => "Robot 36",
            Mode::Robot72 => "Robot 72",
            Mode::Martin1 => "Martin 1",
            Mode::Martin2 => "Martin 2",
            Mode::Scottie1 => "Scottie 1",
            Mode::Scottie2 => "Scottie 2",
            Mode::ScottieDx => "Scottie DX",
            Mode::Pd50 => "PD50",
            Mode::Pd90 => "PD90",
            Mode::Pd120 => "PD120",
            Mode::Pd160 => "PD160",
            Mode::Pd180 => "PD180",
            Mode::Pd240 => "PD240",
            Mode::Pd290 => "PD290",
            Mode::PasokonP3 => "Pasokon P3",
            Mode::PasokonP5 => "Pasokon P5",
            Mode::PasokonP7 => "Pasokon P7",
            Mode::WraaseSc2120 => "Wraase SC2-120",
            Mode::WraaseSc2180 => "Wraase SC2-180",
        }
    }

    /// Width and height of the picture.
    pub fn size(self) -> (usize, usize) {
        let timing = self.timing();
        (timing.width, timing.height)
    }

    /// How long the whole picture takes, without the header.
    pub fn seconds(self) -> f64 {
        let timing = self.timing();
        (timing.before + timing.line * timing.lines() as f64) / 1e3
    }

    fn from_code(code: u8) -> Option<Self> {
        Mode::ALL.into_iter().find(|m| m.timing().code == code)
    }

    fn timing(self) -> Timing {
        match self {
            Mode::Robot36 => Timing {
                code: 8,
                width: 320,
                height: 240,
                line: 150.0,
                sync: scan(0.0, 9.0),
                before: 0.0,
                colors: Colors::Alternating {
                    bright: scan(12.0, 88.0),
                    kind: scan(100.0, 4.5),
                    difference: scan(106.0, 44.0),
                },
            },
            Mode::Robot72 => Timing {
                code: 12,
                width: 320,
                height: 240,
                line: 300.0,
                sync: scan(0.0, 9.0),
                before: 0.0,
                colors: Colors::Differences([
                    scan(12.0, 138.0),
                    scan(156.0, 69.0),
                    scan(231.0, 69.0),
                ]),
            },
            Mode::Martin1 => martin(44, 146.432),
            Mode::Martin2 => martin(40, 73.216),
            Mode::Scottie1 => scottie(60, 138.24),
            Mode::Scottie2 => scottie(56, 88.064),
            Mode::ScottieDx => scottie(76, 345.6),
            Mode::Pd50 => pd(93, (320, 256), 91.52),
            Mode::Pd90 => pd(99, (320, 256), 170.24),
            Mode::Pd120 => pd(95, (640, 496), 121.6),
            Mode::Pd160 => pd(98, (512, 400), 195.584),
            Mode::Pd180 => pd(96, (640, 496), 183.04),
            Mode::Pd240 => pd(97, (640, 496), 244.48),
            Mode::Pd290 => pd(94, (800, 616), 228.8),
            Mode::PasokonP3 => pasokon(113, 4800.0),
            Mode::PasokonP5 => pasokon(114, 3200.0),
            Mode::PasokonP7 => pasokon(115, 2400.0),
            Mode::WraaseSc2120 => wraase(63, 156.5),
            Mode::WraaseSc2180 => wraase(55, 235.0),
        }
    }
}

impl Timing {
    /// Rows of the picture in one line of the signal.
    fn rows(&self) -> usize {
        match self.colors {
            Colors::Pair(_) => 2,
            _ => 1,
        }
    }

    fn lines(&self) -> usize {
        self.height / self.rows()
    }

    /// Time between two points of the picture.
    fn point(&self) -> f64 {
        let bright = match self.colors {
            Colors::Rgb([x, ..])
            | Colors::Differences([x, ..])
            | Colors::Pair([x, ..])
            | Colors::Alternating { bright: x, .. } => x,
        };
        bright.length / self.width as f64
    }
}

/// Green, blue and red after the pulse, with gaps between them.
const fn martin(code: u8, color: f64) -> Timing {
    const PULSE: f64 = 4.862;
    const GAP: f64 = 0.572;
    let step = color + GAP;
    let green = PULSE + GAP;
    Timing {
        code,
        width: 320,
        height: 256,
        line: green + 3.0 * step,
        sync: scan(0.0, PULSE),
        before: 0.0,
        colors: Colors::Rgb([
            scan(green + 2.0 * step, color),
            scan(green, color),
            scan(green + step, color),
        ]),
    }
}

/// Green, blue, the pulse and red. An extra pulse comes before the first line.
const fn scottie(code: u8, color: f64) -> Timing {
    const PULSE: f64 = 9.0;
    const GAP: f64 = 1.5;
    let pulse = 2.0 * (GAP + color);
    let red = pulse + PULSE + GAP;
    Timing {
        code,
        width: 320,
        height: 256,
        line: red + color,
        sync: scan(pulse, PULSE),
        before: PULSE,
        colors: Colors::Rgb([
            scan(red, color),
            scan(GAP, color),
            scan(2.0 * GAP + color, color),
        ]),
    }
}

const fn pd(code: u8, (width, height): (usize, usize), color: f64) -> Timing {
    const PULSE: f64 = 20.0;
    let first = PULSE + 2.08;
    Timing {
        code,
        width,
        height,
        line: first + 4.0 * color,
        sync: scan(0.0, PULSE),
        before: 0.0,
        colors: Colors::Pair([
            scan(first, color),
            scan(first + color, color),
            scan(first + 2.0 * color, color),
            scan(first + 3.0 * color, color),
        ]),
    }
}

/// Everything is a multiple of the time of one point.
const fn pasokon(code: u8, points_per_second: f64) -> Timing {
    let point = 1000.0 / points_per_second;
    let (pulse, gap, color) = (25.0 * point, 5.0 * point, 640.0 * point);
    let step = color + gap;
    let first = pulse + gap;
    Timing {
        code,
        width: 640,
        height: 496,
        line: first + 3.0 * step,
        sync: scan(0.0, pulse),
        before: 0.0,
        colors: Colors::Rgb([
            scan(first, color),
            scan(first + step, color),
            scan(first + 2.0 * step, color),
        ]),
    }
}

const fn wraase(code: u8, color: f64) -> Timing {
    const PULSE: f64 = 5.5225;
    let first = PULSE + 0.5;
    Timing {
        code,
        width: 320,
        height: 256,
        line: first + 3.0 * color,
        sync: scan(0.0, PULSE),
        before: 0.0,
        colors: Colors::Rgb([
            scan(first, color),
            scan(first + color, color),
            scan(first + 2.0 * color, color),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_take_as_long_as_published() {
        for (mode, line, seconds) in [
            (Mode::Robot36, 150.0, 36.0),
            (Mode::Robot72, 300.0, 72.0),
            (Mode::Martin1, 446.446, 114.29),
            (Mode::Martin2, 226.798, 58.06),
            (Mode::Scottie1, 428.22, 109.63),
            (Mode::Scottie2, 277.692, 71.1),
            (Mode::ScottieDx, 1050.3, 268.89),
            (Mode::Pd50, 388.16, 49.68),
            (Mode::Pd90, 703.04, 89.99),
            (Mode::Pd120, 508.48, 126.1),
            (Mode::Pd160, 804.416, 160.88),
            (Mode::Pd180, 754.24, 187.05),
            (Mode::Pd240, 1000.0, 248.0),
            (Mode::Pd290, 937.28, 288.68),
            (Mode::PasokonP3, 409.375, 203.05),
            (Mode::PasokonP5, 614.0625, 304.58),
            (Mode::PasokonP7, 818.75, 406.1),
            (Mode::WraaseSc2120, 475.5225, 121.73),
            (Mode::WraaseSc2180, 711.0225, 182.02),
        ] {
            let timing = mode.timing();
            assert!((timing.line - line).abs() < 1e-3, "{mode:?}: {timing:?}");
            assert!(
                (mode.seconds() - seconds).abs() < 0.02,
                "{mode:?}: {}",
                mode.seconds()
            );
            assert_eq!(Mode::from_code(timing.code), Some(mode));
        }
    }
}
