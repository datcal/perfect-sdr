// SPDX-License-Identifier: MPL-2.0

//! Finds an address for the grid locator, once somebody asks for it.
//!
//! The answers come from Photon (https://photon.komoot.io), which looks in OpenStreetMap. It is meant for occasional
//! searches: nothing is asked while somebody types, and never twice at once. What was typed is not kept, and errors do
//! not say it.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use serde_json::Value;

use crate::cards::OWN;
use crate::orbit_data::agent;
use crate::station::Station;

/// The field for the address.
pub const FIND: &str = "Find an address";
const SOURCE: &str = "https://photon.komoot.io/api/";
/// Results that are shown at most.
const MOST: usize = 5;

/// A place that fits.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Street and number, or the name of the place.
    pub name: String,
    /// Town and country.
    pub about: String,
    /// Town and country as they are printed on a card.
    pub town: String,
    /// On the map of the atlas.
    pub place: (f64, f64),
}

#[derive(Default)]
pub struct Finder {
    coming: Option<Receiver<Result<Vec<Found>, String>>>,
    pub found: Vec<Found>,
    pub problem: Option<String>,
    /// The one that was chosen, which has a mark on the map.
    pub chosen: Option<Found>,
}

impl Finder {
    pub fn is_looking(&self) -> bool {
        self.coming.is_some()
    }
}

/// Text as a part of a web address.
fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The places in an answer.
fn places(text: &str) -> Option<Vec<Found>> {
    let answer: Value = serde_json::from_str(text).ok()?;
    let mut all: Vec<Found> = Vec::new();
    for feature in answer["features"].as_array()? {
        let part = |key: &str| feature["properties"][key].as_str().unwrap_or_default();
        let at = &feature["geometry"]["coordinates"];
        let (Some(east), Some(north)) = (at[0].as_f64(), at[1].as_f64()) else {
            continue;
        };
        let street = match part("street") {
            // A street itself has its name elsewhere.
            "" => String::new(),
            street => format!("{street} {}", part("housenumber"))
                .trim()
                .to_string(),
        };
        let mut words: Vec<String> = Vec::new();
        let town = format!("{} {}", part("postcode"), part("city"));
        for word in [
            part("name"),
            &street,
            town.trim(),
            part("state"),
            part("country"),
        ] {
            if !word.is_empty() && !words.iter().any(|w| w == word) {
                words.push(word.to_string());
            }
        }
        if words.is_empty() {
            continue;
        }
        let name = words.remove(0);
        let town = match part("city") {
            // The town itself.
            "" => part("name"),
            city => city,
        };
        let town = [town, part("country")];
        let town: Vec<&str> = town.into_iter().filter(|t| !t.is_empty()).collect();
        let found = Found {
            name,
            about: words.join(", "),
            town: town.join(", "),
            place: crate::atlas::spot(north, east),
        };
        // The parts of a long street are places of their own.
        let same = |f: &Found| f.name == found.name && f.about == found.about;
        if !all.iter().any(same) {
            all.push(found);
        }
    }
    all.truncate(MOST);
    Some(all)
}

fn ask(source: &str, text: &str) -> Result<Vec<Found>, String> {
    // Without the address that was asked for, which may be in the error.
    let problem = |e: ureq::Error| match e {
        ureq::Error::StatusCode(429) => "Too many searches, try again in a minute".to_string(),
        ureq::Error::StatusCode(code) => format!("The address search answers with error {code}"),
        _ => "The address search does not answer. It needs the internet".to_string(),
    };
    let url = format!("{source}?limit=8&q={}", encoded(text));
    let mut answer = agent().get(&url).call().map_err(problem)?;
    let text = answer.body_mut().read_to_string().map_err(problem)?;
    places(&text).ok_or("The address search sent something else than places".into())
}

