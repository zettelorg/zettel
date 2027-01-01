//! What somebody searches for, in the terms of the index and of the database.

use std::ops::Range;

use time::{Date, Month, OffsetDateTime, Time};
use zettel_api::{
    DaySpan, MeaningState, PageId, SearchCursor, SearchLimit, SearchPlace, SearchRank,
    SearchRequest, SearchSort, TagId, Typing as Sent, UserId,
};
use zettel_db::search::PageFilters;
use zettel_find::Typing;
use zettel_index::{Filters, LookIn, Order, Tag};
use zettel_text::{is_exact, is_unspaced};

use crate::app_error::AppError;

/// A word that is on no page has so many letters at least, or nobody knows what it means.
const WORD: usize = 4;

/// A search, read.
#[derive(Debug, Clone)]
pub(super) struct Wanted {
    pub(super) text: String,
    pub(super) typing: Typing,
    pub(super) order: By,
    /// Where the part before this one ended.
    pub(super) after: Option<(SearchRank, PageId)>,
    /// The time, in whole seconds. For a later part it is when the first one was asked for.
    pub(super) now: OffsetDateTime,
    pub(super) filters: PageFilters,
    /// How many results the answer has at most.
    pub(super) limit: usize,
    look_in: LookIn,
}

/// What a request names by what it is called, once that is found.
#[derive(Debug, Default)]
pub(super) struct Called {
    pub(super) tags: Vec<TagId>,
    pub(super) people: Vec<UserId>,
}

/// What comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    Rank,
    Date(Order),
}

impl Wanted {
    /// Refuses a cursor that belongs to a search in another order, and days that end before they begin.
    pub(super) fn read(
        request: SearchRequest,
        called: Called,
        now: OffsetDateTime,
    ) -> Result<Self, AppError> {
        let (edited, created) = (request.edited()?, request.created()?);
        let text = String::from(request.text);
        let order = match request.sort {
            // Without any words none fits better than another.
            SearchSort::Best if text.trim().is_empty() => By::Date(Order::EditedNewest),
            SearchSort::Best => By::Rank,
            SearchSort::EditedNewest => By::Date(Order::EditedNewest),
            SearchSort::EditedOldest => By::Date(Order::EditedOldest),
            SearchSort::CreatedNewest => By::Date(Order::CreatedNewest),
            SearchSort::CreatedOldest => By::Date(Order::CreatedOldest),
        };
        let place = request.after.map(|cursor| read_place(cursor, order));
        let (after, now) = match place {
            None => (None, now.replace_nanosecond(0).unwrap_or(now)),
            Some(place) => {
                let (after, as_of) = place.ok_or_else(|| {
                    AppError::bad_request("after", "`after` is not from this search")
                })?;
                (Some(after), as_of)
            }
        };
        let mut tags = request.tag_ids;
        tags.extend(called.tags);
        let mut authors = request.created_by_ids;
        authors.extend(called.people);
        Ok(Self {
            text,
            typing: match request.typing {
                Sent::InProgress => Typing::InProgress,
                Sent::Complete => Typing::Finished,
            },
            order,
            after,
            now,
            filters: PageFilters {
                below: request.below_page_ids,
                spaces: request.space_ids,
                tags,
                authors,
                edited: edited.into_iter().map(moments).collect(),
                created: created.into_iter().map(moments).collect(),
            },
            limit: request.limit.unwrap_or(SearchLimit::MAX).get().into(),
            look_in: if request.title_only {
                LookIn::Titles
            } else {
                LookIn::Everything
            },
        })
    }

    pub(super) fn has_text(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Whether spaces that are called so are named beside the pages: for the first part of what is found by words, wherever
    /// its reader can look. Not while somebody types: they see their spaces beside the search, and each letter would read
    /// all of them.
    pub(super) fn asks_for_spaces(&self) -> bool {
        let is_typed = match self.typing {
            Typing::InProgress => false,
            Typing::Finished => true,
        };
        is_typed
            && self.has_text()
            && self.after.is_none()
            && self.filters == PageFilters::default()
    }

    /// Why pages are not looked for that say the same in other words, if they are not: that is beside the first part of what
    /// is found by words, once somebody has typed all of it. Not for who wants exactly these words, or none of some, or a
    /// title, or an order by date.
    pub(super) fn not_by_meaning(&self) -> Option<MeaningState> {
        let is_everywhere = match self.look_in {
            LookIn::Everything => true,
            LookIn::Titles => false,
        };
        let is_first = self.after.is_none() && self.order == By::Rank;
        if !is_everywhere || !is_first || is_exact(&self.text) {
            return Some(MeaningState::Never);
        }
        match self.typing {
            Typing::InProgress => Some(MeaningState::NotAsked),
            Typing::Finished => None,
        }
    }

    /// Whether this is a few letters and not more. If no page has them they are no word, and mean nothing. In a script without
    /// spaces two signs are one.
    pub(super) fn is_a_scrap(&self) -> bool {
        let mut words = self.text.split_whitespace();
        let (Some(word), None) = (words.next(), words.next()) else {
            return false;
        };
        word.chars().count() < WORD && !is_unspaced(word)
    }

    /// The same filters for the index. `below` are the pages below those that a filter names.
    pub(super) fn for_index(&self, below: Vec<PageId>) -> Filters {
        let moments = |of: &[Range<OffsetDateTime>]| {
            let ranges = of.iter().map(|it| it.start.into()..it.end.into());
            ranges.collect()
        };
        let PageFilters {
            below: roots,
            spaces,
            tags,
            authors,
            edited,
            created,
        } = &self.filters;
        Filters {
            among: (!roots.is_empty()).then_some(below),
            spaces: spaces.clone(),
            authors: authors.clone(),
            tags: tags.iter().map(|tag| Tag(tag.0)).collect(),
            edited: moments(edited),
            created: moments(created),
            look_in: self.look_in,
        }
    }
}

/// The place where a part begins, and when the first part was asked for. `None` if it belongs to a search in
/// another order.
fn read_place(cursor: SearchCursor, order: By) -> Option<((SearchRank, PageId), OffsetDateTime)> {
    let SearchPlace {
        as_of,
        rank,
        page_id,
    } = cursor.read()?;
    let is_of_this = match (rank, order) {
        (SearchRank::Best { .. }, By::Rank) | (SearchRank::Date { .. }, By::Date(_)) => true,
        (SearchRank::Best { .. }, By::Date(_)) | (SearchRank::Date { .. }, By::Rank) => false,
    };
    let as_of = OffsetDateTime::from_unix_timestamp(as_of).ok()?;
    is_of_this.then_some(((rank, page_id), as_of))
}

/// From the first moment of some days to the one after the last. Without a first or a last one they begin and end with the
/// calendar that a [`Day`](zettel_api::Day) has.
fn moments(days: DaySpan) -> Range<OffsetDateTime> {
    let start = |day: Date| day.with_time(Time::MIDNIGHT).assume_utc();
    let first = Date::from_calendar_date(0, Month::January, 1).unwrap_or(Date::MIN);
    let from = days.from().map_or(first, Date::from);
    let to = days.to().map_or(Date::MAX, Date::from);
    start(from)..start(to.next_day().unwrap_or(Date::MAX))
}

#[cfg(test)]
#[path = "wanted_tests.rs"]
mod tests;
