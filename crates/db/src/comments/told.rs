//! Who is told of a comment.

use zettel_api::{CommentId, ThreadId};

use crate::DbError;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

/// What the author of a comment did with it just now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Written {
    BeganThread,
    Answered,
    /// It says something else than before.
    Changed,
}

/// Tells whoever is to know of a comment of `page`, in the transaction that wrote it, and says how many people
/// that is. Whoever writes a comment asks here, and nowhere else is it decided who hears of one.
///
/// Nobody is told of anything so far.
pub(super) async fn tell_people(
    tx: &WorkspaceTx,
    page: &LivePage,
    _comment: (ThreadId, CommentId),
    _written: Written,
) -> Result<u32, DbError> {
    page.belongs_to(tx)?;
    Ok(0)
}
