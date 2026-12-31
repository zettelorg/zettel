//! When something was made or changed that a file brings along.

use sqlx::types::time::OffsetDateTime;
use zettel_api::Timestamp;

/// A time that a file says, as one that can be true: not before 1970, and not after it was read.
///
/// **A page is never from the future, and none is older than its times can say.** Whoever writes a file can write any
/// time into it, and lists by time would have such a page first or last for good. So a time before 1970 counts as the
/// beginning of 1970, and one that is still to come as now. [`PastTime::nearest`] alone makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PastTime(OffsetDateTime);

impl PastTime {
    /// The nearest to what a file says that can be true at `now`.
    #[must_use]
    pub fn nearest(said: Timestamp, now: OffsetDateTime) -> Self {
        let latest = now.max(OffsetDateTime::UNIX_EPOCH);
        Self(OffsetDateTime::from(said).clamp(OffsetDateTime::UNIX_EPOCH, latest))
    }

    pub(crate) fn column(self) -> OffsetDateTime {
        self.0
    }
}

impl From<PastTime> for Timestamp {
    fn from(time: PastTime) -> Self {
        time.0.into()
    }
}

/// When a page was made, and when it was edited last. That is never before it was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageTimes {
    created: PastTime,
    edited: PastTime,
}

impl PageTimes {
    #[must_use]
    pub fn new(created: PastTime, edited: PastTime) -> Self {
        Self {
            created,
            edited: edited.max(created),
        }
    }

    pub(crate) fn created(self) -> OffsetDateTime {
        self.created.column()
    }

    pub(crate) fn edited(self) -> OffsetDateTime {
        self.edited.column()
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;

    #[test]
    fn a_time_of_a_file_is_never_from_before_1970_or_from_the_future() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(20_000);
        let (first, day) = (OffsetDateTime::UNIX_EPOCH, Duration::days(1));
        for (said, expected) in [
            (first - day, first),
            (first, first),
            (now - day, now - day),
            (now, now),
            (now + day, now),
        ] {
            assert_eq!(
                PastTime::nearest(said.into(), now).column(),
                expected,
                "{said}"
            );
        }
        // A clock that is not set says nothing that could not be.
        let unset = PastTime::nearest(now.into(), first - day);
        assert_eq!(unset.column(), first);
    }

    #[test]
    fn a_page_is_not_edited_before_it_is_made() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(20_000);
        let [early, late] =
            [2, 1].map(|days| PastTime::nearest((now - Duration::days(days)).into(), now));
        for (times, expected) in [
            (PageTimes::new(early, late), (early, late)),
            (PageTimes::new(late, early), (late, late)),
        ] {
            let (created, edited) = expected;
            assert_eq!(
                (times.created(), times.edited()),
                (created.column(), edited.column())
            );
        }
    }
}
