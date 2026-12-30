//! Pages, and what can be done with one.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::body::left_out;
use crate::sent_file::sent_files;
use crate::tags::some_tags_if_any;
use crate::{
    AndFiles, Icon, ListEnd, MarkdownLoss, NewPlace, OldPlace, PageId, PageNode, PageTitle,
    PathStep, Person, PlaceWas, ReadersChange, SaidPlace, SentFile, SpaceId, TagName, Timestamp,
    WrongBody,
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

/// Whether a page is in the trash, for whoever reads its text. [`PageState`] says since when, and by whom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum LiveOrTrashed {
    Live,
    Trashed,
}

/// A page without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Page {
    pub node: PageNode,
    pub state: PageState,
    /// `null` once that account is deleted.
    pub created_by: Option<Person>,
    pub created_at: Timestamp,
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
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
    /// The names of tags to put on it. A tag that is not there yet is made.
    #[serde(
        default,
        deserialize_with = "some_tags_if_any",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub tags: Option<Vec<TagName>>,
    /// Files for the text, up to 10. It shows one as `![a map](file:0)` or `[the plan](file:1)`, by its place in this list,
    /// and those that it does not name go to its end.
    #[serde(
        default,
        deserialize_with = "sent_files",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub files: Vec<SentFile>,
}

/// A page to make, in the one place where it goes. See [`NewPage`], which is how a request says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageDraft {
    pub place: NewPlace,
    pub title: PageTitle,
    pub icon: Option<Icon>,
    pub tags: Vec<TagName>,
}

/// The same with the text that it is made with, if there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageAndText {
    pub page: PageDraft,
    pub markdown: Option<String>,
}

impl TryFrom<NewPage> for AndFiles<PageAndText> {
    type Error = WrongBody;

    fn try_from(said: NewPage) -> Result<Self, WrongBody> {
        let NewPage {
            title,
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
            icon,
            markdown,
            tags,
            files,
        } = said;
        let place = SaidPlace {
            parent_page_id,
            space_id,
            before_page_id,
            after_page_id,
            position,
        };
        let page = PageDraft {
            place: place.read_one()?,
            title,
            icon,
            tags: tags.unwrap_or_default(),
        };
        Self::of(PageAndText { page, markdown }, files)
    }
}

/// Without a text.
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
            markdown: None,
            tags: (!draft.tags.is_empty()).then_some(draft.tags),
            files: Vec::new(),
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
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
    /// What the `markdown` said and a page cannot hold. Only there if the page was made with some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub lost: Option<Vec<MarkdownLoss>>,
    /// The names of its tags. Only there if the page was made with some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub tags: Option<Vec<TagName>>,
    /// The line that shows each of the `files`, in their order. Left out if none came.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

impl CreatedPage {
    #[must_use]
    pub fn new(
        page: Page,
        lost: Option<Vec<MarkdownLoss>>,
        tags: Vec<TagName>,
        files: Vec<String>,
    ) -> Self {
        let Page {
            node,
            state,
            created_by,
            created_at,
            path,
            url,
        } = page;
        Self {
            node,
            state,
            created_by,
            created_at,
            path,
            url,
            lost,
            tags: (!tags.is_empty()).then_some(tags),
            files,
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
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// Where a browser opens the page.
    pub url: String,
    /// Who reads the page now and who did before. Only there if the page takes its access from another place now. It
    /// says nothing about pages below that have lists of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub readers: Option<ReadersChange>,
    /// Where it was before. Send it as a move to undo this one. Left out if the caller cannot see what that was in, if
    /// that is in the trash, and for a page that came out of the trash to where it had been.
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
            path,
            url,
        } = page;
        Self {
            node,
            state,
            created_by,
            created_at,
            path,
            url,
            readers,
            was: was.map(PlaceWas::from),
        }
    }
}

/// What happens to the pages below one that is duplicated: `none` leaves them out, `all` copies them too,
/// but for those with a restricted access list of their own.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum SubpageCopy {
    #[default]
    None,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DuplicatePage {
    /// Left out, it is `none`.
    #[serde(default, deserialize_with = "left_out")]
    pub subpages: SubpageCopy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DuplicatedPage {
    pub page: Page,
    /// How many restricted subpages were left out. Counts only those the caller can see.
    pub skipped_restricted: u32,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    NewPage::export_all(config)?;
    CreatedPage::export_all(config)?;
    MovedPage::export_all(config)?;
    DuplicatePage::export_all(config)?;
    DuplicatedPage::export_all(config)
}
