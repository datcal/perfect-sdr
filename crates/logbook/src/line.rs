// SPDX-License-Identifier: MPL-2.0

//! A contact typed as one line while talking, such as `TA0ABC 57 59 Ali KN41 good antenna`.
//!
//! First comes what is the same for all that follows, if it changed: frequency and mode. Then the callsign, or several
//! with commas between. The rest is known by its look, so its order does not matter: reports, grid, name. What comes after
//! the name is the comment.

use crate::contact::is_time;

/// What a mode is called when it is typed.
const MODES: [&str; 18] = [
    "FM", "NFM", "AM", "SSB", "USB", "LSB", "CW", "FT8", "FT4", "RTTY", "SSTV", "PSK", "PSK31",
    "JS8", "DMR", "C4FM", "DSTAR", "FREEDV",
];

/// What was understood of a line. Whatever is missing is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub hz: Option<f64>,
    pub mode: String,
    /// Hours and minutes without anything between them.
    pub time: String,
    pub calls: Vec<String>,
    pub sent: String,
    pub received: String,
    pub name: String,
    pub grid: String,
    pub comment: String,
    /// The word that should have been a callsign.
    pub wrong: String,
}

impl Line {
    /// `known_name` is the name of somebody who was heard before, or empty. Then another word that is not marked as a name
    /// belongs to the comment.
    pub fn read(text: &str, known_name: impl Fn(&str) -> String) -> Self {
        let mut line = Self::default();
        let mut words = text.split_whitespace().peekable();
        while let Some(word) = words.peek() {
            if let Some(hz) = frequency(word) {
                line.hz = Some(hz);
            } else if let Some(mode) = mode(word) {
                line.mode = mode;
            } else if let Some(time) = time(word) {
                line.time = time;
            } else {
                break;
            }
            words.next();
        }
        // `A, B` and `A ,B` are the same as `A,B`.
        let mut more = true;
        while let Some(word) = words.next_if(|w| more || w.starts_with(',')) {
            for part in word.split(',').filter(|p| !p.is_empty()) {
                let call = part.to_uppercase();
                if !is_call(&call) {
                    line.wrong = part.into();
                    return line;
                }
                if !line.calls.contains(&call) {
                    line.calls.push(call);
                }
            }
            more = word.ends_with(',');
        }
        let known = line.calls.first().map_or(String::new(), |c| known_name(c));
        let known = known.to_lowercase();
        let mut comment: Vec<&str> = Vec::new();
        for word in words {
            if let Some(name) = word.strip_prefix('@').filter(|n| !n.is_empty()) {
                line.name = name.into();
            } else if line.grid.is_empty() && is_grid(word) {
                line.grid = word.to_uppercase();
            } else if !comment.is_empty() {
                comment.push(word);
            } else if line.received.is_empty() && is_report(word) {
                match line.sent.is_empty() {
                    true => line.sent = word.into(),
                    false => line.received = word.into(),
                }
            } else if line.name.is_empty()
                && word.chars().all(char::is_alphabetic)
                && (known.is_empty() || known == word.to_lowercase())
            {
                line.name = word.into();
            } else {
                comment.push(word);
            }
        }
        line.comment = comment.join(" ");
        line
    }
}

/// In capital letters, also from a Turkish keyboard, whose capital i has a dot that no callsign has.
pub fn capitals(text: &str) -> String {
    text.to_uppercase().replace('\u{130}', "I")
}

/// The same line with the callsigns, and what stands before them, in capital letters. Names stay as they are.
pub fn capital_calls(text: &str) -> String {
    let (mut result, mut settings, mut more) = (String::new(), true, true);
    let mut words = text.split_inclusive(char::is_whitespace);
    for word in words.by_ref() {
        let plain = word.trim();
        settings &= plain.is_empty()
            || frequency(plain).is_some()
            || mode(plain).is_some()
            || time(plain).is_some();
        if !settings && !plain.is_empty() {
            if !more && !plain.starts_with(',') {
                result.push_str(word);
                break;
            }
            more = plain.ends_with(',');
        }
        result.push_str(&capitals(word));
    }
    result.extend(words);
    result
}

/// In MHz with a point or a comma, or in kHz with at least five digits, because four digits are a time.
fn frequency(word: &str) -> Option<f64> {
    let plain = word.bytes().all(|b| b.is_ascii_digit());
    let number: f64 = match plain {
        true if word.len() >= 5 => word.parse::<f64>().ok()? * 1e3,
        true => return None,
        false if word.starts_with(|c: char| c.is_ascii_digit()) => {
            let digits = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
            if !word.chars().all(digits) {
                return None;
            }
            word.replace(',', ".").parse::<f64>().ok()? * 1e6
        }
        false => return None,
    };
    // To the hertz, so that 7.11 MHz are not a tiny bit less.
    let hz = number.round();
    (100e3..=250e9).contains(&hz).then_some(hz)
}

fn mode(word: &str) -> Option<String> {
    let word = word.to_uppercase();
    MODES.contains(&word.as_str()).then_some(word)
}

fn time(word: &str) -> Option<String> {
    let digits = match word.split_once(':') {
        Some((hours, minutes)) if minutes.len() == 2 => format!("{hours:0>2}{minutes}"),
        Some(_) => return None,
        None => word.into(),
    };
    (digits.len() == 4 && is_time(&digits)).then_some(digits)
}

