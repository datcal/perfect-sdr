// SPDX-License-Identifier: MPL-2.0

//! ADIF files with the ending `.adi`, the common format of logbooks (<https://adif.org>).
//!
//! A field is `<NAME:LENGTH>text`. The format is meant for ASCII. Many programs write other letters anyway, some count
//! them as letters and some as bytes, so the reader finds out which.

use std::collections::HashSet;

use crate::{Contact, Fields};

/// What was found in a file.
#[derive(Debug, Default, PartialEq)]
pub struct Import {
    pub contacts: Vec<Contact>,
    /// Entries that are in the logbook already, or twice in the file.
    pub known: usize,
    /// Entries without a callsign or a date.
    pub incomplete: usize,
}

/// Reads the contacts that are not in the logbook yet.
pub fn import<'a>(
    file: &[u8],
    logbook: impl IntoIterator<Item = &'a Fields>,
) -> Result<Import, String> {
    let mut known: HashSet<String> = logbook
        .into_iter()
        .map(|fields| {
            Contact {
                fields: fields.clone(),
            }
            .sameness()
        })
        .collect();
    let mut result = Import::default();
    for fields in read(file)? {
        let contact = Contact { fields };
        if contact.check().is_err() {
            result.incomplete += 1;
        } else if known.insert(contact.sameness()) {
            result.contacts.push(contact);
        } else {
            result.known += 1;
        }
    }
    Ok(result)
}

fn read(file: &[u8]) -> Result<Vec<Fields>, String> {
    let file = file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file);
    let text = match std::str::from_utf8(file) {
        Ok(text) => text.to_string(),
        // Older programs on Windows. Every byte is a letter there.
        Err(_) => file.iter().map(|b| char::from(*b)).collect(),
    };
    // Only a file that starts with a field has no header.
    let mut rest = text.as_str();
    if !rest.trim_start().starts_with('<') || find(rest, "<eoh>").is_some() {
        match find(rest, "<eoh>") {
            Some(end) => rest = &rest[end + 5..],
            None => return Err("This is not an ADIF file".into()),
        }
    }
    if find(&text, "<adx>").is_some() {
        return Err(
            "This is an ADIF file in its XML form. Save it with the ending .adi instead".into(),
        );
    }
    let mut entries = Vec::new();
    let mut fields = Fields::new();
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>').map(|e| start + e) else {
            break;
        };
        let tag = &rest[start + 1..end];
        let after = &rest[end + 1..];
        if tag.trim().eq_ignore_ascii_case("eor") {
            entries.push(std::mem::take(&mut fields));
            rest = after;
            continue;
        }
        let mut parts = tag.split(':');
        let name = parts.next().unwrap_or_default().trim().to_uppercase();
        let length = parts.next().and_then(|l| l.trim().parse::<usize>().ok());
        let Some(length) = length.filter(|_| !name.is_empty()) else {
            // Something else in angle brackets.
            rest = &rest[start + 1..];
            continue;
        };
        let end = value_end(after, length);
        let value = after[..end].trim();
        if !value.is_empty() {
            let value = match name.as_str() {
                "CALL" | "MODE" | "SUBMODE" | "QSL_SENT" | "QSL_RCVD" | "PROP_MODE" => {
                    value.to_uppercase()
                }
                "BAND" | "BAND_RX" => value.to_lowercase(),
                _ => value.to_string(),
            };
            fields.insert(name, value);
        }
        rest = &after[end..];
    }
    // The last entry may have been cut off.
    if !fields.is_empty() {
        entries.push(fields);
    }
    Ok(entries)
}

/// Position of a tag, no matter how it is capitalised.
fn find(text: &str, tag: &str) -> Option<usize> {
    text.as_bytes()
        .windows(tag.len())
        .position(|w| w.eq_ignore_ascii_case(tag.as_bytes()))
}

/// Where a value of this length ends, in bytes.
fn value_end(text: &str, length: usize) -> usize {
    let letters = text
        .char_indices()
        .nth(length)
        .map_or(text.len(), |(i, _)| i);
    let bytes = length.min(text.len());
    // Behind the right end comes the next tag.
    let fits = |end: usize| {
        text.get(end..)
            .is_some_and(|rest| rest.trim_start().is_empty() || rest.trim_start().starts_with('<'))
    };
    if text.is_char_boundary(bytes) && (fits(bytes) || !fits(letters)) {
        bytes
    } else {
        letters
    }
}

