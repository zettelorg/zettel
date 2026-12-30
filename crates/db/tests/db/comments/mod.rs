//! Threads about a page, and the comments in them.

mod approval;
mod bodies;
mod deletes;
mod inspect;
mod limits;
mod reads;
mod sources;
mod there;
mod writes;

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiTokenSecret, Comment, CommentAuthor, CommentBody, CommentSaid, Inline, NewThread, PageId,
    Thread, ThreadTarget, TokenScope, UserId,
};
use zettel_db::{Channel, Scope, SecretHash};
use zettel_test_support::fixtures::{CommentWorld, words};

use crate::tree::support::Stage;

/// Pages with threads on them.
async fn commented() -> Result<(Stage, CommentWorld)> {
    let stage = Stage::new().await?;
    let comments = CommentWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    Ok((stage, comments))
}

fn body(text: &str) -> Result<CommentBody> {
    Ok(CommentBody::try_from(words(text))?)
}

fn new(text: &str) -> Result<NewThread> {
    Ok(NewThread {
        target: ThreadTarget::Page,
        text: body(text)?,
    })
}

/// The text of a comment, without what else is in it.
fn text_of(comment: &Comment) -> String {
    let pieces = said(comment).map(CommentBody::as_slice);
    let texts = pieces
        .into_iter()
        .flatten()
        .filter_map(|piece| match piece {
            Inline::Text { text, .. } => Some(text.as_str()),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => None,
        });
    texts.collect()
}

/// What a comment says, if that can be read.
fn said(comment: &Comment) -> Option<&CommentBody> {
    match &comment.said {
        CommentSaid::Text { text } => Some(text),
        CommentSaid::Unreadable => None,
    }
}

/// Who wrote a comment, if the reader is told.
fn author(comment: &Comment) -> Option<UserId> {
    match &comment.by {
        CommentAuthor::Person { person, .. } => Some(person.user_id),
        CommentAuthor::Gone => None,
    }
}

/// What a thread shows in a list: who began it, with which words, and how many answered.
fn shown(thread: &Thread) -> (Option<UserId>, String, u32) {
    let first = &thread.first;
    (author(first), text_of(first), thread.replies)
}

/// A program of the member's that may go everywhere they do.
pub(crate) async fn program(stage: &Stage, scope: TokenScope) -> Result<Scope> {
    let a = &stage.world.a;
    let secret = a.api_token(&stage.test_db, &a.member, scope).await?;
    let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
    let token = stage.db.principal_by_token(&secret, Channel::Rest).await?;
    Ok(stage.db.enter(&token.context("no token")?, a.id).await?)
}

/// How many rows a statement counts.
async fn count(stage: &Stage, sql: &'static str) -> Result<u32> {
    let found = stage.test_db.texts(sql, &[]).await?;
    let found = found.into_iter().flatten().next().context("no number")?;
    Ok(found.parse()?)
}

/// The threads that have no comment, which there must never be.
async fn empty_threads(stage: &Stage) -> Result<u32> {
    count(
        stage,
        "SELECT count(*)::text FROM comment_threads t
          WHERE NOT EXISTS (SELECT 1 FROM comments c WHERE c.thread_id = t.id)",
    )
    .await
}

/// A page of the team that the guest may only read.
async fn page_to_view(stage: &Stage) -> Result<PageId> {
    use zettel_api::{AccessLevel, Grantee};
    use zettel_test_support::fixtures::Tree;

    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let page = tree.page(stage.pages.team.top(), "Shopping").await?;
    let list = tree.extend(page).await?;
    let guest = Grantee::User {
        user_id: stage.world.a.guest.id,
    };
    tree.grant(list, guest, AccessLevel::View).await?;
    Ok(page)
}
