//! Pages, and what can be done with one.

use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::lists::a_few;
use crate::newtypes::branded;
use crate::{
    AccessLevel, Icon, ListEnd, MarkdownLoss, NewPlace, OldPlace, PageId, PageNode, PageTitle,
    Person, PlaceWas, ReadersChange, SaidPlace, SpaceId, Timestamp, WrongField,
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

/// A page to make. Where it goes is said as in [`MovePage`](crate::MovePage): with `parent_page_id` or `space_id`, or with
/// `before_page_id` or `after_page_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewPage {
    pub title: PageTitle,
    /// The page to put it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub parent_page_id: Option<PageId>,
    /// The space to put it in, at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub space_id: Option<SpaceId>,
    /// The page to put it directly before, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub before_page_id: Option<PageId>,
    /// The page to put it directly after, in whatever that one is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after_page_id: Option<PageId>,
    /// Where in the page or the space. Left out, it is `last`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub position: Option<ListEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub icon: Option<Icon>,
    /// The text of the page, as Markdown. Left out, the page is empty. Do not repeat the title in it: a first heading that
    /// says the same is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, max_length = 1_048_576)]
    #[ts(optional)]
    pub markdown: Option<String>,
}

/// A page to make, in the one place where it goes. See [`NewPage`], which is how a request says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageDraft {
    pub place: NewPlace,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub markdown: Option<String>,
}

impl TryFrom<NewPage> for PageDraft {
    type Error = WrongField;

    fn try_from(said: NewPage) -> Result<Self, WrongField> {
        let NewPage {
            title,
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            icon,
            markdown,
        } = said;
        let place = SaidPlace {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
        };
        Ok(Self {
            place: place.read_one()?,
            title,
            icon,
            markdown,
        })
    }
}

impl From<PageDraft> for NewPage {
    fn from(draft: PageDraft) -> Self {
        let place = SaidPlace::from(draft.place);
        Self {
            title: draft.title,
            parent_page_id: place.parent_page_id,
            space_id: place.space_id,
            before_page_id: place.before_page_id,
            after_page_id: place.after_page_id,
            position: place.position,
            icon: draft.icon,
            markdown: draft.markdown,
        }
    }
}

/// A page that was made just now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CreatedPage {
    pub node: PageNode,
    pub state: PageState,
    pub created_by: Option<Person>,
    pub created_at: Timestamp,
    /// What the `markdown` said and a page cannot hold. Only there if the page was made with some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub lost: Option<Vec<MarkdownLoss>>,
}

impl CreatedPage {
    #[must_use]
    pub fn new(page: Page, lost: Option<Vec<MarkdownLoss>>) -> Self {
        let Page {
            node,
            state,
            created_by,
            created_at,
        } = page;
        Self {
            node,
            state,
            created_by,
            created_at,
            lost,
        }
    }
}

/// A page in the place where it was just put.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct MovedPage {
    pub node: PageNode,
    pub state: PageState,
    pub created_by: Option<Person>,
    pub created_at: Timestamp,
    /// Who reads the page now and who did before. Only there if the page takes its access from another place now. It
    /// says nothing about pages below that have lists of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub readers: Option<ReadersChange>,
    /// Where it was before. Send it as a move to undo this one. Left out if the caller cannot see what that was in, and
    /// for a page that came out of the trash to where it had been.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub was: Option<PlaceWas>,
}

impl MovedPage {
    #[must_use]
    pub fn new(page: Page, readers: Option<ReadersChange>, was: Option<OldPlace>) -> Self {
        let Page {
            node,
            state,
            created_by,
            created_at,
        } = page;
        Self {
            node,
            state,
            created_by,
            created_at,
            readers,
            was: was.map(PlaceWas::from),
        }
    }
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

/// Pages to put in the trash together: all of them, or none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TrashPages {
    /// 1 to 100. One that is below another one of them goes along with that, and comes back with it.
    #[serde(deserialize_with = "some_pages")]
    pub page_ids: Vec<PageId>,
}

impl TrashPages {
    /// How many pages one request names.
    pub const MAX_PAGES: usize = 100;
}

fn some_pages<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<PageId>, D::Error> {
    a_few(json, 1..=TrashPages::MAX_PAGES, "pages at a time")
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewPage::export_all(config)?;
    CreatedPage::export_all(config)?;
    MovedPage::export_all(config)?;
    DuplicatePage::export_all(config)?;
    DuplicatedPage::export_all(config)?;
    TrashPart::export_all(config)?;
    TrashPages::export_all(config)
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
    fn one_to_a_hundred_pages_go_to_the_trash_together() {
        let read = |count| {
            let page_ids = vec![PageId::generate(); count];
            serde_json::from_value::<TrashPages>(json!({ "page_ids": page_ids }))
        };
        for (count, is_fine) in [(0, false), (1, true), (100, true), (101, false)] {
            assert_eq!(read(count).is_ok(), is_fine, "{count}");
        }
    }
}
