//! Finding pages by what is on them.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::lists::a_few;
use crate::newtypes::wire_bytes;
use crate::text::{is_single_line, wire_text};
use crate::{Day, PageId, PageNode, PageTitle, SpaceId, SpaceName, TagId, Timestamp, UserId};

wire_text! {
    /// What somebody typed into the search, as they typed it: white space at the end says that the last word
    /// is whole. May be empty.
    #[derive(Debug)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum Typing {
    InProgress,
    Complete,
}

/// What comes first. `best` goes by how well a page fits; the others by when it was edited or made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SearchSort {
    Best,
    EditedNewest,
    EditedOldest,
    CreatedNewest,
    CreatedOldest,
}

/// Which pages to look at. One that names something the reader cannot see leaves nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "filter", rename_all = "snake_case")]
pub enum SearchFilter {
    /// Pages below this one, at any depth.
    Below {
        page_id: PageId,
    },
    Space {
        space_id: SpaceId,
    },
    Tag {
        tag_id: TagId,
    },
    CreatedBy {
        user_id: UserId,
    },
    Edited {
        within: DateRange,
    },
    Created {
        within: DateRange,
    },
    /// Looks for the words in titles and other names only.
    TitleOnly,
}

/// Some days, in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "range", rename_all = "snake_case")]
pub enum DateRange {
    Today,
    LastDays {
        days: u32,
    },
    /// Both days are part of it.
    Between {
        from: Day,
        to: Day,
    },
}

wire_bytes! {
    /// A place in the results of a search. Send back what `next` says, with the same search.
    SearchCursor {
        bytes: 24,
        digits: 48,
        pattern: "^[0-9a-f]{48}$",
        what: "a place in the results of a search",
    }
}

impl SearchCursor {
    const RANK_BYTES: usize = 8;

    /// After the page `page_id`. `rank` is the score or the date that the results are sorted by, in whatever
    /// form the search gives it.
    #[must_use]
    pub fn after(rank: [u8; 8], page_id: PageId) -> Self {
        let mut bytes = [0; Self::BYTES];
        bytes[..Self::RANK_BYTES].copy_from_slice(&rank);
        bytes[Self::RANK_BYTES..].copy_from_slice(page_id.0.as_bytes());
        Self(bytes)
    }

    #[must_use]
    pub fn rank(self) -> [u8; 8] {
        let [a, b, c, d, e, f, g, h, ..] = self.0;
        [a, b, c, d, e, f, g, h]
    }

    #[must_use]
    pub fn page_id(self) -> PageId {
        let [_, _, _, _, _, _, _, _, id @ ..] = self.0;
        PageId(Uuid::from_bytes(id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchRequest {
    pub text: SearchText,
    pub typing: Typing,
    /// At most 20. Filters of one kind widen each other, and different kinds narrow.
    #[serde(deserialize_with = "some_filters")]
    pub filters: Vec<SearchFilter>,
    pub sort: SearchSort,
    /// The `next` of the part before this one; `null` for the first part.
    pub after: Option<SearchCursor>,
}

impl SearchRequest {
    pub const MAX_FILTERS: usize = 20;
}

fn some_filters<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<SearchFilter>, D::Error> {
    a_few(json, 0..=SearchRequest::MAX_FILTERS, "filters")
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
    /// Something that the reader cannot open.
    Hidden,
}

/// A page that was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchHit {
    pub page: PageNode,
    pub title: Vec<TextPart>,
    /// The other name of the page that fits better than its title; `null` if none does.
    pub name: Option<Vec<TextPart>>,
    /// From the space down, without the page itself.
    pub path: Vec<PathStep>,
    /// `null` if nothing in the text of the page was found.
    pub snippet: Option<SearchSnippet>,
    pub reason: SearchReason,
}

/// How a word was read, if not as it was typed. Every word is on a page of this part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ReadAs {
    pub typed: String,
    pub words: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "index", rename_all = "snake_case")]
pub enum IndexState {
    Ready,
    /// Not every page can be found yet.
    Building {
        percent: u32,
    },
}

/// Up to 20 pages. There is no total: it would count pages that the reader cannot see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub read_as: Vec<ReadAs>,
    pub index: IndexState,
    /// Where this part ends, to ask for the next one with; `null` on the last part.
    pub next: Option<SearchCursor>,
}

/// The search index of a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchIndexInfo {
    pub state: IndexState,
    /// How many pages are in it.
    pub pages: u32,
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
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_place_in_the_results_is_a_rank_and_a_page() {
        let page = PageId::generate();
        let place = SearchCursor::after([1, 2, 3, 4, 5, 6, 7, 8], page);
        assert_eq!(place.rank(), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(place.page_id(), page);
        let written = serde_json::to_value(place).unwrap();
        assert_eq!(
            written,
            json!(format!("0102030405060708{}", page.0.simple()))
        );
        assert_eq!(
            serde_json::from_value::<SearchCursor>(written).unwrap(),
            place
        );
        for bad in ["", "0102030405060708", "next"] {
            assert!(serde_json::from_value::<SearchCursor>(json!(bad)).is_err());
        }
    }

    #[test]
    fn a_search_has_a_bounded_number_of_filters() {
        for (count, is_fine) in [(0, true), (20, true), (21, false)] {
            let filters = vec![json!({ "filter": "title_only" }); count];
            let search = json!({ "text": "", "typing": "complete", "filters": filters, "sort": "best",
                                 "after": null });
            let read = serde_json::from_value::<SearchRequest>(search);
            assert_eq!(read.is_ok(), is_fine, "{count}: {read:?}");
        }
    }

    /// Whether a word is whole can be seen at its end, so nothing is trimmed.
    #[test]
    fn the_text_is_kept_as_it_was_typed() {
        let read = |text: &str| SearchText::try_from(text.to_owned()).map(String::from);
        for kept in ["", "soup ", " \"pea soup\" -ham", &"é".repeat(500)] {
            assert_eq!(read(kept).as_deref(), Ok(kept));
        }
        for refused in ["a\nb", "a\0", "\u{202e}", &"é".repeat(501)] {
            assert!(read(refused).is_err(), "{refused:?}");
        }
    }
}
