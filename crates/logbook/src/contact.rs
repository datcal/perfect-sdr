// SPDX-License-Identifier: MPL-2.0

//! One contact, with the field names of ADIF 3.1. Fields the app does not know are kept as they are, so nothing is
//! lost on the way from one logbook to another.

use crate::Fields;

/// The bands of ADIF in MHz.
const BANDS: [(&str, f64, f64); 32] = [
    ("2190m", 0.1357, 0.1378),
    ("630m", 0.472, 0.479),
    ("560m", 0.501, 0.504),
    ("160m", 1.8, 2.0),
    ("80m", 3.5, 4.0),
    ("60m", 5.06, 5.45),
    ("40m", 7.0, 7.3),
    ("30m", 10.1, 10.15),
    ("20m", 14.0, 14.35),
    ("17m", 18.068, 18.168),
    ("15m", 21.0, 21.45),
    ("12m", 24.89, 24.99),
    ("10m", 28.0, 29.7),
    ("8m", 40.0, 45.0),
    ("6m", 50.0, 54.0),
    ("5m", 54.000001, 69.9),
    ("4m", 70.0, 71.0),
    ("2m", 144.0, 148.0),
    ("1.25m", 222.0, 225.0),
    ("70cm", 420.0, 450.0),
    ("33cm", 902.0, 928.0),
    ("23cm", 1240.0, 1300.0),
    ("13cm", 2300.0, 2450.0),
    ("9cm", 3300.0, 3500.0),
    ("6cm", 5650.0, 5925.0),
    ("3cm", 10_000.0, 10_500.0),
    ("1.25cm", 24_000.0, 24_250.0),
    ("6mm", 47_000.0, 47_200.0),
    ("4mm", 75_500.0, 81_000.0),
    ("2.5mm", 119_980.0, 123_000.0),
    ("2mm", 134_000.0, 149_000.0),
    ("1mm", 241_000.0, 250_000.0),
];

/// Name of the ham band as ADIF writes it.
pub fn band_of(hz: f64) -> Option<&'static str> {
    let mhz = hz / 1e6;
    let found = BANDS.iter().find(|b| (b.1..=b.2).contains(&mhz))?;
    Some(found.0)
}

/// Where the QSL card is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Card {
    Make,
    Sent,
    Received,
    /// None is wanted.
    None,
}

impl Card {
    pub const ALL: [Card; 4] = [Card::Make, Card::Sent, Card::Received, Card::None];

    pub fn label(self) -> &'static str {
        match self {
            Card::Make => "Make card",
            Card::Sent => "Sent",
            Card::Received => "Received",
            Card::None => "No card",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    pub fields: Fields,
}

impl Contact {
    pub fn get(&self, name: &str) -> &str {
        self.fields.get(name).map_or("", String::as_str)
    }

    /// An empty text removes the field.
    pub fn set(&mut self, name: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            self.fields.remove(name);
        } else {
            self.fields.insert(name.into(), text.into());
        }
    }

