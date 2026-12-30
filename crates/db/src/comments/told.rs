//! Who is told of a comment.

use std::collections::BTreeSet;

use zettel_api::{CommentBody, CommentId, ThreadId, UserId};

use crate::DbError;
use crate::inbox::{Thinning, Wrote, notify, recipients, retell};
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

/// What somebody did with a comment of theirs, with its words.
#[derive(Debug, Clone, Copy)]
pub(super) enum Written<'a> {
    /// A new comment: the first of a new thread, or an answer.
    Said { says: &'a CommentBody },
    /// The first comment of a thread that is not there yet. Whoever it is for is told as of any other, and
    /// nothing else in their inbox changes before it is there.
    SaidUnplaced { says: &'a CommentBody },
    /// It says something else than before. `before` is `None` if that could not be read: it mentioned
    /// nobody then, as far as anybody can tell, and nobody is told twice in any case.
    Changed {
        before: Option<&'a CommentBody>,
        says: &'a CommentBody,
    },
}

/// Tells whoever is to hear of a comment on `page` that was just written or changed, and returns how many
/// people are told of it who were not before. What it tells each person is for `inbox::recipients` to say,
/// and it is asked here, in the transaction that writes the comment.
///
/// After a change it is asked again, for the people whom the comment mentions now and did not before, and for
/// those whom it mentioned and does not any more: what they were told says what the comment is to them now,
/// and whoever is newly mentioned is told. A change that touches no mention touches no notification.
pub(super) async fn tell_people(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    at: (ThreadId, CommentId),
    written: Written<'_>,
) -> Result<u32, DbError> {
    page.belongs_to(tx)?;
    match written {
        Written::Said { says } | Written::SaidUnplaced { says } => {
            let mentions = says.named().people;
            let wrote = Wrote {
                at,
                mentions: &mentions,
            };
            let told = recipients(tx, page, wrote).await?;
            let thinning = match written {
                Written::SaidUnplaced { .. } => Thinning::OnceThere,
                Written::Said { .. } | Written::Changed { .. } => Thinning::Now,
            };
            notify(tx, page, &told, thinning).await
        }
        Written::Changed { before, says } => {
            let before = before.map(|before| before.named().people);
            let before = before.unwrap_or_default();
            let now = says.named().people;
            let whose: BTreeSet<UserId> = before.symmetric_difference(&now).copied().collect();
            if whose.is_empty() {
                return Ok(0);
            }
            let wrote = Wrote { at, mentions: &now };
            let told = recipients(tx, page, wrote).await?;
            retell(tx, page, &told, &whose).await?;
            let new: BTreeSet<UserId> = now.difference(&before).copied().collect();
            notify(tx, page, &told.only(&new), Thinning::Now).await
        }
    }
}
