//! Pages by date.

use std::cmp::Reverse;

use zettel_api::PageId;

use crate::columns::{Key, key_of, page_of};
use crate::docs::Docs;
use crate::page::Moment;
use crate::segment::Segment;
use crate::top::Top;

/// An order of pages. Of two pages with one date the one with the lower id comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Order {
    EditedNewest,
    EditedOldest,
    CreatedNewest,
    CreatedOldest,
}

/// A page and the date that it was ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Dated {
    pub page: PageId,
    pub at: Moment,
}

/// Newest first, or oldest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum By {
    Newest(Reverse<Moment>),
    Oldest(Moment),
}

pub(crate) fn dated<'s>(
    pages: impl IntoIterator<Item = (&'s Segment, &'s Docs)>,
    order: Order,
    after: Option<Dated>,
    most: usize,
) -> Vec<Dated> {
    let by = |at| match order {
        Order::EditedNewest | Order::CreatedNewest => By::Newest(Reverse(at)),
        Order::EditedOldest | Order::CreatedOldest => By::Oldest(at),
    };
    let after = after.map(|after| (by(after.at), key_of(after.page)));
    let mut top: Top<(By, Key)> = Top::new(most);
    for (segment, docs) in pages {
        for doc in docs.iter() {
            let at = match order {
                Order::EditedNewest | Order::EditedOldest => segment.columns.edited(doc),
                Order::CreatedNewest | Order::CreatedOldest => segment.columns.created(doc),
            };
            let place = (by(at), segment.columns.key(doc));
            if after.is_none_or(|after| place > after) {
                top.add(place);
            }
        }
    }
    let page = |(by, key)| Dated {
        page: page_of(key),
        at: match by {
            By::Newest(Reverse(at)) | By::Oldest(at) => at,
        },
    };
    top.sorted().into_iter().map(page).collect()
}
