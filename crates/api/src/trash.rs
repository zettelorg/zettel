//! The trash: what is in it. What goes there together is in `several.rs`.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::newtypes::branded;
use crate::{AccessLevel, Icon, PageId, PageTitle, Person, Timestamp};

/// What it takes to get a page out of the trash. `original`: it can go back to where it was. `choose`: the
/// page above it is in the trash or gone, so it needs a new place. `not_allowed`: the reader may not
/// change the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum RestorePlace {
    Original,
    Choose,
    NotAllowed,
}

/// A line of the trash. Pages that went there together with one above them are not listed, unless
/// the reader cannot see that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TrashedPage {
    pub id: PageId,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub at: Timestamp,
    /// `null` once that account is deleted.
    pub by: Option<Person>,
    pub level: AccessLevel,
    pub restore: RestorePlace,
}

/// Up to 500 lines of the trash, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TrashPart {
    pub pages: Vec<TrashedPage>,
    /// Where this part ends, to ask for the next one with; `null` on the last part.
    pub next: Option<TrashCursor>,
}

/// A place in the trash. Send back what `next` says. It holds the time as well as the page, so it still
/// works when that page has left the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, format = "trash-cursor")]
#[ts(as = "<Self as crate::newtypes::Branded>::Brand")]
pub struct TrashCursor((Timestamp, PageId));

impl TrashCursor {
    /// After the page `page_id`, which went to the trash at `at`.
    #[must_use]
    pub fn after(at: Timestamp, page_id: PageId) -> Self {
        Self((at, page_id))
    }

    #[must_use]
    pub fn at(self) -> Timestamp {
        self.0.0
    }

    #[must_use]
    pub fn page_id(self) -> PageId {
        self.0.1
    }
}

branded!(TrashCursor);

/// Why text is no [`TrashCursor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a place in the trash must be the `next` of a part of it")]
pub struct TrashCursorError;

impl From<TrashCursor> for String {
    /// The time in microseconds, which is all that Postgres stores, and the page.
    fn from(cursor: TrashCursor) -> Self {
        let micros = OffsetDateTime::from(cursor.at()).unix_timestamp_nanos() / 1000;
        format!("{micros}_{}", cursor.page_id().0)
    }
}

impl TryFrom<String> for TrashCursor {
    type Error = TrashCursorError;

    fn try_from(text: String) -> Result<Self, TrashCursorError> {
        let read = || {
            let (micros, page) = text.split_once('_')?;
            let nanos = i128::from(micros.parse::<i64>().ok()?) * 1000;
            let at = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
            Some(Self::after(at.into(), PageId(Uuid::try_parse(page).ok()?)))
        };
        // One place is written in one way.
        read()
            .filter(|cursor| String::from(*cursor) == text)
            .ok_or(TrashCursorError)
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    TrashPart::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_place_in_the_trash_is_read_as_it_is_written() {
        let page = "0190a0f5-7c1e-7b52-8a43-1f0e6b9d2c11";
        let place = |text: &str| serde_json::from_value::<TrashCursor>(json!(text));
        let text = format!("1766674800500001_{page}");
        let read = place(&text).unwrap();
        let at = serde_json::to_value(read.at()).unwrap();
        assert_eq!(at, json!("2025-12-25T15:00:00.500001Z"));
        assert_eq!(read.page_id().0.to_string(), page);
        assert_eq!(serde_json::to_value(read).unwrap(), json!(text));
        for bad in [
            "",
            page,
            &format!("_{page}"),
            &format!("+1_{page}"),
            &format!("9223372036854775807_{page}"),
            &format!("99999999999999999999_{page}"),
            &format!("1_{}", page.to_uppercase()),
            "1_2",
        ] {
            assert!(place(bad).is_err(), "{bad}");
        }
    }
}
