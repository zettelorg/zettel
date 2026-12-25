//! Points in time.

use serde::{Deserialize, Deserializer, Serialize};
use time::{OffsetDateTime, UtcOffset};
use ts_rs::TS;
use utoipa::ToSchema;

/// A point in time: RFC 3339 in UTC, such as `2026-12-25T15:00:00.5Z`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(transparent)]
#[schema(value_type = String, format = "date-time")]
#[ts(type = "string")]
pub struct Timestamp(
    #[serde(
        serialize_with = "time::serde::rfc3339::serialize",
        deserialize_with = "in_utc"
    )]
    OffsetDateTime,
);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timestamp_is_written_in_utc() {
        let read: Timestamp = serde_json::from_str(r#""2026-12-25T16:30:00.25+01:30""#).unwrap();
        assert_eq!(
            serde_json::to_string(&read).unwrap(),
            r#""2026-12-25T15:00:00.25Z""#
        );
        assert_eq!(Timestamp::from(OffsetDateTime::from(read)), read);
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
