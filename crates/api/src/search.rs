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
use crate::{
    Day, PageId, PageNode, PageTitle, SpaceId, SpaceName, TagId, TagName, Timestamp, UserId,
    WrongField,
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

/// Some days in UTC: from a first one, to a last one, or between two. The named ones are part of it, and there is always
/// one, because only [`DaySpan::read`] makes it.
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

small_number! {
    /// How many pages a search gives at most.
    SearchLimit(u8, "u8"), "the limit of a search", 1..=20
}

/// What to search for, and where. Nothing of it is needed: without any of it, it is a list of the pages that were edited
/// last. A page has to fit everything that is said. Of the things in one list it has to fit one, and `tags` and `tag_ids`
/// are one list. One that names something the reader cannot see fits no page.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, TS)]
pub struct SearchRequest {
    /// The words to look for. Left out, whatever else is said makes the list.
    #[serde(default, deserialize_with = "left_out")]
    pub text: SearchText,
    /// Left out, it is `complete`.
    #[serde(default, deserialize_with = "left_out")]
    pub typing: Typing,
    /// Pages below one of these, at any depth. At most 20.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub below_page_ids: Vec<PageId>,
    /// At most 20.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub space_ids: Vec<SpaceId>,
    /// Pages with one of these tags. At most 20.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub tag_ids: Vec<TagId>,
    /// Tags by name, in any case. At most 20.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub tags: Vec<TagName>,
    /// Pages that one of these people has made. At most 20.
    #[serde(default, deserialize_with = "some_things")]
    #[schema(max_items = 20)]
    pub created_by_ids: Vec<UserId>,
    /// Edited last on this day or later, in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub edited_from: Option<Day>,
    /// Edited last on this day or before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub edited_to: Option<Day>,
    /// Made on this day or later, in UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub created_from: Option<Day>,
    /// Made on this day or before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub created_to: Option<Day>,
    /// `true` looks for the words in titles and other names only.
    #[serde(default, deserialize_with = "left_out")]
    pub title_only: bool,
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
    fn a_list_of_a_search_names_a_bounded_number_of_things() {
        let id = PageId::generate().0;
        for (field, one) in [
            ("below_page_ids", json!(id)),
            ("space_ids", json!(id)),
            ("tag_ids", json!(id)),
            ("tags", json!("Soup")),
            ("created_by_ids", json!(id)),
        ] {
            for (count, is_fine) in [(0, true), (20, true), (21, false)] {
                let search = json!({ field: vec![one.clone(); count] });
                let read = serde_json::from_value::<SearchRequest>(search);
                assert_eq!(read.is_ok(), is_fine, "{field} {count}: {read:?}");
            }
        }
    }

    #[test]
    fn nothing_of_a_search_is_needed() {
        let read: SearchRequest = serde_json::from_value(json!({})).unwrap();
        assert_eq!(read, SearchRequest::default());
        let null = json!({
            "text": null, "typing": null, "below_page_ids": null, "space_ids": null, "tag_ids": null, "tags": null,
            "created_by_ids": null, "edited_from": null, "edited_to": null, "created_from": null, "created_to": null,
            "title_only": null, "sort": null, "after": null, "limit": null,
        });
        assert_eq!(serde_json::from_value::<SearchRequest>(null).unwrap(), read);
    }

    #[test]
    fn either_day_can_stand_alone_and_they_are_in_order() {
        let day = |text: &str| serde_json::from_value::<Day>(json!(text)).unwrap();
        let (first, last) = (day("2026-01-01"), day("2026-12-31"));
        for (from, to, is_fine) in [
            (Some(first), None, true),
            (None, Some(last), true),
            (Some(first), Some(last), true),
            (Some(first), Some(first), true),
            (Some(last), Some(first), false),
        ] {
            let edited = SearchRequest {
                edited_from: from,
                edited_to: to,
                ..SearchRequest::default()
            };
            let created = SearchRequest {
                created_from: from,
                created_to: to,
                ..SearchRequest::default()
            };
            for (read, field) in [
                (edited.edited(), "edited_from"),
                (created.created(), "created_from"),
            ] {
                match read {
                    Ok(span) => {
                        let span = span.unwrap();
                        assert_eq!((span.from(), span.to(), true), (from, to, is_fine));
                    }
                    Err(wrong) => assert_eq!((wrong.field, false), (field, is_fine)),
                }
            }
            assert_eq!(edited.created(), Ok(None));
        }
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
