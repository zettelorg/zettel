//! Changing a workspace.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, WorkspaceName};
use zettel_db::{ClientInfo, Db, DbError, Scope, SecretHash, Signal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

async fn scope(db: &Db, world: &World, actor: &Actor) -> Result<Scope> {
    let secret = SecretHash::of(&actor.session_token);
    let session = db
        .principal_by_session(&secret, ClientInfo::default())
        .await?;
    let session = session.context("not signed in")?;
    Ok(db.enter(&session.into(), world.a.id).await?)
}

#[tokio::test]
async fn an_admin_renames_a_workspace_and_it_is_logged() -> Result<()> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let db = Db::from_pool(test_db.pool().clone());
    let mut signals = db.signals();
    let name = WorkspaceName::try_from("Smith Family".to_owned())?;

    let member = scope(&db, &world, &world.a.member).await?;
    let refused = db.rename_workspace(&member, &name).await;
    assert!(
        matches!(&refused, Err(DbError::Refused(r)) if r.code == ApiErrorCode::Forbidden),
        "{refused:?}"
    );

    let admin = scope(&db, &world, &world.a.admin).await?;
    let renamed = db.rename_workspace(&admin, &name).await?;
    assert_eq!((&renamed.name, renamed.slug.as_str()), (&name, "a"));
    assert_eq!(renamed.role, admin.role());

    let committed = signals.try_recv()?;
    assert_eq!(committed.workspace_id, Some(world.a.id));
    assert_eq!(committed.signals, [Signal::WorkspaceChanged]);
    let log: Vec<(String, Option<String>, bool)> =
        sqlx::query_as("SELECT action, detail, actor_id = $1 FROM audit_log")
            .bind(world.a.admin.id.0)
            .fetch_all(test_db.pool())
            .await?;
    let line = (
        "workspace_renamed".to_owned(),
        Some("Smith Family".to_owned()),
        true,
    );
    assert_eq!(log, [line], "a refused change writes no line");
    test_db.close().await
}
