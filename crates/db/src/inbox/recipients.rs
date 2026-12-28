//! Who is told of a comment.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;
use zettel_api::{NotificationKind, ThreadId, UserId};

use crate::DbError;
use crate::access::{chain_cte, people_cte};
use crate::comments::{TO_READ_COMMENTS, writers_of};
use crate::tree::LivePage;
use crate::write::WorkspaceTx;

/// Why somebody is told of a comment. Whoever fits several of them is told once, for the first one in this
/// order: a mention says more than an answer, and an answer more than a comment on one's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Why {
    /// The comment mentions them.
    Mentioned,
    /// It is an answer in a thread that they wrote in.
    Answered,
    /// It begins a thread on a page that they made.
    OnTheirPage,
}

impl Why {
    pub(super) const fn kind(self) -> NotificationKind {
        match self {
            Self::Mentioned => NotificationKind::CommentMention,
            Self::Answered => NotificationKind::Reply,
            Self::OnTheirPage => NotificationKind::PageComment,
        }
    }
}

/// What somebody wrote in a thread, with the people whom the words mention.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Wrote<'a> {
    /// The first comment of a new thread.
    Thread { mentions: &'a BTreeSet<UserId> },
    /// An answer.
    Answer { mentions: &'a BTreeSet<UserId> },
    /// A comment says something else, and mentions these people whom it did not mention before. Everybody
    /// else was told of it when it was written.
    MoreMentions { mentions: &'a BTreeSet<UserId> },
}

/// Of `people`, those who can read the page now, by the rule that `readable_cte!` has for one person
/// (`people_cte!`). The statement looks only for these people: a page that thousands read costs no more.
const READERS: &str = concat!(
    "WITH RECURSIVE ",
    chain_cte!("$2"),
    ", ",
    people_cte!(),
    " SELECT user_id FROM people WHERE user_id = ANY($3) AND level >= $4"
);

/// Who of `people` can read the comments of a page at this moment, under the lock.
pub(super) async fn readers_among(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    people: impl IntoIterator<Item = UserId>,
) -> Result<BTreeSet<UserId>, DbError> {
    page.belongs_to(tx)?;
    let people: Vec<Uuid> = people.into_iter().map(|person| person.0).collect();
    if people.is_empty() {
        return Ok(BTreeSet::new());
    }
    let readers: Vec<Uuid> = sqlx::query_scalar(READERS)
        .bind(tx.scope().workspace_id().0)
        .bind(page.list().effective().0)
        .bind(people)
        .bind(TO_READ_COMMENTS.as_i16())
        .fetch_all(tx.conn())
        .await?;
    Ok(readers.into_iter().map(UserId).collect())
}

/// Whoever made a page, if they still have an account.
async fn maker_of(tx: &mut WorkspaceTx, page: &LivePage) -> Result<Option<UserId>, DbError> {
    let maker: Option<Uuid> =
        sqlx::query_scalar("SELECT created_by FROM pages WHERE workspace_id = $1 AND id = $2")
            .bind(tx.scope().workspace_id().0)
            .bind(page.page_id().0)
            .fetch_one(tx.conn())
            .await?;
    Ok(maker.map(UserId))
}

/// Everybody whom a comment could be for, each with the first reason that fits. At most the 20 people that a
/// comment mentions, the 100 who can have written in a thread, and one more.
async fn concerned(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    thread: ThreadId,
    wrote: Wrote<'_>,
) -> Result<BTreeMap<UserId, Why>, DbError> {
    let mut concerned: Vec<(UserId, Why)> = Vec::new();
    let (Wrote::Thread { mentions }
    | Wrote::Answer { mentions }
    | Wrote::MoreMentions { mentions }) = wrote;
    concerned.extend(mentions.iter().map(|person| (*person, Why::Mentioned)));
    match wrote {
        Wrote::Thread { .. } => {
            let maker = maker_of(tx, page).await?;
            concerned.extend(maker.map(|maker| (maker, Why::OnTheirPage)));
        }
        Wrote::Answer { .. } => {
            let writers = writers_of(tx, page, thread).await?;
            concerned.extend(writers.into_iter().map(|writer| (writer, Why::Answered)));
        }
        Wrote::MoreMentions { .. } => {}
    }
    let mut first: BTreeMap<UserId, Why> = BTreeMap::new();
    for (person, why) in concerned {
        let known = first.entry(person).or_insert(why);
        *known = why.min(*known);
    }
    Ok(first)
}

/// Who is told of what the caller wrote in a thread of a page, and why. This is the one place that says so:
///
/// - whoever the comment mentions;
/// - of an answer, everybody who wrote in the thread;
/// - of a new thread, whoever made the page.
///
/// Never the writer, and never somebody who cannot read the page at this moment, under the lock of the
/// workspace: not on a restricted page that they are not on, not in a private space of somebody else, not a
/// guest without a grant, and not somebody who has left. Whoever is mentioned and cannot read the page is
/// simply not told, and the mention stands.
pub(crate) async fn recipients(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    thread: ThreadId,
    wrote: Wrote<'_>,
) -> Result<BTreeMap<UserId, Why>, DbError> {
    let mut told = concerned(tx, page, thread, wrote).await?;
    told.remove(&tx.scope().user_id());
    let readers = readers_among(tx, page, told.keys().copied()).await?;
    told.retain(|person, _| readers.contains(person));
    Ok(told)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mention wins over an answer, and an answer over a comment on one's page.
    #[test]
    fn the_reasons_are_in_the_order_in_which_they_win() {
        assert!(Why::Mentioned < Why::Answered && Why::Answered < Why::OnTheirPage);
        let kinds = [Why::Mentioned, Why::Answered, Why::OnTheirPage].map(Why::kind);
        let expected = [
            NotificationKind::CommentMention,
            NotificationKind::Reply,
            NotificationKind::PageComment,
        ];
        assert_eq!(kinds, expected);
    }
}
