//! Pages, and what can be done with one.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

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
    TrashedPage::export_all(config)?;
    RestorePage::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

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
