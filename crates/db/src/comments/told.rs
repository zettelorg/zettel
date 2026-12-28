//! Who is told of a comment.

use std::collections::BTreeSet;

use zettel_api::{CommentBody, CommentId, ThreadId, UserId};

use crate::DbError;
use crate::inbox::{Gone, Wrote, forget, notify, recipients};
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

/// What somebody did with a comment of theirs, with its words.
#[derive(Debug, Clone, Copy)]
pub(super) enum Written<'a> {
    /// A new thread, with its first comment.
    BeganThread { says: &'a CommentBody },
    /// A comment in a thread that was there.
    Answered { says: &'a CommentBody },
    /// It says something else than before. `before` is `None` if that could not be read: it mentioned
    /// nobody then, as far as anybody can tell, and nobody is told twice in any case.
    Changed {
        before: Option<&'a CommentBody>,
        says: &'a CommentBody,
    },
}

/// Tells whoever is to hear of a comment on `page` that was just written or changed, and returns how many
/// people that is. Who they are is for `inbox::recipients` to say, and it is asked here, in the transaction
/// that writes the comment.
///
/// After a change, whoever is mentioned now and was not before is told, and whoever was mentioned and is not
/// any more loses the notification of it, unless they have read it.
pub(super) async fn tell_people(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    (thread, comment): (ThreadId, CommentId),
    written: Written<'_>,
) -> Result<u32, DbError> {
    page.belongs_to(tx)?;
    let mentions: BTreeSet<UserId>;
    let wrote = match written {
        Written::BeganThread { says } => {
            mentions = says.named().people;
            Wrote::Thread {
                mentions: &mentions,
            }
        }
        Written::Answered { says } => {
            mentions = says.named().people;
            Wrote::Answer {
                mentions: &mentions,
            }
        }
        Written::Changed { before, says } => {
            let before = before.map(|before| before.named().people);
            let before = before.unwrap_or_default();
            let now = says.named().people;
            let of: BTreeSet<UserId> = before.difference(&now).copied().collect();
            forget(tx, page, Gone::Mentions { comment, of: &of }).await?;
            mentions = now.difference(&before).copied().collect();
            Wrote::MoreMentions {
                mentions: &mentions,
            }
        }
    };
    let told = recipients(tx, page, thread, wrote).await?;
    notify(tx, page, (thread, comment), &told).await
}
