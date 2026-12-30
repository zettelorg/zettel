//! The mark that a comment thread has on the words it is about.

use zettel_api::{DocAnchor, TextError, ThreadId, ThreadTarget, WIRE_LIMITS};

use crate::engine::{Anchor, Mark, RangeLimit, TextRange};
use crate::schema::{MarkKind, attribute};

/// The most text that one comment may be about, and the most comments about the same letter. The editor does
/// not offer a comment on more, by the same numbers.
pub const COMMENT_RANGE: RangeLimit = RangeLimit {
    units: WIRE_LIMITS.comment_range_units,
    texts: WIRE_LIMITS.comment_range_texts,
    overlap: WIRE_LIMITS.comment_overlap,
};

/// The mark of a thread, under the name that the binding of an editor stores it with.
///
/// This is the only place that spells a thread in a document. [`read()`](super::read()) takes a mark for the
/// comment of a thread only if it is this one, name and attributes. So a thread has one name, and
/// [`RemoveMark`](crate::engine::Edit::RemoveMark) by that name takes off everything that reads as the thread.
#[must_use]
pub fn comment_mark(thread: ThreadId) -> Mark {
    let id = thread_text(thread);
    Mark::overlapping(
        MarkKind::Comment.name(),
        &[(attribute::THREAD_ID, Some(&id))],
    )
}

/// The words between two places as whoever starts a thread about them names them.
///
/// # Errors
///
/// It does not happen: the bytes of an anchor are far fewer than a [`DocAnchor`] can have.
pub fn thread_target(range: &TextRange) -> Result<ThreadTarget, TextError> {
    let place = |anchor: &Anchor| {
        let digits = anchor
            .encode()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        DocAnchor::try_from(digits)
    };
    Ok(ThreadTarget::Text {
        start: place(&range.start)?,
        end: place(&range.end)?,
    })
}

/// The id of a thread as its mark holds it.
fn thread_text(thread: ThreadId) -> String {
    thread.0.as_hyphenated().to_string()
}
