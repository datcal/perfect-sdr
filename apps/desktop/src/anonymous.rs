// SPDX-License-Identifier: MPL-2.0

//! Takes everything out of an error that could say who the person is, where they are or what they own.
//!
//! The log is cleaned of what the app knows to be private. Reports leave the device, so here everything goes that only
//! looks like it: quoted texts, files, addresses, callsigns, locators, long numbers. Rather too much than too little.

/// Servers that everybody's app talks to, so that their names say nothing about the person.
const PUBLIC: [&str; 8] = [
    "celestrak.org",
    "satnogs.org",
    "noaa.gov",
    "wspr.live",
    "github.com",
    "githubusercontent.com",
    "google.com",
    "googleapis.com",
];

/// Parts of radios and kinds of sound that look like callsigns.
const HARMLESS: [&str; 6] = ["R820T", "R828D", "S16LE", "S24LE", "S32LE", "F32LE"];

/// What the compiler puts between quotes.
const CODE: [&str; 4] = ["None", "Some", "Ok", "Err"];

const PUNCTUATION: &[char] = &[
    '.', ',', ';', ':', '!', '?', '(', ')', '[', ']', '{', '}', '<', '>', '|', '+', '-', '\'',
];

pub fn anonymous(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|line| match is_code(line) {
            true => without_folders(line),
            false => words(&without_quoted(line)),
        })
        .collect();
    lines.join("\n")
}

/// A line of the list of functions that led to a crash: `12: app::run` or `at src/main.rs:3:5`.
fn is_code(line: &str) -> bool {
    let line = line.trim_start();
    if let Some(place) = line.strip_prefix("at ") {
        let place = place.split(" in the thread ").next().unwrap_or_default();
        let mut parts = place.rsplit(':');
        let is_number = |part: Option<&str>| part.is_some_and(|p| p.parse::<u32>().is_ok());
        return is_number(parts.next())
            && is_number(parts.next())
            && parts.next().is_some_and(|file| file.ends_with(".rs"));
    }
    let Some((number, name)) = line.split_once(": ") else {
        return false;
    };
    number.parse::<u32>().is_ok() && (name.contains("::") || !name.trim().contains(' '))
}

/// Only the end of a path to the source code, because the folders before can have the name of who built it.
fn without_folders(line: &str) -> String {
    let start = line.len() - line.trim_start().len();
    match line[start..].strip_prefix("at ") {
        Some(place) => {
            let parts: Vec<&str> = place.split(['/', '\\']).collect();
            let end = &parts[parts.len().saturating_sub(4)..];
            format!("{}at {}", &line[..start], end.join("/"))
        }
        None => line.into(),
    }
}

/// Texts between quotes are names or pieces of what the person has written.
fn without_quoted(line: &str) -> String {
    let mut result = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(['`', '"', '“', '\'']) {
        let quote = rest[at..].chars().next().unwrap_or('"');
        let (before, inside) = (&rest[..at], &rest[at + quote.len_utf8()..]);
        result += before;
        // An apostrophe inside of a word is none.
        if quote == '\'' && before.ends_with(char::is_alphanumeric) {
            result.push(quote);
            rest = inside;
            continue;
        }
        let end = if quote == '“' { '”' } else { quote };
        let (text, after) = inside.split_once(end).unwrap_or((inside, ""));
        let is_code = CODE.contains(&text) || text.contains("::") && !text.contains(' ');
        result += if is_code { text } else { "(text)" };
        rest = after;
    }
    result + rest
}

fn words(line: &str) -> String {
    let mut result = String::new();
    // A file can have spaces in its name, so it goes on up to the next sign that ends it.
    let mut in_path = false;
    for part in line.split_inclusive(char::is_whitespace) {
        let word = part.trim_end();
        let space = &part[word.len()..];
        let ends = word.ends_with([':', ',', ';', ')']);
        if in_path {
            if ends {
                result.truncate(result.trim_end().len());
                result.extend(word.chars().last());
                result += space;
                in_path = false;
            }
            continue;
        }
        if begins_path(word.trim_start_matches(['(', '[', '<'])) {
            result += "(path)";
            match ends {
                true => {
                    result.extend(word.chars().last());
                    result += space;
                }
                false => {
                    result.push(' ');
                    in_path = true;
                }
            }
            continue;
        }
        result += &match word.contains("://") {
            true => one(word),
            false => word.split('=').map(one).collect::<Vec<_>>().join("="),
        };
        result += space;
    }
    result.trim_end().into()
}

fn begins_path(word: &str) -> bool {
    let mut letters = word.chars();
    let drive = letters.next().is_some_and(|c| c.is_ascii_alphabetic())
        && letters.next() == Some(':')
        && matches!(letters.next(), Some('\\' | '/'));
    drive && !word.contains("://")
        || word.len() > 1 && word.starts_with(['/', '~', '\\'])
        || word.starts_with("file:")
}

/// A word with the signs around it.
fn one(word: &str) -> String {
    let core = word.trim_matches(PUNCTUATION);
    let Some(at) = word.find(core).filter(|_| !core.is_empty()) else {
        return word.into();
    };
    match instead(core) {
        Some(instead) => format!("{}{instead}{}", &word[..at], &word[at + core.len()..]),
        None => word.into(),
    }
}