/// Whether this can be a callsign: letters, digits and strokes, with at least one letter and one digit.
pub fn is_call(word: &str) -> bool {
    let has = |what: fn(&u8) -> bool| word.as_bytes().iter().any(&what);
    word.len() >= 3
        && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/')
        && has(u8::is_ascii_alphabetic)
        && has(u8::is_ascii_digit)
}

/// Such as `59`, `599`, `59+20` or `-12`.
fn is_report(word: &str) -> bool {
    let number = |t: &str| (1..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    if let Some(level) = word.strip_prefix(['+', '-']) {
        return number(level);
    }
    let (report, over) = match word.split_once('+') {
        Some((report, over)) => (report, Some(over)),
        None => (word, None),
    };
    let over = over.is_none_or(|o| number(o.trim_end_matches(['d', 'D', 'b', 'B'])));
    over && matches!(
        report.as_bytes(),
        [b'1'..=b'5', b'1'..=b'9'] | [b'1'..=b'5', b'1'..=b'9', b'1'..=b'9']
    )
}

/// Four, six or eight places, such as `JO40` or `KN41ab`.
fn is_grid(word: &str) -> bool {
    let pairs: Vec<&[u8]> = word.as_bytes().chunks(2).collect();
    let last = *b"R9X9";
    word.len().is_multiple_of(2)
        && (2..=4).contains(&pairs.len())
        && pairs.iter().zip(last).all(|(pair, last)| {
            let first = if last == b'9' { b'0' } else { b'A' };
            pair.iter()
                .all(|b| (first..=last).contains(&b.to_ascii_uppercase()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Line {
        Line::read(text, |call| match call {
            "Q9OLD" => "Jörg".into(),
            _ => String::new(),
        })
    }

    #[test]
    fn reads_what_is_typed_while_talking() {
        let line = read("q1abc 57 59 Ali kn41 nice signal 5 W");
        assert_eq!(line.calls, ["Q1ABC"]);
        assert_eq!((&*line.sent, &*line.received), ("57", "59"));
        assert_eq!((&*line.name, &*line.grid), ("Ali", "KN41"));
        assert_eq!(line.comment, "nice signal 5 W");
        // In another order, and with letters that are not in English.
        let line = read("q1abc/p Şükrü JO40ab 59+20 İzmir 59");
        assert_eq!(line.calls, ["Q1ABC/P"]);
        assert_eq!((&*line.name, &*line.grid), ("Şükrü", "JO40AB"));
        assert_eq!((&*line.sent, &*line.comment), ("59+20", "İzmir 59"));
        assert_eq!(read("Q1ABC 599 579").received, "579");
        assert_eq!(read("Q1ABC -12 +03").received, "+03");
    }

    #[test]
    fn a_known_person_needs_no_name() {
        let line = read("q9old portable");
        assert_eq!((&*line.name, &*line.comment), ("", "portable"));
        assert_eq!(read("q9old @Jo portable").name, "Jo");
        let line = read("q9old 57 jörg portable");
        assert_eq!((&*line.name, &*line.comment), ("jörg", "portable"));
    }

    #[test]
    fn several_callsigns_have_commas() {
        for text in [
            "q1abc,q2xyz 59",
            "q1abc, q2xyz 59",
            "q1abc ,q2xyz 59",
            "q1abc , q2xyz, 59",
        ] {
            let line = read(text);
            assert_eq!(line.calls[..2], ["Q1ABC", "Q2XYZ"], "{text}");
        }
        assert_eq!(read("q1abc, q2xyz 59").sent, "59");
        assert_eq!(read("q1abc,Q1ABC").calls.len(), 1);
    }

    #[test]
    fn what_stays_comes_first() {
        let line = read("145,500 fm");
        assert_eq!((line.hz, &*line.mode), (Some(145.5e6), "FM"));
        assert!(line.calls.is_empty() && line.wrong.is_empty());
        let line = read("7.11 lsb 14:32 q1abc");
        assert_eq!((line.hz, &*line.time), (Some(7.11e6), "1432"));
        assert_eq!(line.calls, ["Q1ABC"]);
        assert_eq!(read("14074 ft8").hz, Some(14.074e6));
        assert_eq!(read("905 q1abc").wrong, "905");
        assert_eq!(read("9:05 q1abc").time, "0905");
    }

    #[test]
    fn only_callsigns_get_capital_letters() {
        for (typed, shown) in [
            ("q1", "Q1"),
            ("ta1ıi", "TA1II"),
            ("ta1\u{130}", "TA1I"),
            ("q1abc 59 Ali good", "Q1ABC 59 Ali good"),
            (
                "145.5 fm q1abc, q2xyz  ,q3def ali",
                "145.5 FM Q1ABC, Q2XYZ  ,Q3DEF ali",
            ),
            ("14:32 q1abc ", "14:32 Q1ABC "),
            ("", ""),
        ] {
            assert_eq!(capital_calls(typed), shown);
        }
    }

    #[test]
    fn says_what_is_no_callsign() {
        for wrong in ["hello", "2560", "q1?bc", "é1abc", "59"] {
            let line = read(&format!("{wrong} 59"));
            assert_eq!((line.wrong.as_str(), line.calls.len()), (wrong, 0));
        }
        assert_eq!(read("  "), Line::default());
    }
}
