//! What is written down about programs, below what a client sees of it.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, TokenScope};
use zettel_db::{Intent, NewReads};

use crate::support::{refused_as, scope, token_scope, world};

const LINES: &str = "SELECT via || ' ' || operation || ' ' || coalesce(outcome, 'open')
                       FROM token_activity ORDER BY id";

#[tokio::test]
async fn a_token_that_has_ended_begins_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let program = token_scope(&test_db, &db, a, &a.member, TokenScope::Write).await?;
    let begun = db
        .begin_activity(program.clone(), "create_page", None, Intent::ToChange)
        .await?;
    assert!(begun.activity().is_some());
    test_db.run("DELETE FROM api_tokens", &[]).await?;
    let late = db
        .begin_activity(program, "trash_page", None, Intent::ToChange)
        .await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::Unauthenticated));

    let person = scope(&db, &a.member, a.id).await?;
    let person = db
        .begin_activity(person, "create_page", None, Intent::ToChange)
        .await?;
    assert!(person.activity().is_none(), "nobody's program");
    // The line about what it began is still there, though the token is not.
    let lines = test_db.texts(LINES, &[]).await?;
    assert_eq!(lines, [Some("rest create_page open".to_owned())]);
    test_db.close().await
}

/// A total that no number can hold must not lose what was counted before.
#[tokio::test]
async fn reads_add_up_and_stay_a_number() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let read = |pages, searches| NewReads {
        workspace_id: a.id,
        user_id: a.member.id,
        token_id: a.token,
        pages,
        searches,
    };
    let member = scope(&db, &a.member, a.id).await?;
    for (pages, searches, total) in [
        (3, 1, (3, 1)),
        (4, 0, (7, 1)),
        (u32::MAX, 0, (2_147_483_647, 1)),
    ] {
        db.add_token_reads(&[read(pages, searches)]).await?;
        let [today] = db
            .token_reads(&member)
            .await?
            .try_into()
            .ok()
            .context("not one line")?;
        assert_eq!((today.pages, today.searches), total);
        assert_eq!(today.token_name.as_str(), "Script");
    }
    // One that has ended, and one that is not in this workspace.
    let elsewhere = NewReads {
        workspace_id: world.b.id,
        ..read(1, 1)
    };
    db.add_token_reads(&[elsewhere]).await?;
    let all = test_db
        .texts("SELECT pages::text FROM token_reads", &[])
        .await?;
    assert_eq!(all.len(), 1);
    test_db.close().await
}
