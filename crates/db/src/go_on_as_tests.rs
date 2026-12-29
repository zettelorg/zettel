//! Going on in the name of somebody who is a member already.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, WorkspaceRole};

use crate::once::Unnamed;

use super::tests::{code, mark, marked, next, scope, until_queued, world};

#[tokio::test]
async fn a_member_goes_on_with_their_role_and_nothing_is_written() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut signals = db.signals();
    let everything = "SELECT concat_ws(' ', user_id, role, joined_at) FROM memberships
                      UNION ALL SELECT concat_ws(' ', id, action) FROM audit_log ORDER BY 1";
    let before = test_db.texts(everything, &[]).await?;
    for (n, (actor, role)) in [
        (&world.a.guest, WorkspaceRole::Guest),
        (&world.a.admin, WorkspaceRole::Admin),
    ]
    .into_iter()
    .enumerate()
    {
        let tx = db.write_as_invitee(world.a.id, Unnamed::Machine).await?;
        let mut tx = tx.go_on_as(actor.id).await?;
        assert_eq!(
            (tx.scope().user_id(), tx.scope().shown_role()),
            (actor.id, role)
        );
        assert_eq!(tx.scope().workspace_id(), world.a.id);
        // What was signalled in one name is announced in the end, whoever ends it.
        let n = u128::try_from(n)?;
        tx.signal(mark(n));
        let tx = tx.hand_over().go_on_as(world.a.owner.id).await?;
        assert_eq!(tx.scope().shown_role(), WorkspaceRole::Owner);
        tx.commit().await?;
        assert_eq!(next(&mut signals).await?, marked(world.a.id, n));
    }
    assert_eq!(test_db.texts(everything, &[]).await?, before);
    test_db.close().await
}

#[tokio::test]
async fn somebody_who_is_no_member_there_does_not_go_on() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for stranger in [&world.outsider, &world.b.owner, &world.instance_admin] {
        let tx = db.write_as_invitee(world.a.id, Unnamed::Machine).await?;
        let refused = tx
            .go_on_as(stranger.id)
            .await
            .err()
            .context("it was let in")?;
        assert_eq!(code(&refused), Some(ApiErrorCode::NotFound));
    }
    test_db.close().await
}

/// They are removed while somebody waits for the lock in their name.
#[tokio::test]
async fn a_member_who_is_removed_at_the_same_moment_does_not_go_on() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut removing = db.write_in(&owner).await?;
    let mut waiting = JoinSet::new();
    let (other, workspace, guest) = (db.clone(), world.a.id, world.a.guest.id);
    waiting.spawn(async move {
        let tx = other.write_as_invitee(workspace, Unnamed::Machine).await?;
        tx.go_on_as(guest).await.map(drop)
    });
    until_queued(&db, workspace, 1).await?;
    sqlx::query("DELETE FROM memberships WHERE user_id = $1")
        .bind(guest.0)
        .execute(removing.conn())
        .await?;
    removing.commit().await?;
    let refused = waiting.join_next().await.context("no task")??;
    assert_eq!(
        refused.err().as_ref().and_then(code),
        Some(ApiErrorCode::NotFound)
    );
    test_db.close().await
}
