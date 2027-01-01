//! What the index is told of a page.

use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SpaceId, UserId};
use zettel_text::Block;

use crate::bounds::Coverage;

/// A page as it is now.
#[derive(Debug, Clone, Copy)]
pub struct Page<'a> {
    pub id: PageId,
    pub version: Version,
    /// Who may read it.
    pub list: AccessListId,
    pub space: SpaceId,
    /// The page that it is in.
    pub parent: Option<PageId>,
    /// Who made it, if that is known.
    pub author: Option<UserId>,
    pub tags: &'a [(Tag, &'a str)],
    pub edited: Moment,
    pub created: Moment,
    pub title: &'a str,
    /// What else it is called.
    pub names: &'a [String],
    pub body: &'a [Block<'a>],
    /// What people say about it, thread by thread. If that is more than there is room for beside the text, the last ones
    /// are found.
    pub comments: &'a [&'a str],
    /// Whether that is all of it. Nobody who is not told of comments learns that it is not.
    pub comments_given: Coverage,
}

impl Page<'_> {
    /// How much text there is to write down, in bytes.
    pub(crate) fn size(&self) -> usize {
        let texts = self.body.iter().map(|block| block.text.len());
        let said = self.comments.iter().map(|text| text.len());
        self.title.len() + texts.chain(said).sum::<usize>()
    }
}

/// Which state of a page the index has. It is only ever compared: no version is newer than another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Version(pub Uuid);

/// Which state of a page the index has, and on whose list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored {
    pub page: PageId,
    pub version: Version,
    pub list: AccessListId,
}

/// The id of a tag. A page has it with its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tag(pub Uuid);

/// A point in time, in microseconds since 1970, which is as fine as the database has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(pub(crate) i64);

const MICROS_PER_DAY: i64 = 24 * 60 * 60 * 1_000_000;

impl Moment {
    /// The days from `self` to `now`.
    pub(crate) fn days_until(self, now: Self) -> f64 {
        let micros = now.0.saturating_sub(self.0);
        let [days, rest] = [micros / MICROS_PER_DAY, micros % MICROS_PER_DAY];
        // A part of a day matters less than anything else that counts, so minutes are enough.
        let minutes = rest * 24 * 60 / MICROS_PER_DAY;
        let real = |whole: i64| f64::from(i32::try_from(whole).unwrap_or(i32::MAX));
        real(days) + real(minutes) / f64::from(24_i32 * 60)
    }
}

impl From<OffsetDateTime> for Moment {
    fn from(time: OffsetDateTime) -> Self {
        let micros = time.unix_timestamp_nanos() / 1_000;
        Self(i64::try_from(micros).unwrap_or(i64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_with_their_parts() {
        let moment =
            |days: i64, hours: i64| Moment(days * MICROS_PER_DAY + hours * MICROS_PER_DAY / 24);
        assert_eq!(moment(3, 0).days_until(moment(10, 6)), 7.25);
        assert_eq!(moment(3, 0).days_until(moment(3, 0)), 0.0);
        assert!(moment(3, 0).days_until(moment(1, 0)) < 0.0);
    }
}
