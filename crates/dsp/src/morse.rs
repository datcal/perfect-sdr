// SPDX-License-Identifier: MPL-2.0

//! Text to Morse code (ITU-R M.1677-1).

use std::f32::consts::PI;

use crate::AUDIO_RATE;

const CODES: [(char, &str); 49] = [
    ('A', ".-"),
    ('B', "-..."),
    ('C', "-.-."),
    ('D', "-.."),
    ('E', "."),
    ('F', "..-."),
    ('G', "--."),
    ('H', "...."),
    ('I', ".."),
    ('J', ".---"),
    ('K', "-.-"),
    ('L', ".-.."),
    ('M', "--"),
    ('N', "-."),
    ('O', "---"),
    ('P', ".--."),
    ('Q', "--.-"),
    ('R', ".-."),
    ('S', "..."),
    ('T', "-"),
    ('U', "..-"),
    ('V', "...-"),
    ('W', ".--"),
    ('X', "-..-"),
    ('Y', "-.--"),
    ('Z', "--.."),
    ('0', "-----"),
    ('1', ".----"),
    ('2', "..---"),
    ('3', "...--"),
    ('4', "....-"),
    ('5', "....."),
    ('6', "-...."),
    ('7', "--..."),
    ('8', "---.."),
    ('9', "----."),
    ('.', ".-.-.-"),
    (',', "--..--"),
    ('?', "..--.."),
    ('/', "-..-."),
    ('=', "-...-"),
    ('+', ".-.-."),
    ('-', "-....-"),
    (':', "---..."),
    ('(', "-.--."),
    (')', "-.--.-"),
    ('\'', ".----."),
    ('"', ".-..-."),
    ('@', ".--.-."),
];

/// How long the key takes to go down or up, in seconds. Faster would click beside the signal.
const EDGE: f32 = 0.005;

/// How far the key is down, from 0 to 1, for every sample at [`AUDIO_RATE`]. `speed` is in words per minute. Signs without
/// a code are left out. Empty if nothing is left.
pub fn key(text: &str, speed: f32) -> Vec<f32> {
    let dot = (AUDIO_RATE as f32 * 1.2 / speed.clamp(5.0, 60.0)) as usize;
    let mut down: Vec<(usize, bool)> = Vec::new();
    for word in text.split_whitespace() {
        let signs = word.chars().filter_map(|c| {
            let c = c.to_ascii_uppercase();
            CODES.iter().find(|code| code.0 == c).map(|code| code.1)
        });
        let mut any = false;
        for sign in signs {
            for part in sign.bytes() {
                down.push((if part == b'-' { 3 } else { 1 }, true));
                down.push((1, false));
            }
            // With the pause after the last part it is three.
            down.push((2, false));
            any = true;
        }
        if any {
            down.push((4, false));
        }
    }
    let step = 1.0 / (EDGE * AUDIO_RATE as f32);
    let mut place = 0.0f32;
    let mut key = Vec::new();
    for (length, is_down) in down {
        for _ in 0..length * dot {
            let change = if is_down { step } else { -step };
            place = (place + change).clamp(0.0, 1.0);
            key.push(0.5 - 0.5 * (PI * place).cos());
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_time() {
        // PARIS with the pause after it is 50 dots, the measure of the speed.
        for speed in [12.0, 20.0, 25.0] {
            let seconds = key("paris", speed).len() as f32 / AUDIO_RATE as f32;
            assert!((seconds - 60.0 / speed).abs() < 0.01, "{seconds}");
        }
        let key = key("E", 12.0);
        let down = key.iter().filter(|k| **k > 0.5).count() as f32 / AUDIO_RATE as f32;
        assert!((down - 0.1).abs() < 0.001, "{down}");
        let jump = key.windows(2).map(|w| (w[1] - w[0]).abs());
        assert!(jump.fold(0.0, f32::max) < 0.01, "it clicks");
    }

    #[test]
    fn leaves_out_what_has_no_code() {
        assert!(key("  \u{e7} % ", 20.0).is_empty());
        assert_eq!(key("a%b", 20.0), key("AB", 20.0));
        let mut signs: Vec<_> = CODES.iter().map(|c| c.1).collect();
        signs.sort_unstable();
        signs.dedup();
        assert_eq!(signs.len(), CODES.len());
    }
}
