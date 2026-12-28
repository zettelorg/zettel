//! Somebody is made a guest while their request waits for the lock of the workspace. What they were at the start
//! of the request must not count: a guest agrees to nothing, and opens no space.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, SpaceAssistant};
use zettel_test_support::fixtures::{AssistantWorld, PageWorld};

use super::{address, agreed_to, told};
use crate::support::{refused_as, scope, world};
use crate::tenancy::until_waiting;

#[derive(Debug, Clone, Copy)]
enum Attempt {
    Agree,
    Withdraw,
    OpenSpace,
}

const SET_ROLE: &str = "UPDATE memberships SET role = $3 WHERE workspace_id = $1 AND user_id = $2";

#[tokio::test]
async fn whoever_is_made_a_guest_while_they_wait_agrees_to_nothing_and_opens_nothing() -> Result<()>
{
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    AssistantWorld::create(&test_db, &world.a).await?;
    let origin = address(AssistantWorld::ORIGIN)?;
    let (workspace, member) = (world.a.id, &world.a.member);
    let private = pages.private.id;
    for attempt in [Attempt::Agree, Attempt::Withdraw, Attempt::OpenSpace] {
        let by = scope(&db, member, workspace).await?;
        let mut lock = test_db.pool().begin().await?;
        sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
            .bind(workspace.0)
            .execute(&mut *lock)
            .await?;
        let mut running = JoinSet::new();
        let (handle, origin) = (db.clone(), origin.clone());
        running.spawn(async move {
            refused_as(match attempt {
                Attempt::Agree => handle.agree_to_ai(&by, &origin).await,
                Attempt::Withdraw => handle.withdraw_from_ai(&by).await,
                Attempt::OpenSpace => {
                    let opened = handle.set_space_assistant(&by, private, SpaceAssistant::Open);
                    opened.await.map(drop)
                }
            })
        });
        until_waiting(&test_db, 1).await?;
        sqlx::query(SET_ROLE)
            .bind(workspace.0)
            .bind(member.id.0)
            .bind("guest")
            .execute(&mut *lock)
            .await?;
        lock.commit().await?;
        let refused = running.join_next().await.context("no task")?;
        assert_eq!(refused?, Some(ApiErrorCode::Forbidden), "{attempt:?}");
        sqlx::query(SET_ROLE)
            .bind(workspace.0)
            .bind(member.id.0)
            .bind("member")
            .execute(test_db.pool())
            .await?;
    }
    let again = scope(&db, member, workspace).await?;
    assert_eq!(agreed_to(&db, &again).await?, None);
    assert_eq!(told(&db, &again, private).await?, SpaceAssistant::Closed);
    test_db.close().await
}
