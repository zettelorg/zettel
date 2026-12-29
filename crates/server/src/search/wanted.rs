//! What somebody searches for, in the terms of the index and of the database.

use std::ops::Range;

use time::{Date, Duration, OffsetDateTime, Time};
use zettel_api::{
    DateRange, PageId, SearchCursor, SearchFilter, SearchLimit, SearchPlace, SearchRank,
    SearchRequest, SearchSort, Typing as Sent,
};
use zettel_db::search::PageFilters;
use zettel_find::Typing;
use zettel_index::{Filters, LookIn, Order, Tag};

use crate::app_error::AppError;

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

/// What comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    Rank,
    Date(Order),
}

impl Wanted {
    /// Refuses a cursor that belongs to a search in another order.
    pub(super) fn read(request: SearchRequest, now: OffsetDateTime) -> Result<Self, AppError> {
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
                let (after, as_of) = place.ok_or_else(|| AppError::BadRequest {
                    message: "`after` is not from this search".to_owned(),
                    field: Some("after".to_owned()),
                })?;
                (Some(after), as_of)
            }
        };
        let mut wanted = Self {
            text,
            typing: match request.typing {
                Sent::InProgress => Typing::InProgress,
                Sent::Complete => Typing::Finished,
            },
            order,
            after,
            now,
            filters: PageFilters::default(),
            limit: request.limit.unwrap_or(SearchLimit::MAX).get().into(),
            look_in: LookIn::Everything,
        };
        for filter in request.filters {
            wanted.add(filter, now.date());
        }
        Ok(wanted)
    }

    fn add(&mut self, filter: SearchFilter, today: Date) {
        let filters = &mut self.filters;
        match filter {
            SearchFilter::Below { page_id } => filters.below.push(page_id),
            SearchFilter::Space { space_id } => filters.spaces.push(space_id),
            SearchFilter::Tag { tag_id } => filters.tags.push(tag_id),
            SearchFilter::CreatedBy { user_id } => filters.authors.push(user_id),
            SearchFilter::Edited { within } => filters.edited.push(days(within, today)),
            SearchFilter::Created { within } => filters.created.push(days(within, today)),
            SearchFilter::TitleOnly => self.look_in = LookIn::Titles,
        }
    }

    pub(super) fn has_text(&self) -> bool {
        !self.text.trim().is_empty()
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

/// From the first moment of a range to the one after its last. Without any day in it, that is an empty one.
fn days(range: DateRange, today: Date) -> Range<OffsetDateTime> {
    let start = |day: Date| day.with_time(Time::MIDNIGHT).assume_utc();
    let end = |day: Date| start(day.next_day().unwrap_or(Date::MAX));
    match range {
        DateRange::Today => start(today)..end(today),
        DateRange::LastDays { days } => {
            let before = Duration::days(i64::from(days)) - Duration::days(1);
            // Before the calendar begins there are no pages either.
            start(today.checked_sub(before).unwrap_or(Date::MIN))..end(today)
        }
        DateRange::Between { from, to } => start(from.into())..end(to.into()),
    }
}

#[cfg(test)]
#[path = "wanted_tests.rs"]
mod tests;
