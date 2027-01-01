//! Points in time, and days.

use std::num::NonZeroU8;

use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use time::format_description::well_known::Iso8601;
use time::format_description::well_known::iso8601::{Config, EncodedConfig, TimePrecision};
use time::{Date, OffsetDateTime, UtcOffset};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::branded;

/// A point in time: RFC 3339 in UTC, always with six digits after the second, such as
/// `2026-12-25T15:00:00.500000Z`. So two of them compare as text the way they do in time.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(transparent)]
#[schema(value_type = String, format = "date-time")]
#[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
pub struct Timestamp(
    #[serde(serialize_with = "fixed_width", deserialize_with = "in_utc")] OffsetDateTime,
);

branded!(Timestamp);

/// Microseconds, which is what Postgres stores.
const FORMAT: EncodedConfig = Config::DEFAULT
    .set_time_precision(TimePrecision::Second {
        decimal_digits: NonZeroU8::new(6),
    })
    .encode();

fn fixed_width<S: Serializer>(at: &OffsetDateTime, json: S) -> Result<S::Ok, S::Error> {
    let text = at.format(&Iso8601::<FORMAT>).map_err(S::Error::custom)?;
    json.serialize_str(&text)
}

/// Reads any offset, and keeps the same instant in UTC.
fn in_utc<'de, D: Deserializer<'de>>(json: D) -> Result<OffsetDateTime, D::Error> {
    time::serde::rfc3339::deserialize(json).map(to_utc)
}

/// `at` in UTC. Only an instant at the very end of the calendar has no UTC form; it stays as it is.
fn to_utc(at: OffsetDateTime) -> OffsetDateTime {
    at.checked_to_offset(UtcOffset::UTC).unwrap_or(at)
}

impl From<OffsetDateTime> for Timestamp {
    fn from(at: OffsetDateTime) -> Self {
        Self(to_utc(at))
    }
}

impl From<Timestamp> for OffsetDateTime {
    fn from(at: Timestamp) -> Self {
        at.0
    }
}

/// A day in UTC, such as `2026-12-25`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(transparent)]
#[schema(value_type = String, format = "date")]
#[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
pub struct Day(#[serde(serialize_with = "date", deserialize_with = "from_date")] Date);

branded!(Day);

fn date<S: Serializer>(day: &Date, json: S) -> Result<S::Ok, S::Error> {
    let text = day.format(&Iso8601::DATE).map_err(S::Error::custom)?;
    json.serialize_str(&text)
}

fn from_date<'de, D: Deserializer<'de>>(json: D) -> Result<Date, D::Error> {
    let text = String::deserialize(json)?;
    // The parser also takes the day out of a longer text, and reads a day by its week (`2026-W52-5`). A day has
    // one form here: four digits, two and two.
    let is_written_so = text.bytes().enumerate().all(|(at, byte)| match at {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    if text.len() != "2026-12-25".len() || !is_written_so {
        return Err(serde::de::Error::custom("not a day such as 2026-12-25"));
    }
    Date::parse(&text, &Iso8601::DATE).map_err(serde::de::Error::custom)
}

impl Day {
    /// The day that is written so, as `2026-12-25`.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_value(text.into()).ok()
    }

    /// So many days after this one, or before it. Nothing outside of the calendar.
    #[must_use]
    pub fn plus(self, days: i32) -> Option<Self> {
        let day = self.0.checked_add(time::Duration::days(i64::from(days)))?;
        (0..=9999).contains(&day.year()).then_some(Self(day))
    }
}

impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (year, month, day) = self.0.to_calendar_date();
        write!(f, "{year:04}-{:02}-{day:02}", u8::from(month))
    }
}

impl From<Date> for Day {
    fn from(day: Date) -> Self {
        Self(day)
    }
}

impl From<Day> for Date {
    fn from(day: Day) -> Self {
        day.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_a_day() {
        let day: Day = serde_json::from_str(r#""2026-12-25""#).unwrap();
        assert_eq!(serde_json::to_string(&day).unwrap(), r#""2026-12-25""#);
        for bad in [
            r#""""#,
            r#""2026-02-30""#,
            r#""2026-12-25T15:00:00Z""#,
            "20261225",
            // Other ways to write a day that ISO 8601 has: by its week, by its number in the year, without the
            // dashes, and with something after it.
            r#""2026-W52-5""#,
            r#""2026-359""#,
            r#""2026-359  ""#,
            r#""20261225""#,
            r#""  20261225""#,
            r#""2026-12-25Z""#,
            r#""2026-12-2 ""#,
            r#""+026-12-25""#,
            r#""2026/12/25""#,
        ] {
            assert!(serde_json::from_str::<Day>(bad).is_err(), "{bad}");
        }
        // The first and the last that there are.
        for day in [r#""0000-01-01""#, r#""9999-12-31""#] {
            let read: Day = serde_json::from_str(day).unwrap();
            assert_eq!(serde_json::to_string(&read).unwrap(), day);
        }
    }

    #[test]
    fn a_day_is_written_as_it_is_read() {
        for text in ["0000-01-01", "2026-12-25", "9999-12-31"] {
            assert_eq!(Day::read(text).unwrap().to_string(), text);
        }
        assert_eq!(Day::read("2026-12-5"), None);
        let last = Day::read("2026-12-31").unwrap();
        assert_eq!(last.plus(1).unwrap().to_string(), "2027-01-01");
        assert_eq!(last.plus(-365).unwrap().to_string(), "2025-12-31");
        assert_eq!(Day::read("9999-12-31").unwrap().plus(1), None);
        assert_eq!(Day::read("0000-01-01").unwrap().plus(-1), None);
    }

    #[test]
    fn a_timestamp_is_written_in_utc() {
        let read: Timestamp = serde_json::from_str(r#""2026-12-25T16:30:00.25+01:30""#).unwrap();
        assert_eq!(
            serde_json::to_string(&read).unwrap(),
            r#""2026-12-25T15:00:00.250000Z""#
        );
        assert_eq!(Timestamp::from(OffsetDateTime::from(read)), read);
    }

    #[test]
    fn timestamps_sort_as_text() {
        let written = [
            "2026-12-25T15:00:00Z",
            "2026-12-25T15:00:00.000001Z",
            "2026-12-25T15:00:00.1Z",
            "2026-12-25T15:00:01Z",
            "2027-01-01T00:00:00Z",
        ]
        .map(|text| {
            let at: Timestamp = serde_json::from_value(text.into()).unwrap();
            serde_json::to_string(&at).unwrap()
        });
        assert!(written.is_sorted(), "{written:?}");
        assert!(written.iter().all(|text| text.len() == written[0].len()));
    }

    #[test]
    fn anything_else_is_refused() {
        for bad in [
            r#""""#,
            r#""2026-12-25""#,
            r#""2026-12-25T15:00:00""#,
            "1766674800",
        ] {
            assert!(serde_json::from_str::<Timestamp>(bad).is_err(), "{bad}");
        }
    }
}