/// Writes a complete file. `created` is the time as `20261224 040610`.
pub fn export<'a>(
    contacts: impl IntoIterator<Item = &'a Contact>,
    version: &str,
    created: &str,
) -> String {
    let field = |name: &str, value: &str| format!("<{name}:{}>{value} ", value.len());
    let mut text = String::from("Logbook of Perfect SDR\n");
    for (name, value) in [
        ("ADIF_VER", "3.1.4"),
        ("PROGRAMID", "Perfect SDR"),
        ("PROGRAMVERSION", version),
        ("CREATED_TIMESTAMP", created),
    ] {
        text += &format!("{}\n", field(name, value).trim_end());
    }
    text += "<EOH>\n\n";
    const FIRST: [&str; 6] = ["CALL", "QSO_DATE", "TIME_ON", "BAND", "FREQ", "MODE"];
    for contact in contacts {
        let first = FIRST
            .iter()
            .filter_map(|name| contact.fields.get_key_value(*name));
        let others = contact
            .fields
            .iter()
            .filter(|(name, _)| !FIRST.contains(&name.as_str()));
        for (name, value) in first.chain(others) {
            text += &field(name, value);
        }
        text += "<EOR>\n";
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import_new(file: &[u8]) -> Import {
        import(file, []).unwrap()
    }

    #[test]
    fn reads_what_other_programs_write() {
        let file = b"Exported by something <3\r\n<adif_ver:5>3.1.0 <EOH>\r\n\
            <Call:6>dl0abc<QSO_DATE:8:D>20261223 <TIME_ON:6>221830<BAND:2>2M <MODE:2>FM<NAME:4>Anna\r\n\
            <COMMENT:9>a <b> & c <APP_X_ID:2>17 <NOTES:0> <eor>\r\n\
            <CALL:6>TA0ABC <QSO_DATE:8>20261223 <EOR>\n<CALL:3>BAD<EOR> <QSO_DATE:8>20261223<EOR>";
        let found = import_new(file);
        assert_eq!((found.contacts.len(), found.incomplete), (2, 2));
        let c = &found.contacts[0];
        assert_eq!(
            (c.get("CALL"), c.time(), c.band()),
            ("DL0ABC", "22:18".into(), "2 m".into())
        );
        assert_eq!((c.get("COMMENT"), c.get("APP_X_ID")), ("a <b> & c", "17"));
        assert!(!c.fields.contains_key("NOTES"));
    }

    #[test]
    fn finds_out_how_letters_were_counted() {
        for name in [
            "<NAME:5>Jörg",
            "<NAME:4>Jörg",
            "<NAME:4>Jörg ",
            "<NAME:5>Jörg\n",
        ] {
            let file = format!("<CALL:3>X1Y<QSO_DATE:8>20261223{name}<QTH:3>Ulm<EOR>");
            let found = import_new(file.as_bytes());
            assert_eq!(found.contacts[0].get("NAME"), "Jörg", "{name:?}");
            assert_eq!(found.contacts[0].get("QTH"), "Ulm", "{name:?}");
        }
        let old = b"<CALL:3>X1Y<QSO_DATE:8>20261223<NAME:4>J\xf6rg<EOR>";
        assert_eq!(import_new(old).contacts[0].get("NAME"), "Jörg");
    }

    #[test]
    fn brings_back_everything_it_wrote_and_nothing_twice() {
        let mut c = Contact::default();
        c.set("CALL", "TA0ABC");
        c.set("NAME", "Deniz Şahin");
        c.set("COMMENT", "two\nlines <EOR>");
        c.set_date("2026-12-23").unwrap();
        c.set_time("21:47:10").unwrap();
        c.set_frequency(436.795e6);
        c.set_satellite("SO-50");
        c.set_mode("USB");
        let file = export([&c], "1.0", "20261224 040610");
        assert_eq!(import_new(file.as_bytes()).contacts, [c.clone()]);
        // Another program knows no seconds and says only SSB.
        let other = file
            .replace("<TIME_ON:6>214710", "<TIME_ON:4>2147")
            .replace("<SUBMODE:3>USB", "");
        let again = import(format!("{other}{file}").as_bytes(), [&c.fields]);
        // The header in the middle is text between the entries.
        assert_eq!(
            again.unwrap(),
            Import {
                known: 2,
                ..Default::default()
            }
        );
    }

    #[test]
    fn refuses_other_files() {
        for file in [
            &b"hello"[..],
            b"",
            b"\x89PNG\r\n",
            b"<?xml version=\"1.0\"?><ADX><HEADER/></ADX>",
        ] {
            assert!(read(file).is_err(), "{file:?}");
        }
        // Damaged ones end where the damage is, without an error.
        for file in [
            "<CALL:999>X1Y",
            "<CALL:3",
            "<:3>abc<EOR>",
            "<CALL:-1>x",
            "<CALL:99999999999999999999>x<EOR>",
        ] {
            let _ = read(file.as_bytes());
        }
    }
}
