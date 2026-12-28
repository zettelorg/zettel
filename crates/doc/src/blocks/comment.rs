//! The mark that a comment thread has on the words it is about.

use zettel_api::{ThreadId, WIRE_LIMITS};

use crate::engine::{Mark, RangeLimit};
use crate::schema::{MarkKind, attribute};

/// The most text that one comment may be about. The editor does not offer a comment on more, by the same
/// numbers.
pub const COMMENT_RANGE: RangeLimit = RangeLimit {
    units: WIRE_LIMITS.comment_range_units,
    texts: WIRE_LIMITS.comment_range_texts,
};

/// The mark of a thread, under the name that the binding of an editor stores it with.
///
/// This is the only place that spells a thread in a document. [`read()`](super::read()) takes a comment mark
/// for one only if its id is spelled like this, so a thread has one mark, and whoever takes that off by its
/// name has taken off all of it.
#[must_use]
pub fn comment_mark(thread: ThreadId) -> Mark {
    let id = thread_text(thread);
    Mark::overlapping(
        MarkKind::Comment.name(),
        &[(attribute::THREAD_ID, Some(&id))],
    )
}

/// The id of a thread as its mark holds it.
pub(super) fn thread_text(thread: ThreadId) -> String {
    thread.0.as_hyphenated().to_string()
}
