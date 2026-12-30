//! Finding pages by what is on them.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::blocks::small_number;
use crate::body::left_out;
use crate::lists::up_to;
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
    /// Today and the days before it, so many in all.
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

small_number! {
    /// How many pages a search gives at most.
    SearchLimit(u8, "u8"), "the limit of a search", 1..=20
}

/// Only the text is needed. A program, or somebody at a shell, seldom has more to say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchRequest {
    pub text: SearchText,
    /// Left out, it is `complete`.
    #[serde(default, deserialize_with = "left_out")]
    pub typing: Typing,
    /// At most 20. Filters of one kind widen each other, and different kinds narrow. Left out, there are none.
    #[serde(default, deserialize_with = "some_filters")]
    pub filters: Vec<SearchFilter>,
    /// Left out, it is `best`.
    #[serde(default, deserialize_with = "left_out")]
    pub sort: SearchSort,
    /// The `next` of the part before this one. Left out, it is the first part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub after: Option<SearchCursor>,
    /// Left out, it is 20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub limit: Option<SearchLimit>,
}

impl SearchRequest {
    pub const MAX_FILTERS: usize = 20;
}

fn some_filters<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<SearchFilter>, D::Error> {
    up_to(json, SearchRequest::MAX_FILTERS, "filters")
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

/// Whether a page has all that was typed. All `complete` ones come before the first `guessed` one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SearchCertainty {
    /// It has every word as typed, or in a form that is certainly the same word.
    Complete,
    /// Something is taken for what was typed, or missing: see `reason`.
    Guessed,
}

/// How much of a page can be searched. `in_part`: it is very long, and only what comes first is found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SearchCoverage {
    Whole,
    InPart,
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
    pub certainty: SearchCertainty,
    pub coverage: SearchCoverage,
    /// Where a browser opens the page.
    pub url: String,
}

/// How a word was read, if not as it was typed. Every word is on a page of this part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ReadAs {
    pub typed: String,
    pub words: Vec<String>,
}

/// Whether the reader can find every page that they can open. It says nothing about others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "index", rename_all = "snake_case")]
pub enum IndexState {
    Ready,
    /// Not yet: the index is being made, or is behind.
    Building,
}

/// The same for all pages of the workspace, for its admins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "index", rename_all = "snake_case")]
pub enum IndexProgress {
    Ready,
    Building { percent: u32 },
}

/// Up to 20 pages, or as many as were asked for. There is no total: it would count pages that the reader cannot see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub read_as: Vec<ReadAs>,
    pub index: IndexState,
    /// Where this part ends, to ask for the next one with; `null` on the last part.
    pub next: Option<SearchCursor>,
}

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
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_place_in_the_results_is_a_rank_a_moment_and_a_page() {
        let page_id = PageId::generate();
        let id = page_id.0.simple();
        let best = |certainty, score| SearchRank::Best { certainty, score };
        for (rank, text) in [
            (best(SearchCertainty::Complete, 1.5), "003ff8000000000000"),
            (best(SearchCertainty::Guessed, -2.0), "01c000000000000000"),
            (SearchRank::Date { at: 258 }, "020000000000000102"),
            (SearchRank::Date { at: -1 }, "02ffffffffffffffff"),
        ] {
            let place = SearchPlace {
                as_of: 17,
                rank,
                page_id,
            };
            let cursor = SearchCursor::from(place);
            assert_eq!(cursor.read(), Some(place));
            let written = serde_json::to_value(cursor).unwrap();
            assert_eq!(written, json!(format!("{text}0000000000000011{id}")));
            let read = serde_json::from_value::<SearchCursor>(written);
            assert_eq!(read.unwrap(), cursor);
        }
        for bad in ["", "003ff8000000000000", "next"] {
            assert!(serde_json::from_value::<SearchCursor>(json!(bad)).is_err());
        }
        // Another kind, and no number.
        for made_up in ["03", "007ff8", "01fff0"] {
            let text = format!("{made_up:0<66}");
            let read = serde_json::from_value::<SearchCursor>(json!(text));
            assert_eq!(read.unwrap().read(), None, "{text}");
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

    #[test]
    fn a_text_is_enough() {
        let read: SearchRequest = serde_json::from_value(json!({ "text": "soup" })).unwrap();
        let expected = SearchRequest {
            text: SearchText::try_from("soup".to_owned()).unwrap(),
            typing: Typing::Complete,
            filters: Vec::new(),
            sort: SearchSort::Best,
            after: None,
            limit: None,
        };
        assert_eq!(read, expected);
        let null = json!({ "text": "soup", "after": null, "typing": null, "filters": null, "sort": null, "limit": null });
        let read: SearchRequest = serde_json::from_value(null).unwrap();
        assert_eq!(read, expected);
        assert!(serde_json::from_value::<SearchRequest>(json!({})).is_err());
    }

    #[test]
    fn a_search_answers_with_1_to_20_pages() {
        for (limit, is_fine) in [(0, false), (1, true), (20, true), (21, false)] {
            let search = json!({ "text": "soup", "limit": limit });
            let read = serde_json::from_value::<SearchRequest>(search);
            assert_eq!(read.is_ok(), is_fine, "{limit}");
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