impl Station {
    /// Looks for what was typed.
    pub fn find_address(&mut self) {
        let text = self.text(FIND).trim().to_string();
        if text.is_empty() || self.finder.is_looking() {
            return;
        }
        let (sender, result) = channel();
        std::thread::spawn(move || {
            // Nobody waits for it any more if the app was closed.
            let _ = sender.send(ask(SOURCE, &text));
        });
        self.finder = Finder {
            coming: Some(result),
            ..Finder::default()
        };
    }

    /// Takes the answer when it is there.
    pub fn follow_finder(&mut self) {
        let Some(coming) = &self.finder.coming else {
            return;
        };
        let result = match coming.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The address search broke off".into()),
        };
        self.finder.coming = None;
        match result {
            Ok(found) if found.is_empty() => {
                self.finder.problem = Some("Nothing found. Try street and town".into());
            }
            Ok(found) => self.finder.found = found,
            Err(e) => self.finder.problem = Some(e),
        }
    }

    /// Fills in the grid locator of this result and shows it on the map.
    pub fn choose_address(&mut self, index: usize) {
        let Some(found) = self.finder.found.get(index).cloned() else {
            return;
        };
        self.set_place(found.place);
        let town = self.texts.entry(OWN[1].0).or_default();
        if town.trim().is_empty() {
            *town = found.town.clone();
        }
        self.show_on_globe(found.place, crate::streets::scale_of(17));
        self.texts.insert(FIND, String::new());
        self.finder = Finder {
            chosen: Some(found),
            ..Finder::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    const ANSWER: &str = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","geometry":{"type":"Point","coordinates":[8.6821,50.1109]},"properties":
            {"street":"Zeil","housenumber":"1","postcode":"60313","city":"Frankfurt","state":"Hessen","country":"Germany"}},
        {"type":"Feature","geometry":{"type":"Point","coordinates":[13.4,52.5]},"properties":
            {"name":"Berlin","city":"Berlin","country":"Germany"}},
        {"type":"Feature","geometry":{"type":"Point","coordinates":[13.41,52.5]},"properties":
            {"name":"Berlin","city":"Berlin","country":"Germany"}},
        {"type":"Feature","geometry":{},"properties":{"name":"Nowhere"}}]}"#;

    #[test]
    fn reads_the_places_of_an_answer() {
        let found = places(ANSWER).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "Zeil 1");
        assert_eq!(found[0].about, "60313 Frankfurt, Hessen, Germany");
        assert_eq!(found[0].place, crate::atlas::spot(50.1109, 8.6821));
        assert_eq!((&*found[1].name, &*found[1].about), ("Berlin", "Germany"));
        assert!(places("<html>").is_none());
        assert_eq!(places(r#"{"features":[]}"#), Some(Vec::new()));
    }

    /// A server that answers once, and what it was asked.
    fn server(status: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let source = format!("http://{}/api/", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = Vec::new();
            let mut part = [0; 1024];
            while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                let count = stream.read(&mut part).unwrap();
                asked.extend_from_slice(&part[..count]);
            }
            let length = ANSWER.len();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{ANSWER}"
            )
            .unwrap();
            String::from_utf8(asked).unwrap()
        });
        (source, asked)
    }

    #[test]
    fn asks_and_does_not_say_the_address_in_an_error() {
        let (source, asked) = server("200 OK");
        assert_eq!(ask(&source, "Köln & 1").unwrap().len(), 2);
        let asked = asked.join().unwrap();
        assert!(
            asked.starts_with("GET /api/?limit=8&q=K%C3%B6ln%20%26%201 "),
            "{asked}"
        );
        assert!(asked.contains("perfect-sdr/"));

        let (source, _asked) = server("503 Service Unavailable");
        let error = ask(&source, "Secret street").unwrap_err();
        assert_eq!(error, "The address search answers with error 503");
        let error = ask("http://127.0.0.1:1/", "Secret street").unwrap_err();
        assert!(!error.contains("ecret"), "{error}");
    }
}
