//! Finding pages by what is on them.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::blocks::small_number;
use crate::body::left_out;
use crate::lists::up_to;
use crate::newtypes::wire_bytes;
use crate::parts::{InParts, wire_list};
use crate::text::{is_single_line, wire_text};
use crate::tree::{as_page_line, page_line};
use crate::{
    Day, PageId, PageNode, PageTitle, SaidPerson, SpaceId, SpaceName, TagId, TagName, Timestamp,
    UserId, WrongField,
};

wire_text! {
    /// What somebody typed into the search, as they typed it: white space at the end says that the last word
    /// is whole. May be empty.
    #[derive(Debug, Default)]
    SearchText {
        what: "text to search for",
        rule: "characters on one line",
        format: "single-line",
        chars: 0..=500,
        normalize: |raw| raw,
        accept: is_single_line,
        read: as_str,
        typescript: (type = "string"),
    }
}

/// Whether somebody is still typing. With `in_progress` the last word may be only the beginning of one.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum Typing {
    InProgress,
    #[default]
    Complete,
}

/// What comes first. `best` goes by how well a page fits; the others by when it was edited or made.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum SearchSort {
    #[default]
    Best,
    EditedNewest,
    EditedOldest,
    CreatedNewest,
    CreatedOldest,
}

/// Some days in UTC: from a first one, to a last one, or between two. The named ones are part of it, and there is always
/// one, because only `DaySpan::read` makes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DaySpan {
    from: Option<Day>,
    to: Option<Day>,
}

impl DaySpan {
    /// What two fields of a request mean. `None` if neither says anything.
    fn read(
        from: Option<Day>,
        to: Option<Day>,
        backwards: WrongField,
    ) -> Result<Option<Self>, WrongField> {
        if from.zip(to).is_some_and(|(from, to)| from > to) {
            return Err(backwards);
        }
        let is_said = from.is_some() || to.is_some();
        Ok(is_said.then_some(Self { from, to }))
    }

    /// The first day, if the days do not begin with the calendar.
    #[must_use]
    pub fn from(self) -> Option<Day> {
        self.from
    }

    /// The last day, if they have an end.
    #[must_use]
    pub fn to(self) -> Option<Day> {
        self.to
    }
}

wire_bytes! {
    /// A place in the results of a search. Send back what `next` says, with the same search.
    SearchCursor {
        bytes: 33,
        digits: 66,
        pattern: "^[0-9a-f]{66}$",
        what: "a place in the results of a search",
    }
}

/// By what a page has its place in the results. Of two pages with the same rank the one with the lower id
/// comes first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SearchRank {
    Best {
        certainty: SearchCertainty,
        score: f64,
    },
    /// Microseconds since 1970.
    Date { at: i64 },
}

/// What a [`SearchCursor`] is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchPlace {
    /// When the first part was asked for, in seconds since 1970. A page loses a little of its score with every
    /// second, so all parts have to be of the same moment.
    pub as_of: i64,
    /// Of the last page of the part before.
    pub rank: SearchRank,
    pub page_id: PageId,
}

impl From<SearchPlace> for SearchCursor {
    fn from(place: SearchPlace) -> Self {
        let (kind, rank) = match place.rank {
            SearchRank::Best {
                certainty: SearchCertainty::Complete,
                score,
            } => (0, score.to_be_bytes()),
            SearchRank::Best {
                certainty: SearchCertainty::Guessed,
                score,
            } => (1, score.to_be_bytes()),
            SearchRank::Date { at } => (2, at.to_be_bytes()),
        };
        let as_of = place.as_of.to_be_bytes();
        let mut bytes = [0; Self::BYTES];
        bytes.copy_from_slice(&[&[kind][..], &rank, &as_of, place.page_id.0.as_bytes()].concat());
        Self(bytes)
    }
}

impl SearchCursor {
    /// What it was made of. `None` for one that no server has made.
    #[must_use]
    pub fn read(self) -> Option<SearchPlace> {
        let (kind, rest) = self.0.split_first()?;
        let (rank, rest) = rest.split_first_chunk::<8>()?;
        let (as_of, id) = rest.split_first_chunk::<8>()?;
        let best = |certainty| {
            let score = f64::from_be_bytes(*rank);
            score
                .is_finite()
                .then_some(SearchRank::Best { certainty, score })
        };
        Some(SearchPlace {
            as_of: i64::from_be_bytes(*as_of),
            rank: match kind {
                0 => best(SearchCertainty::Complete)?,
                1 => best(SearchCertainty::Guessed)?,
                2 => SearchRank::Date {
                    at: i64::from_be_bytes(*rank),
                },
                _ => return None,
            },
            page_id: PageId(Uuid::from_slice(id).ok()?),
        })
    }
}

