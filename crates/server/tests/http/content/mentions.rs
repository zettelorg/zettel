//! People who are mentioned in the text of a page, over HTTP: from the change of a program to the inbox. Who is told of
//! which mention is in the tests of `zettel-db`.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use zettel_api::{
    CommentAuthor, CreatedPage, EditedThrough, NotificationAbout, NotificationList, PageId,
    TokenScope, VersionId,
};
use zettel_server::tell_of_mentions;
use zettel_test_support::fixtures::{Actor, Bodies};

use super::support::{Stage, append, replace, until};
use crate::tenancy::{send, send_with_token, uri};

/// A stage whose server tells people of mentions.
struct Telling {
    stage: Stage,
    stop: CancellationToken,
    _telling: JoinSet<()>,
}

impl Telling {
    async fn new() -> Result<Self> {
        let stage = Stage::new().await?;
        let stop = CancellationToken::new();
        let mut telling = JoinSet::new();
        let db = stage.app.state()?.db().clone();
        telling.spawn(tell_of_mentions(db, stop.clone()));
        Ok(Self {
            stage,
            stop,
            _telling: telling,
        })
    }

    async fn close(self) -> Result<()> {
        self.stop.cancel();
        self.stage.close().await
    }

    /// Waits until the text is read, lets the minute go by, and waits until everybody is told.
    async fn told(&self, page: PageId) -> Result<()> {
        self.stage.settled(page).await?;
        let db = &self.stage.db;
        let due = "UPDATE page_mentions SET due_at = now() WHERE due_at IS NOT NULL";
        db.run(due, &[]).await?;
        until(async || {
            let waiting = "SELECT mention_id FROM page_mentions WHERE due_at IS NOT NULL";
            Ok(db.texts(waiting, &[]).await?.is_empty())
        })
        .await
    }

    /// The mentions that somebody has in their inbox, newest first.
    async fn inbox(&self, who: &Actor) -> Result<Vec<(PageId, NotificationAbout)>> {
        let stage = &self.stage;
        let at = uri(&stage.world.a, "/notifications");
        let inbox = send(&stage.app, who, Method::GET, &at, Value::Null).await?;
        let inbox = inbox.json::<NotificationList>()?.items.into_iter();
        Ok(inbox.map(|told| (told.page.page_id, told.about)).collect())
    }
}

fn mention(who: &Actor) -> String {
    format!("[@somebody](zettel:user/{})", who.id.0)
}

/// Through what a mention was written, if it is one.
fn through(about: &NotificationAbout) -> Result<Option<&EditedThrough>> {
    let NotificationAbout::PageMention {
        by: CommentAuthor::Person { through, .. },
        ..
    } = about
    else {
        anyhow::bail!("{about:?}");
    };
    Ok(through.as_ref())
}

/// **A program that mentions somebody says that it is one**, on a page that is there and on one that it makes. Whatever
/// it does with the text afterwards, the same mention tells nobody again: it is moved, and written anew without its id.
#[tokio::test]
async fn a_program_mentions_somebody_once() -> Result<()> {
    let telling = Telling::new().await?;
    let (stage, a) = (&telling.stage, &telling.stage.world.a);
    let page = stage.pages.child;
    let token = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let ask = format!("Ask {} about it", mention(&a.admin));
    let put = (page, "/markdown");
    let written = stage
        .ask_with(&token, Method::PUT, put, append(&ask))
        .await?;
    assert_eq!(written.status, StatusCode::OK, "{written:?}");
    telling.told(page).await?;
    let first = telling.inbox(&a.admin).await?;
    let [(on, about)] = &first[..] else {
        anyhow::bail!("{first:?}");
    };
    assert_eq!(*on, page);
    assert!(matches!(through(about)?, Some(EditedThrough::Rest { .. })));

    let moved = format!(
        "# Plan\n\nIt is **now** about\n\n- {} and more",
        mention(&a.admin)
    );
    let moved = stage.ask_with(&token, Method::PUT, put, replace(&moved, Value::Null));
    let moved = moved.await?;
    assert_eq!(moved.status, StatusCode::OK, "{moved:?}");
    telling.told(page).await?;
    assert_eq!(telling.inbox(&a.admin).await?, first);

    let new = json!({ "title": "Trip", "space_id": stage.pages.team.id, "markdown": ask });
    let pages = uri(a, "/pages");
    let made = send_with_token(&stage.app, &token, Method::POST, &pages, new).await?;
    let made = made.json::<CreatedPage>()?.id;
    telling.told(made).await?;
    let both = telling.inbox(&a.admin).await?;
    assert_eq!(both.len(), 2);
    assert_eq!(both[0].0, made);
    assert!(through(&both[0].1)?.is_some());
    assert_eq!(both[1], first[0]);
    telling.close().await
}

/// **Bringing a version back tells nobody**, also of a mention that no page has had since anybody was told of them. The
/// same person is told of what somebody writes afterwards.
#[tokio::test]
async fn a_version_that_comes_back_mentions_nobody() -> Result<()> {
    let telling = Telling::new().await?;
    let (stage, a) = (&telling.stage, &telling.stage.world.a);
    let page = stage.pages.child;
    let bodies = Bodies::new(&stage.db, a).await?;
    let old = zettel_api::Block::new(zettel_api::BlockContent::Paragraph {
        text: vec![zettel_api::Inline::Mention {
            id: Some("old".to_owned().try_into()?),
            user_id: a.admin.id,
        }],
    });
    let version: VersionId = bodies.older_version(page, &[old]).await?;
    let rest = format!("/versions/{}/restore", version.0);
    let back = stage.ask(stage.member(), Method::POST, (page, &rest), Value::Null);
    let back = back.await?;
    assert_eq!(back.status, StatusCode::OK, "{back:?}");
    telling.told(page).await?;
    let known = "SELECT mention_id || ' ' || state FROM page_mentions WHERE page_id = $1::uuid";
    let known = stage.db.texts(known, &[&page.0.to_string()]).await?;
    let known = known.into_iter().next().flatten().context("not known")?;
    assert_eq!(known, "old quiet");
    assert_eq!(telling.inbox(&a.admin).await?, []);

    let written = stage.write(page, append(&mention(&a.admin))).await?;
    assert_eq!(written.status, StatusCode::OK, "{written:?}");
    telling.told(page).await?;
    let told = telling.inbox(&a.admin).await?;
    assert_eq!(told.len(), 1);
    assert_eq!(through(&told[0].1)?, None);
    telling.close().await
}
