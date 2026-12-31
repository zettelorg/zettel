//! Who is told of a comment.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{CommentId, NotificationKind, ThreadId, UserId};

use crate::DbError;
use crate::access::{chain_cte, people_cte};
use crate::comments::{TO_READ_COMMENTS, writers_before};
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

/// A comment of the caller in a thread, with the people whom its words mention now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wrote<'a> {
    pub at: (ThreadId, CommentId),
    pub mentions: &'a BTreeSet<UserId>,
}

/// What a comment tells each person, as [`recipients`] found it in its transaction. Nothing else makes one, so
/// whoever makes or changes a notification with it knows that its people were looked at under the lock.
#[derive(Debug)]
pub(crate) struct Told {
    at: (ThreadId, CommentId),
    /// Everybody whom the comment is for, but its writer, each with the first reason that fits.
    why: BTreeMap<UserId, Why>,
    /// Who of them can read the page now.
    readers: BTreeSet<UserId>,
}

impl Told {
    pub(super) const fn at(&self) -> (ThreadId, CommentId) {
        self.at
    }

    /// Who is told: whomever the comment is for and who can read its page now, each with their reason.
    pub(super) fn people(&self) -> impl Iterator<Item = (UserId, Why)> + '_ {
        let told = self.why.iter().map(|(person, why)| (*person, *why));
        told.filter(|(person, _)| self.readers.contains(person))
    }

    /// The reason of everybody whom the comment is for, whether they can read its page now or not: a
    /// notification that is there says what its comment is to its person, also while they cannot see it.
    pub(super) const fn reasons(&self) -> &BTreeMap<UserId, Why> {
        &self.why
    }

    /// The same for these people alone.
    #[must_use]
    pub(crate) fn only(mut self, people: &BTreeSet<UserId>) -> Self {
        self.why.retain(|person, _| people.contains(person));
        self
    }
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
    let place = (tx.scope().workspace_id().0, page.list().effective().0);
    let people = people.into_iter().map(|person| person.0);
    readers_of(tx.conn(), place, people).await
}

/// The same for the pages that the access list `list` of the workspace decides about. Whoever reads the comments of a page is
/// whoever can open it.
pub(super) async fn readers_of(
    conn: &mut PgConnection,
    (workspace, list): (Uuid, Uuid),
    people: impl IntoIterator<Item = Uuid>,
) -> Result<BTreeSet<UserId>, DbError> {
    let people: Vec<Uuid> = people.into_iter().collect();
    if people.is_empty() {
        return Ok(BTreeSet::new());
    }
    let readers: Vec<Uuid> = sqlx::query_scalar(READERS)
        .bind(workspace)
        .bind(list)
        .bind(people)
        .bind(TO_READ_COMMENTS.as_i16())
        .fetch_all(conn)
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

/// Everybody whom a comment is for, each with the first reason that fits. At most the 20 people that a
/// comment mentions, the 100 who can have written in a thread, and one more.
async fn concerned(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    wrote: Wrote<'_>,
) -> Result<BTreeMap<UserId, Why>, DbError> {
    let mentioned = wrote.mentions.iter();
    let mut concerned: Vec<(UserId, Why)> = mentioned.map(|it| (*it, Why::Mentioned)).collect();
    let before = writers_before(tx, page, wrote.at).await?;
    if before.is_empty() {
        let maker = maker_of(tx, page).await?;
        concerned.extend(maker.map(|maker| (maker, Why::OnTheirPage)));
    } else {
        concerned.extend(before.into_iter().map(|writer| (writer, Why::Answered)));
    }
    let mut first: BTreeMap<UserId, Why> = BTreeMap::new();
    for (person, why) in concerned {
        let known = first.entry(person).or_insert(why);
        *known = why.min(*known);
    }
    Ok(first)
}

/// What a comment of the caller tells each person, as the comment and its thread are now. This is the one
/// place that says so, for a comment that was just written and for one that was changed:
///
/// - whomever the comment mentions;
/// - whoever wrote in its thread before it;
/// - of a comment that nobody wrote before in its thread, whoever made the page.
///
/// Whoever fits several of them has the first one. Never the writer. Only somebody who can read the page at
/// this moment, under the lock of the workspace, is told: not on a restricted page that they are not on, not
/// in a private space of somebody else, not a guest without a grant, and not somebody who has left. Whoever is
/// mentioned and cannot read the page is simply not told, and the mention stands.
pub(crate) async fn recipients(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    wrote: Wrote<'_>,
) -> Result<Told, DbError> {
    let mut why = concerned(tx, page, wrote).await?;
    why.remove(&tx.scope().user_id());
    let readers = readers_among(tx, page, why.keys().copied()).await?;
    let at = wrote.at;
    Ok(Told { at, why, readers })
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