    /// As `2026-12-24`, empty if unknown.
    pub fn date(&self) -> String {
        let date = self.get("QSO_DATE");
        if is_date(date) {
            format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..])
        } else {
            String::new()
        }
    }

    /// Takes `2026-12-24` and `20261224`.
    pub fn set_date(&mut self, text: &str) -> Result<(), String> {
        let digits = joined(text, '-', &[4, 2, 2]);
        if !is_date(&digits) {
            return Err(format!(
                "\"{text}\" is no date. Write it like this: 2026-12-24"
            ));
        }
        self.set("QSO_DATE", &digits);
        Ok(())
    }

    /// As `21:47`, empty if unknown.
    pub fn time(&self) -> String {
        let time = self.get("TIME_ON");
        if is_time(time) {
            format!("{}:{}", &time[..2], &time[2..4])
        } else {
            String::new()
        }
    }

    /// Takes `21:47`, `21:47:30` and both without colons.
    pub fn set_time(&mut self, text: &str) -> Result<(), String> {
        let digits = joined(text, ':', &[2, 2, 2]);
        if !is_time(&digits) {
            return Err(format!("\"{text}\" is no time. Write it like this: 21:47"));
        }
        self.set("TIME_ON", &digits);
        Ok(())
    }

    /// Contacts through a satellite are heard on another band than they are sent on. The app only knows what it hears.
    fn frequency_field(&self) -> (&'static str, &'static str) {
        let heard = self.get("FREQ").is_empty()
            && (!self.get("SAT_NAME").is_empty() || !self.get("FREQ_RX").is_empty());
        if heard {
            ("FREQ_RX", "BAND_RX")
        } else {
            ("FREQ", "BAND")
        }
    }

    pub fn frequency(&self) -> Option<f64> {
        let mhz: f64 = self.get(self.frequency_field().0).parse().ok()?;
        (mhz.is_finite() && mhz > 0.0).then_some(mhz * 1e6)
    }

    pub fn set_frequency(&mut self, hz: f64) {
        let (frequency, band) = self.frequency_field();
        // To the hertz, without zeros at the end.
        let mhz = format!("{:.6}", hz / 1e6);
        self.set(frequency, mhz.trim_end_matches('0').trim_end_matches('.'));
        self.set(band, band_of(hz).unwrap_or(""));
    }

    /// In MHz with four digits, empty if unknown.
    pub fn mhz(&self) -> String {
        self.frequency()
            .map_or(String::new(), |hz| format!("{:.4}", hz / 1e6))
    }

    /// As people write it, such as `70 cm`; the frequency outside the ham bands.
    pub fn band(&self) -> String {
        let band = [self.get("BAND"), self.get("BAND_RX")]
            .into_iter()
            .find(|b| !b.is_empty())
            .or_else(|| band_of(self.frequency()?));
        match band {
            Some(band) => {
                let unit = band
                    .find(|c: char| c.is_ascii_alphabetic())
                    .unwrap_or(band.len());
                format!("{} {}", band[..unit].trim(), band[unit..].to_lowercase())
                    .trim()
                    .to_string()
            }
            None => self
                .frequency()
                .map_or(String::new(), |hz| format!("{:.0} MHz", hz / 1e6)),
        }
    }

    /// Whether the band is one below 30 MHz.
    pub fn is_shortwave(&self) -> bool {
        let band = self.band().replace(' ', "");
        BANDS.iter().any(|b| b.0 == band && b.2 < 30.0)
            || self.frequency().is_some_and(|hz| hz < 30e6)
    }

    /// The exact kind, such as USB instead of SSB.
    pub fn mode(&self) -> &str {
        match self.get("SUBMODE") {
            "" => self.get("MODE"),
            submode => submode,
        }
    }

    /// Takes the names of ADIF and those of the receiver.
    pub fn set_mode(&mut self, name: &str) {
        let name = name.trim().to_uppercase();
        let (mode, submode) = match name.as_str() {
            "NFM" | "WFM" => ("FM", ""),
            "USB" | "LSB" => ("SSB", name.as_str()),
            "FT4" | "JS8" => ("MFSK", name.as_str()),
            "PSK31" => ("PSK", "PSK31"),
            "DMR" | "C4FM" | "DSTAR" | "FREEDV" => ("DIGITALVOICE", name.as_str()),
            _ => (name.as_str(), ""),
        };
        self.set("MODE", mode);
        self.set("SUBMODE", submode);
    }

    pub fn is_ssb(&self) -> bool {
        matches!(self.get("MODE"), "SSB" | "USB" | "LSB")
    }

    /// Says through which satellite it was, or with an empty name through none.
    pub fn set_satellite(&mut self, name: &str) {
        let (was, is) = (!self.get("SAT_NAME").is_empty(), !name.trim().is_empty());
        self.set("SAT_NAME", name);
        let moves = match (was, is) {
            (false, true) => {
                self.set("PROP_MODE", "SAT");
                [("FREQ", "FREQ_RX"), ("BAND", "BAND_RX")]
            }
            (true, false) => {
                if self.get("PROP_MODE") == "SAT" {
                    self.set("PROP_MODE", "");
                }
                [("FREQ_RX", "FREQ"), ("BAND_RX", "BAND")]
            }
            _ => return,
        };
        // A contact that has both frequencies was filled in by someone who knew them.
        if self.get(moves[0].1).is_empty() {
            for (from, to) in moves {
                if let Some(text) = self.fields.remove(from) {
                    self.fields.insert(to.into(), text);
                }
            }
        }
    }

    pub fn card(&self) -> Card {
        match (self.get("QSL_RCVD"), self.get("QSL_SENT")) {
            ("Y" | "V", _) => Card::Received,
            (_, "Y") => Card::Sent,
            (_, "I") => Card::None,
            _ => Card::Make,
        }
    }

    pub fn card_sent(&self) -> bool {
        self.get("QSL_SENT") == "Y"
    }

    /// `today` as `20261224`.
    pub fn set_card_sent(&mut self, sent: bool, today: &str) {
        self.set("QSL_SENT", if sent { "Y" } else { "N" });
        self.set("QSLSDATE", if sent { today } else { "" });
    }

    pub fn set_card_received(&mut self, received: bool, today: &str) {
        self.set("QSL_RCVD", if received { "Y" } else { "N" });
        self.set("QSLRDATE", if received { today } else { "" });
    }

    pub fn set_card(&mut self, card: Card, today: &str) {
        match card {
            Card::Received => self.set_card_received(true, today),
            Card::Sent => {
                self.set_card_received(false, today);
                self.set_card_sent(true, today);
            }
            Card::Make | Card::None => {
                self.set_card_received(false, today);
                self.set_card_sent(false, today);
                if card == Card::None {
                    self.set("QSL_SENT", "I");
                }
            }
        }
    }

    /// The same for two entries of one contact, also if they come from different programs.
    pub(crate) fn sameness(&self) -> String {
        let mode = if self.is_ssb() {
            "SSB"
        } else {
            self.get("MODE")
        };
        [
            &self.get("CALL").to_uppercase(),
            self.get("QSO_DATE"),
            &self.time(),
            &self.band(),
            mode,
        ]
        .join(" ")
    }

    /// What is missing for an entry in the logbook.
    pub fn check(&self) -> Result<(), String> {
        if self.get("CALL").is_empty() {
            return Err("The callsign is missing".into());
        }
        if !is_date(self.get("QSO_DATE")) {
            return Err("The date is missing".into());
        }
        Ok(())
    }
}

