//! Pages, and what can be done with one.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::newtypes::branded;
use crate::{
    AccessLevel, Icon, PageId, PageNode, PageOrder, PageTitle, ParentRef, Person, Timestamp,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PageState {
    Live,
    Trashed {
        at: Timestamp,
        /// `null` once that account is deleted.
        by: Option<Person>,
    },
}

/// A page without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Page {
    pub node: PageNode,
    pub state: PageState,
    /// `null` once that account is deleted.
    pub created_by: Option<Person>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewPage {
    pub parent: ParentRef,
    pub order: PageOrder,
    pub title: PageTitle,
    pub icon: Option<Icon>,
}

/// One change to a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum PageEdit {
    SetTitle { title: PageTitle },
    SetIcon { icon: Icon },
    ClearIcon,
}

/// Whether the caller agrees that a move changes who can see the page. `ask` refuses such a move with
/// `access_would_change`; `accept` makes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AccessChangeConsent {
    Ask,
    Accept,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MovePage {
    pub parent: ParentRef,
    pub order: PageOrder,
    pub access_change: AccessChangeConsent,
}

/// What happens to the pages below one that is duplicated: `none` leaves them out, `all` copies them too,
/// but for those with a restricted access list of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SubpageCopy {
    None,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DuplicatePage {
    pub subpages: SubpageCopy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DuplicatedPage {
    pub page: Page,
    /// How many restricted subpages were left out. Counts only those the caller can see.
    pub skipped_restricted: u32,
}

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

/// Where a page goes when it leaves the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum RestorePage {
    /// Back to where it was, with the access it had.
    Original,
    /// To the end of `parent`, by the rules of a move.
    Into {
        parent: ParentRef,
        access_change: AccessChangeConsent,
    },
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewPage::export_all(config)?;
    PageEdit::export_all(config)?;
    MovePage::export_all(config)?;
    DuplicatePage::export_all(config)?;
    DuplicatedPage::export_all(config)?;
    TrashPart::export_all(config)?;
    RestorePage::export_all(config)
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

    #[test]
    fn restoring_asks_for_consent_only_with_a_destination() {
        let original: RestorePage = serde_json::from_value(json!({ "to": "original" })).unwrap();
        assert_eq!(original, RestorePage::Original);
        let page = PageId::generate();
        let into = |consent| {
            serde_json::from_value::<RestorePage>(json!({
                "to": "into",
                "parent": { "in": "page", "page_id": page },
                "access_change": consent,
            }))
        };
        let parent = ParentRef::Page { page_id: page };
        let access_change = AccessChangeConsent::Ask;
        let wanted = RestorePage::Into {
            parent,
            access_change,
        };
        assert_eq!(into(json!("ask")).unwrap(), wanted);
        assert!(into(json!(null)).is_err());
    }
}