/// What to search for, and where. Nothing of it is needed: without any of it, it is a list of the pages that were edited
/// last. A page has to fit everything that is said. Of the things in one list it has to fit one, and `tags` and `tag_ids`
/// are one list, as are `created_by` and `created_by_ids`. One that names something the reader cannot see fits no page.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchRequest {
    /// The words to look for.
    #[serde(default, deserialize_with = "left_out")]
    pub text: SearchText,
    /// Left out, it is `complete`.
    #[serde(default, deserialize_with = "left_out")]
    pub typing: Typing,
    /// Below one of these pages, at any depth.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub below_page_ids: Vec<PageId>,
    /// In one of these spaces.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub space_ids: Vec<SpaceId>,
    /// With one of these tags, from `list_tags`.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub tag_ids: Vec<TagId>,
    /// With one of the tags of these names.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub tags: Vec<TagName>,
    /// Made by one of these people, from `list_members`.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub created_by_ids: Vec<UserId>,
    /// Made by one of these: `me`, email addresses or whole names.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub created_by: Vec<SaidPerson>,
    /// Edited last on this day (UTC) or later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub edited_from: Option<Day>,
    /// Edited last on this day or before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub edited_to: Option<Day>,
    /// Made on this day or later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub created_from: Option<Day>,
    /// Made on this day or before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub created_to: Option<Day>,
    /// `true`: only in titles and other names.
    #[serde(default, deserialize_with = "left_out")]
    pub title_only: bool,
    /// `best` by default.
    #[serde(default, deserialize_with = "left_out")]
    pub sort: SearchSort,
    /// The `next` of the answer before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after: Option<SearchCursor>,
    /// 1 to 20 pages; 20 by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub limit: Option<SearchLimit>,
}

impl SearchRequest {
    /// How many things one of its lists names at most.
    pub const MAX_NAMED: usize = 20;

    /// On which days a page was edited last.
    ///
    /// # Errors
    ///
    /// If they end before they begin.
    pub fn edited(&self) -> Result<Option<DaySpan>, WrongField> {
        let backwards = WrongField {
            field: "edited_from",
            message: "`edited_from` is after `edited_to`: no day is between them",
        };
        DaySpan::read(self.edited_from, self.edited_to, backwards)
    }

    /// On which days it was made.
    ///
    /// # Errors
    ///
    /// If they end before they begin.
    pub fn created(&self) -> Result<Option<DaySpan>, WrongField> {
        let backwards = WrongField {
            field: "created_from",
            message: "`created_from` is after `created_to`: no day is between them",
        };
        DaySpan::read(self.created_from, self.created_to, backwards)
    }
}

fn some_things<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    json: D,
) -> Result<Vec<T>, D::Error> {
    up_to(json, SearchRequest::MAX_NAMED, "of them")
}

/// How a piece of text is shown: `matched` is what somebody looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Emphasis {
    Plain,
    Matched,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TextPart {
    pub text: String,
    pub emphasis: Emphasis,
}

/// Whether the text of a page goes on where a snippet of it ends: `cut` if it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Whole,
    Cut,
}

/// A piece of the text of a page, around what was found in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchSnippet {
    pub parts: Vec<TextPart>,
    pub start: Edge,
    pub end: Edge,
    /// The heading that it stands under, which `read_page` takes as its `heading`; `null` if there is none above it.
    pub heading: Option<String>,
}

/// Why a page is in the results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum SearchReason {
    AsTyped,
    /// Some words were read as others that are written alike.
    Respelled,
    /// These words are not on the page.
    Without {
        words: Vec<String>,
    },
    /// It says something like what was typed, in whatever words.
    ByMeaning,
}

impl SearchReason {
    /// Whether the page has all of the words, near each other or far apart, as they were typed or as they were read.
    #[must_use]
    pub const fn has_all_words(&self) -> bool {
        match self {
            Self::AsTyped | Self::Respelled => true,
            Self::Without { .. } | Self::ByMeaning => false,
        }
    }
}

/// Whether a page is sure to have all that was typed. What lacks a word comes after every page that has all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SearchCertainty {
    /// It has every word as typed, or in a form that is certainly the same word, or a page that it is in has it in its
    /// title. In a long text the words are near each other.
    Complete,
    /// Something is taken for what was typed, or missing (see `reason`), or the words are far apart in a long text.
    Guessed,
}

/// How much of a page can be searched. `in_part`: it is very long, and only what comes first is found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SearchCoverage {
    Whole,
    InPart,
}

/// Where a page has something of what was looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum FoundIn {
    Title,
    /// Another name of it: see `found_as`.
    OtherName,
    Heading,
    Text,
    /// The name of a tag.
    Tag,
    /// What somebody said about it: `list_comment_threads` has it.
    Comment,
    /// The title of a page that it is in.
    PageAbove,
    /// The name of whoever made it.
    Author,
}

/// A step on the way down to a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum PathStep {
    Space {
        name: SpaceName,
    },
    Page {
        title: PageTitle,
    },
    /// Something that the reader cannot open, one or several.
    Hidden,
}

