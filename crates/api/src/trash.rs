//! The trash: what is in it. What goes there together is in `several.rs`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::moments::moment_cursor;
use crate::parts::wire_list;
use crate::{AccessLevel, Icon, PageId, PageKind, PageTitle, Person, Timestamp};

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
    pub kind: PageKind,
    pub at: Timestamp,
    /// `null` once that account is deleted.
    pub by: Option<Person>,
    pub level: AccessLevel,
    pub restore: RestorePlace,
}

wire_list! {
    /// The trash, newest first.
    TrashPart of TrashedPage, after TrashCursor, at most 500
}

moment_cursor! {
    /// A place in the trash. Send back what `next` says. It holds the time as well as the page, so it still
    /// works when that page has left the trash.
    TrashCursor, "trash-cursor";
    #[error("a place in the trash must be the `next` of a part of it")]
    TrashCursorError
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