/// The parts of a date or time without what is between them, or nothing if a part has another length.
fn joined(text: &str, between: char, lengths: &[usize]) -> String {
    let text = text.trim();
    let mut parts = text.split(between).zip(lengths);
    if text.contains(between) && !parts.all(|(part, length)| part.len() == *length) {
        return String::new();
    }
    text.replace(between, "")
}

fn is_date(text: &str) -> bool {
    let number =
        |range: std::ops::Range<usize>| text.get(range).and_then(|t| t.parse::<u32>().ok());
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(4..6), number(6..8)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    text.len() == 8
        && text.bytes().all(|b| b.is_ascii_digit())
        && year >= 1900
        && (1..=days).contains(&day)
}

/// Hours and minutes, with or without seconds.
pub(crate) fn is_time(text: &str) -> bool {
    let below = |range: std::ops::Range<usize>, limit: u32| {
        text.get(range)
            .and_then(|t| t.parse::<u32>().ok())
            .is_some_and(|n| n < limit)
    };
    matches!(text.len(), 4 | 6)
        && text.bytes().all(|b| b.is_ascii_digit())
        && below(0..2, 24)
        && below(2..4, 60)
        && (text.len() == 4 || below(4..6, 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_what_the_radio_knows() {
        let mut c = Contact::default();
        c.set_mode("NFM");
        c.set_frequency(145_500_000.0);
        assert_eq!((c.get("FREQ"), c.get("BAND")), ("145.5", "2m"));
        assert_eq!((c.band(), c.mhz()), ("2 m".into(), "145.5000".into()));
        assert_eq!(c.mode(), "FM");
        c.set_mode("USB");
        assert_eq!((c.get("MODE"), c.mode()), ("SSB", "USB"));
        c.set_mode("DMR");
        assert_eq!((c.get("MODE"), c.mode()), ("DIGITALVOICE", "DMR"));
        c.set_frequency(98.8e6);
        assert_eq!((c.get("BAND"), c.band()), ("", "99 MHz".into()));
        c.set_frequency(7.1e6);
        assert!(c.is_shortwave());
    }

    #[test]
    fn knows_that_satellites_are_heard_on_another_band() {
        let mut c = Contact::default();
        c.set_frequency(436.795e6);
        c.set_satellite("SO-50");
        assert_eq!((c.get("FREQ"), c.get("FREQ_RX")), ("", "436.795"));
        assert_eq!((c.get("BAND_RX"), c.get("PROP_MODE")), ("70cm", "SAT"));
        assert_eq!(c.band(), "70 cm");
        c.set_frequency(436.8e6);
        assert_eq!((c.get("FREQ"), c.get("FREQ_RX")), ("", "436.8"));
        c.set_satellite("");
        assert_eq!((c.get("FREQ"), c.get("PROP_MODE")), ("436.8", ""));
        // Somebody entered both.
        c.set("FREQ_RX", "10489.6");
        c.set_satellite("QO-100");
        assert_eq!((c.get("FREQ"), c.get("FREQ_RX")), ("436.8", "10489.6"));
    }

    #[test]
    fn refuses_impossible_dates_and_times() {
        let mut c = Contact::default();
        c.set_date("2024-02-29").unwrap();
        c.set_time("21:47:30").unwrap();
        assert_eq!((c.date(), c.time()), ("2024-02-29".into(), "21:47".into()));
        for wrong in [
            "2026-02-29",
            "2026-13-01",
            "26-12-24",
            "",
            "2026-1-011",
            "2026-é1",
        ] {
            assert!(c.set_date(wrong).is_err(), "{wrong}");
        }
        for wrong in ["24:00", "12:60", "9:15", "", "123:4", "+1:15"] {
            assert!(c.set_time(wrong).is_err(), "{wrong}");
        }
        assert_eq!((c.date(), c.time()), ("2024-02-29".into(), "21:47".into()));
    }

    #[test]
    fn follows_the_card() {
        let mut c = Contact::default();
        assert_eq!(c.card(), Card::Make);
        for card in Card::ALL {
            c.set_card(card, "20261224");
            assert_eq!(c.card(), card);
        }
        c.set_card(Card::Make, "20261224");
        c.set_card_received(true, "20261224");
        assert!(!c.card_sent());
        assert_eq!(c.get("QSLRDATE"), "20261224");
    }
}