/// What stands in the report instead of this word, if it must not be there.
fn instead(word: &str) -> Option<String> {
    let is = |text: &str| Some(text.to_string());
    // Something was taken out here before.
    if word == "text" || word.starts_with('#') {
        return None;
    }
    if let Some((scheme, rest)) = word.split_once("://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return Some(match is_public(host) {
            true => format!("{scheme}://{host}"),
            false => "(address)".into(),
        });
    }
    let hexadecimal = |more: &str| {
        word.chars()
            .all(|c| c.is_ascii_hexdigit() || more.contains(c))
    };
    if word.contains('@') || word.matches(':').count() > 1 && hexadecimal(":.[]%") {
        return is("(address)");
    }
    if word.contains(['/', '\\']) {
        return is("(path)");
    }
    let known = ["USER", "LOGNAME", "USERNAME"].map(std::env::var);
    if known.iter().flatten().any(|n| n.eq_ignore_ascii_case(word)) {
        return is("(user)");
    }
    let name = word.split(':').next().unwrap_or_default();
    let dots = name.matches('.').count();
    if dots > 0 {
        return match (name.starts_with(|c: char| c.is_ascii_digit()), dots) {
            // A frequency, or half of a position.
            (true, 1) => is("#.#"),
            // The number of a version.
            (true, 2) => None,
            (true, _) => is("(address)"),
            _ if is_public(name) => None,
            _ => is("(name)"),
        };
    }
    if word.len() >= 6 && word.chars().all(|c| c.is_ascii_digit()) {
        return is("#");
    }
    if word.len() >= 12 && hexadecimal("-") && word.contains(|c: char| c.is_ascii_digit()) {
        return is("(id)");
    }
    if is_locator(name) {
        return is("(place)");
    }
    is_callsign(name).then(|| "(callsign)".into())
}

fn is_public(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    PUBLIC.iter().any(|p| {
        host.strip_suffix(p)
            .is_some_and(|before| before.is_empty() || before.ends_with('.'))
    })
}

/// Such as JO62 or JO62qm.
fn is_locator(word: &str) -> bool {
    let word = word.to_ascii_uppercase();
    [4, 6, 8].contains(&word.len())
        && word.bytes().enumerate().all(|(i, c)| match i {
            0 | 1 => (b'A'..=b'R').contains(&c),
            4 | 5 => (b'A'..=b'X').contains(&c),
            _ => c.is_ascii_digit(),
        })
}

/// Letters or digits, a digit, and one to four letters.
fn is_callsign(word: &str) -> bool {
    let word = word.to_ascii_uppercase();
    if !word.chars().all(|c| c.is_ascii_alphanumeric()) || HARMLESS.contains(&word.as_str()) {
        return false;
    }
    let Some(digit) = word.rfind(|c: char| c.is_ascii_digit()) else {
        return false;
    };
    (1..=4).contains(&digit)
        && word[..digit].contains(|c: char| c.is_ascii_alphabetic())
        && (1..=4).contains(&(word.len() - digit - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_personal_is_left() {
        for (text, wanted) in [
            (
                "Cannot rename /media/Ann Example/My radio/desktop.conf: No such file (os error 2)",
                "Cannot rename (path): No such file (os error 2)",
            ),
            (r"C:\Users\Ann B\x.wav, code 5", "(path), code 5"),
            ("Saved at ~/Music/a b.wav", "Saved at (path)"),
            (
                "http://nas.home:5006/dav/ann: status 500",
                "(address): status 500",
            ),
            (
                "https://db1.wspr.live/?query=JO62: timeout: global",
                "https://db1.wspr.live: timeout: global",
            ),
            (
                "no answer from radio.local:1234 (192.168.1.7:1234)",
                "no answer from (name) ((address))",
            ),
            (
                "lost fd00::1 and 00:1a:2b:3c:4d:5e",
                "lost (address) and (address)",
            ),
            ("ann@example.org wrote", "(address) wrote"),
            (
                "Q1ABC, q2xyz and JO62qm at 52.5200, 13.4050",
                "(callsign), (callsign) and (place) at #.#, #.#",
            ),
            (
                "byte index 5 is not a char boundary; it is inside 'ü' of `Günther Example`",
                "byte index 5 is not a char boundary; it is inside (text) of (text)",
            ),
            (
                r#"called `Option::unwrap()` on a `None` value, name: "Ann"#,
                "called Option::unwrap() on a None value, name: (text)",
            ),
            (
                "serial=00000777 id 0b9d4c1e-7c55-4c39-9a53-0a1b2c3d4e5f",
                "serial=# id (id)",
            ),
        ] {
            assert_eq!(anonymous(text), wanted);
        }
    }

    #[test]
    fn what_helps_stays() {
        for text in [
            "The server did not answer: timeout: global",
            "index out of bounds: the len is 4 but the index is 7",
            "The tuner R820T doesn't answer, version 0.19.0",
            "  12: perfect_sdr::station::Station::tick",
            "  13: <unknown>",
        ] {
            assert_eq!(anonymous(text), text);
        }
        assert_eq!(
            anonymous(
                "boom\nat apps/desktop/src/main.rs:3:5 in the thread main\n   3: a::b\n             at /media/Ann B/perfect-sdr/apps/desktop/src/main.rs:3:5"
            ),
            "boom\nat apps/desktop/src/main.rs:3:5 in the thread main\n   3: a::b\n             at apps/desktop/src/main.rs:3:5"
        );
    }

    #[test]
    fn twice_is_the_same_as_once() {
        let text = "Q1ABC at /home/x y: `Ann` http://a.b/c 1.5 radio.local 123456789";
        let once = anonymous(text);
        assert_eq!(anonymous(&once), once);
    }
}