page_line! {
    /// A page that was found.
    pub struct SearchHit {
        /// The title once more, cut where what was found begins and ends.
        pub title_parts: Vec<TextPart>,
        /// The other name of the page that fits better than its title; `null` if none does.
        pub found_as: Option<Vec<TextPart>>,
        /// From the space down, without the page itself.
        pub path: Vec<PathStep>,
        /// `null` if nothing in the text of the page was found.
        pub snippet: Option<SearchSnippet>,
        pub reason: SearchReason,
        pub certainty: SearchCertainty,
        pub coverage: SearchCoverage,
        /// Where it was found, the places that say most first.
        pub found_in: Vec<FoundIn>,
        /// How many words the text of the page has, about.
        pub words: u32,
        /// Where a browser opens the page.
        pub url: String,
    }
}

/// Why and where a page was found: what its line in the results has beside the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundBy {
    pub title_parts: Vec<TextPart>,
    pub found_as: Option<Vec<TextPart>>,
    pub path: Vec<PathStep>,
    pub snippet: Option<SearchSnippet>,
    pub reason: SearchReason,
    pub certainty: SearchCertainty,
    pub coverage: SearchCoverage,
    pub found_in: Vec<FoundIn>,
    pub words: u32,
    pub url: String,
}

impl SearchHit {
    #[must_use]
    pub fn new(page: PageNode, found: FoundBy) -> Self {
        let FoundBy {
            title_parts,
            found_as,
            path,
            snippet,
            reason,
            certainty,
            coverage,
            found_in,
            words,
            url,
        } = found;
        as_page_line!(
            PageNode {} = page;
            SearchHit { title_parts, found_as, path, snippet, reason, certainty, coverage, found_in, words, url }
        )
    }
}

/// How a word was read, if not as it was typed. Every word is on a page of this part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ReadAs {
    pub typed: String,
    pub words: Vec<String>,
}

/// How the text of a search was understood, where that may not be what was meant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct QueryRead {
    /// Common words that no page has to have.
    pub ignored: Vec<String>,
    /// What stood behind a dash: a page that has it is not in the answer.
    pub excluded: Vec<String>,
    /// Words, and words in quotes, that no page has as they were typed.
    pub not_found: Vec<String>,
}

/// How many pages have all that was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "counted", rename_all = "snake_case")]
pub enum SearchCount {
    All {
        pages: u32,
    },
    /// So many, and maybe more: they were not all looked at.
    AtLeast {
        pages: u32,
    },
}

/// Whether the reader can find every page that they can open. It says nothing about others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "index", rename_all = "snake_case")]
pub enum IndexState {
    Ready,
    /// Not yet: the index is being made, or is behind.
    Building,
}

/// What is known of what the pages mean, for `similar`. It is about pages that the reader can open, and about no others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum MeaningState {
    /// This server does not know it.
    Off,
    /// Not looked at, because somebody is still typing. The same search asks for it with `complete`.
    NotAsked,
    /// Never looked at for this search: it is about exact words, titles or an order by date, it is a later part, or it is
    /// three letters or less that are on no page.
    Never,
    Ready,
    /// Some pages were not read yet: all of them after it was turned on, or one that was made a minute ago.
    Building,
    /// There are too many: only those that were edited last were looked at.
    InPart,
    /// It would have taken too long.
    Busy,
}

/// The same for all pages of the workspace, for its admins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "index", rename_all = "snake_case")]
pub enum IndexProgress {
    Ready,
    Building { percent: u32 },
}

/// A space whose name was found. Its pages are not in the results for that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct FoundSpace {
    pub id: SpaceId,
    pub name: SpaceName,
}

wire_list! {
    /// The pages that were found.
    SearchResponse of SearchHit, after SearchCursor, at most 20, {
        /// Spaces whose name fits the words, the best first, at most 5. Only in the first part of a `complete` search that
        /// is limited to nothing, and left out if there are none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        spaces: Vec<FoundSpace>,
        read_as: Vec<ReadAs>,
        query: QueryRead,
        /// Only pages that the reader can see are counted.
        complete: SearchCount,
        index: IndexState,
        /// Pages that say something like the text in other words, the nearest first, at most 5. They may have none of the
        /// words, and are beside `items`: one that is a guess there can be here too. Left out if there are none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        similar: Vec<SearchHit>,
        meaning: MeaningState,
    }
}

impl SearchResponse {
    /// The most spaces that are named beside the pages.
    pub const MAX_SPACES: usize = 5;
    /// The most pages in `similar`.
    pub const MAX_SIMILAR: usize = 5;
}

small_number! {
    /// How many pages a search gives at once.
    SearchLimit(u16, "u16"), "the limit of a search", 1..=20
}

const _: () = assert!(SearchLimit::MAX.get() == <SearchResponse as InParts>::MOST);

/// The search index of a workspace. How many pages it has is not said: an admin would learn how many private ones
/// there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchIndexInfo {
    pub state: IndexProgress,
    pub size_kib: u32,
    /// When something was last written to it; `null` if nothing was since the server started.
    pub written_at: Option<Timestamp>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SearchRequest::export_all(config)?;
    SearchResponse::export_all(config)?;
    SearchIndexInfo::export_all(config)
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
