//! Changing a workspace.

use anyhow::Result;
use zettel_api::{ApiErrorCode, WorkspaceName};
use zettel_db::{Committed, WorkspaceSignal};

use crate::support::{refused_as, scope, world};

#[tokio::test]
async fn an_admin_renames_a_workspace_and_it_is_logged() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut signals = db.signals();
    let name = WorkspaceName::try_from("Smith Family".to_owned())?;

    let member = scope(&db, &world.a.member, world.a.id).await?;
    let refused = db.rename_workspace(&member, &name).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));

    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let renamed = db.rename_workspace(&admin, &name).await?;
    assert_eq!((&renamed.name, renamed.slug.as_str()), (&name, "a"));
    assert_eq!(renamed.role, admin.role());

    let signals = signals.try_recv()?;
    let changed = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::WorkspaceChanged],
    };
    assert_eq!(*signals, changed);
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
