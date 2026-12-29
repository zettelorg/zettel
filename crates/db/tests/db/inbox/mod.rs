//! Who is told of a comment, the inbox of each person in a workspace, and what is unread in it.

mod access;
mod changed;
mod flood;
mod gone;
mod marks;
mod order;
mod reads;
mod sources;
mod thin;
mod told;

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Result, ensure};
use tokio::sync::broadcast::Receiver;
use uuid::Uuid;
use zettel_api::{
    CommentBody, CommentId, Inline, NewThread, Notification, NotificationId, NotificationKind,
    NotificationState, PageId, ThreadTarget, Unread, UserId,
};
use zettel_db::{Committed, Scope, WorkspaceSignal};
use zettel_test_support::fixtures::{CommentWorld, words};

use crate::tree::support::Stage;

const MENTION: NotificationKind = NotificationKind::CommentMention;
const REPLY: NotificationKind = NotificationKind::Reply;
const ON_PAGE: NotificationKind = NotificationKind::PageComment;

/// Pages with threads on them, of which nobody was told: they were written with SQL alone.
async fn commented() -> Result<(Stage, CommentWorld)> {
    let stage = Stage::new().await?;
    let comments = CommentWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    Ok((stage, comments))
}

/// Some words, and then a mention of each of these people.
fn mentioning(text: &str, people: &[UserId]) -> Result<CommentBody> {
    let mut line = words(text);
    let mentions = people
        .iter()
        .map(|&user_id| Inline::Mention { id: None, user_id });
    line.extend(mentions);
    Ok(CommentBody::try_from(line)?)
}

/// A new thread about a whole page that mentions these people.
fn thread_for(text: &str, people: &[UserId]) -> Result<NewThread> {
    Ok(NewThread {
        target: ThreadTarget::Page,
        text: mentioning(text, people)?,
    })
}

/// Who has a notification of a comment and of which kind, as the table has it, whatever they can open.
async fn told_of(stage: &Stage, comment: CommentId) -> Result<BTreeMap<UserId, String>> {
    let rows: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT user_id, kind FROM notifications WHERE comment_id = $1")
            .bind(comment.0)
            .fetch_all(stage.test_db.pool())
            .await?;
    ensure!(
        rows.len()
            == rows
                .iter()
                .map(|(person, _)| person)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
        "somebody was told twice of one comment: {rows:?}"
    );
    Ok(rows
        .into_iter()
        .map(|(person, kind)| (UserId(person), kind))
        .collect())
}

/// What a test expects of [`told_of`].
fn kinds<const N: usize>(told: [(UserId, NotificationKind); N]) -> BTreeMap<UserId, String> {
    told.into_iter()
        .map(|(person, kind)| (person, kind.as_str().to_owned()))
        .collect()
}

/// The people who hear that their inbox has changed.
fn hear(mut people: Vec<UserId>) -> WorkspaceSignal {
    people.sort();
    WorkspaceSignal::InboxChanged(people)
}

/// Whether nothing was committed since somebody last listened.
fn is_silent(signals: &mut Receiver<Arc<Committed>>) -> bool {
    signals.try_recv().is_err()
}

/// How many notifications the table has at all.
async fn stored(stage: &Stage) -> Result<i64> {
    Ok(sqlx::query_scalar("SELECT count(*) FROM notifications")
        .fetch_one(stage.test_db.pool())
        .await?)
}

/// So many notifications for a person about comments on a page, each of a writer of its own whom nobody
/// knows, made with SQL alone: what many people told somebody. They are older than what is written after them.
async fn told_by_many(stage: &Stage, page: PageId, person: UserId, number: i32) -> Result<()> {
    sqlx::query(
        "WITH t AS (
           INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
           SELECT $1, uuidv7(), $2, 'page', gen_random_uuid() FROM generate_series(1, $4)
           RETURNING id, created_by
         ), c AS (
           INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
           SELECT $1, uuidv7(), $2, t.id, t.created_by, '[{\"type\":\"text\",\"text\":\"x\",\"marks\":[]}]'::jsonb
             FROM t
           RETURNING id, thread_id, author_id
         ) INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
           SELECT $1, uuidv7(), $3, 'comment_mention', $2, c.thread_id, c.id, c.author_id FROM c",
    )
    .bind(stage.world.a.id.0)
    .bind(page.0)
    .bind(person.0)
    .bind(number)
    .execute(stage.test_db.pool())
    .await?;
    Ok(())
}

/// The whole inbox of somebody, part by part, newest first.
///
/// **The count is of what the list shows.** Whoever reads an inbox in these tests reads it here, and this
/// compares the two each time, so every test that takes access away or gives it back checks that as well.
async fn inbox(stage: &Stage, reader: &Scope) -> Result<Vec<Notification>> {
    let db = &stage.db;
    let (mut all, mut before) = (Vec::new(), None);
    loop {
        let part = db.notifications(reader, None, before).await?;
        ensure!(part.notifications.len() <= 50, "a part is 50 at most");
        all.extend(part.notifications);
        match part.next {
            Some(next) => before = Some(next),
            None => break,
        }
    }
    ensure!(
        all.windows(2).all(|pair| pair[0].id > pair[1].id),
        "newest first, and none twice"
    );
    let unread = all
        .iter()
        .filter(|told| told.state == NotificationState::Unread);
    let unread = u32::try_from(unread.count())?;
    let counted = db.unread(reader).await?;
    ensure!(
        counted == Unread::counted(unread),
        "the count {counted:?} is not of the list, which has {unread} unread"
    );
    for state in [NotificationState::Unread, NotificationState::Read] {
        let part = db.notifications(reader, Some(state), None).await?;
        let of_all = all.iter().filter(|told| told.state == state).take(50);
        let (part, of_all): (Vec<_>, Vec<_>) = (
            part.notifications.iter().map(|told| told.id).collect(),
            of_all.map(|told| told.id).collect(),
        );
        ensure!(
            part == of_all,
            "the {state:?} ones are not those of the list"
        );
    }
    Ok(all)
}

/// The pages that an inbox is about, newest first.
async fn pages_told(stage: &Stage, reader: &Scope) -> Result<Vec<PageId>> {
    let all = inbox(stage, reader).await?;
    Ok(all.iter().map(|told| told.page.page_id).collect())
}

/// The ids of an inbox, newest first.
async fn ids(stage: &Stage, reader: &Scope) -> Result<Vec<NotificationId>> {
    let all = inbox(stage, reader).await?;
    Ok(all.iter().map(|told| told.id).collect())
}
