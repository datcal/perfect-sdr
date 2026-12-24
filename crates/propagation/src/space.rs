// SPDX-License-Identifier: MPL-2.0

//! What the sun and the magnetic field of the earth do, from the files of NOAA's Space Weather Prediction Center.

use serde_json::Value;

/// How disturbed the magnetic field is, 0 to 9, over three hours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kp {
    /// When the three hours begin.
    pub time: f64,
    pub value: f64,
    /// Not measured, but expected.
    pub forecast: bool,
}

/// The sun on one day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Start of the day.
    pub time: f64,
    /// Its radio noise at 10.7 cm. The more, the better the high bands.
    pub flux: Option<f64>,
    pub spots: Option<f64>,
}

/// NOAA's scales for disturbances, 0 (none) to 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Scales {
    /// Radio blackouts on the day side, from X-ray flares.
    pub blackout: u8,
    /// Particles from the sun that close the ways over the poles.
    pub radiation: u8,
    /// Storms in the magnetic field.
    pub storm: u8,
}

/// Seconds since 1970 at the start of a day.
fn day(year: i64, month: i64, day: i64) -> f64 {
    // Years that start in March put the leap day at the end.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    (days + (153 * month + 2) / 5 + day - 1 - 719_468) as f64 * 86_400.0
}

/// A time such as 2026-12-16T03:00:00.
fn moment(text: &str) -> Option<f64> {
    let (date, clock) = text.split_once(['T', ' '])?;
    let mut date = date.splitn(3, '-').map(|n| n.parse::<i64>().ok());
    let start = day(date.next()??, date.next()??, date.next()??);
    let mut clock = clock.split(':').map(|n| n.parse::<f64>().ok());
    Some(start + clock.next()?? * 3600.0 + clock.next()?? * 60.0)
}

/// Reads `noaa-planetary-k-index-forecast.json`: measured values and the forecast, the oldest first.
pub fn read_kp(json: &str) -> Vec<Kp> {
    let entries: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    let mut found: Vec<Kp> = entries
        .iter()
        .filter_map(|e| {
            Some(Kp {
                time: moment(e.get("time_tag")?.as_str()?)?,
                value: e.get("kp")?.as_f64().filter(|k| (0.0..=9.0).contains(k))?,
                forecast: e.get("observed")?.as_str()? == "predicted",
            })
        })
        .collect();
    found.sort_by(|a, b| a.time.total_cmp(&b.time));
    found
}

/// The value for the three hours of this time.
pub fn kp_at(all: &[Kp], time: f64) -> Option<&Kp> {
    all.iter()
        .find(|k| (k.time..k.time + 3.0 * 3600.0).contains(&time))
}

/// Reads the present values from `noaa-scales.json`.
pub fn read_scales(json: &str) -> Option<Scales> {
    let all: Value = serde_json::from_str(json).ok()?;
    let now = all.get("0")?;
    let scale = |name: &str| {
        let text = now.get(name)?.get("Scale")?.as_str()?;
        text.parse().ok().filter(|s| *s <= 5)
    };
    Some(Scales {
        blackout: scale("R")?,
        radiation: scale("S")?,
        storm: scale("G")?,
    })
}

/// Reads `daily-solar-indices.txt`, the oldest day first. Missing values are negative there.
pub fn read_sun(text: &str) -> Vec<Sun> {
    text.lines()
        .filter(|line| !line.starts_with(['#', ':']))
        .filter_map(|line| {
            let mut cells = line.split_whitespace();
            let mut number = || cells.next()?.parse::<f64>().ok();
            let time = day(number()? as i64, number()? as i64, number()? as i64);
            Some(Sun {
                time,
                flux: number().filter(|f| *f > 0.0),
                spots: number().filter(|s| *s >= 0.0),
            })
        })
        .collect()
}

/// What a Kp value means.
pub fn field(kp: f64) -> &'static str {
    match kp {
        k if k < 2.5 => "Quiet",
        k if k < 3.5 => "Unsettled",
        k if k < 4.5 => "Active",
        k if k < 6.5 => "Storm",
        _ => "Strong storm",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: f64 = 1_798_070_400.0; // 24 December 2026

    #[test]
    fn reads_the_magnetic_field() {
        let json = r#"[{"time_tag":"2026-12-24T03:00:00","kp":5.00,"observed":"predicted","noaa_scale":"G1"},
            {"time_tag":"2026-12-24T00:00:00","kp":3.67,"observed":"estimated","noaa_scale":null},
            {"time_tag":"2026-12-23T21:00:00","kp":4.67,"observed":"observed","noaa_scale":"G1"},
            {"time_tag":"2026-12-23T18:00:00","kp":-1.0,"observed":"observed","noaa_scale":null}]"#;
        let kp = read_kp(json);
        assert_eq!(kp.len(), 3);
        assert_eq!(
            kp[1],
            Kp {
                time: DAY,
                value: 3.67,
                forecast: false
            }
        );
        assert!(kp[2].forecast);
        assert_eq!(kp_at(&kp, DAY + 3.5 * 3600.0), Some(&kp[2]));
        assert_eq!(kp_at(&kp, DAY + 7.0 * 3600.0), None);
        assert!(read_kp("<html>").is_empty());
    }

    #[test]
    fn reads_the_scales() {
        let json = r#"{"0":{"DateStamp":"2026-12-23","TimeStamp":"22:13:00",
            "R":{"Scale":"1","Text":"minor","MinorProb":null,"MajorProb":null},
            "S":{"Scale":"0","Text":"none","Prob":null},"G":{"Scale":"2","Text":"moderate"}},
            "1":{"R":{"Scale":null}}}"#;
        let expected = Scales {
            blackout: 1,
            radiation: 0,
            storm: 2,
        };
        assert_eq!(read_scales(json), Some(expected));
        assert_eq!(read_scales("{}"), None);
    }

    #[test]
    fn reads_the_sun() {
        let text = ":Product: Daily Solar Data            DSD.txt\n#  comment\n#----\n\
            2026 12 22   -999     41      170      1    -999      *   0  0  0  0  0  0  0\n\
            2026 12 23   88     36      170      1    -999      *   0  0  0  0  0  0  0\n";
        let sun = read_sun(text);
        assert_eq!(sun.len(), 2);
        assert_eq!((sun[0].flux, sun[0].spots), (None, Some(41.0)));
        assert_eq!((sun[1].time, sun[1].flux), (DAY - 86_400.0, Some(88.0)));
    }
}
