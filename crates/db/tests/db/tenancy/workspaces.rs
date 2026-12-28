//! Changing a workspace.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, WorkspaceName, WorkspaceSlug};
use zettel_db::{Committed, WorkspaceSignal};
use zettel_test_support::fixtures::{
    AssistantWorld, BodyWorld, CommentWorld, DatabaseWorld, ImportWorld, PageWorld, PublicWorld,
    TagWorld,
};

use super::isolation::{BY_A_RULE, TOLD};
use super::{announced, tenant_rows};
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
    assert_eq!(renamed.role, admin.shown_role());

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

#[tokio::test]
async fn every_member_sees_the_workspace_with_their_own_role() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for actor in [&world.a.guest, &world.a.owner] {
        let scope = scope(&db, actor, world.a.id).await?;
        let seen = db.workspace(&scope).await?;
        assert_eq!((seen.id, seen.name.as_str()), (world.a.id, "Workspace a"));
        assert_eq!((seen.slug.as_str(), seen.role), ("a", scope.shown_role()));
    }
    test_db.close().await
}

#[tokio::test]
async fn deleting_a_workspace_takes_every_row_of_it_and_no_other() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let elsewhere = scope(&db, &world.b.owner, world.b.id).await?;
    for workspace in [&world.a, &world.b] {
        let pages = PageWorld::create(&test_db, workspace).await?;
        BodyWorld::create(&test_db, workspace, &pages).await?;
        TagWorld::create(&test_db, workspace, &pages).await?;
        ImportWorld::create(&test_db, workspace, &pages).await?;
        AssistantWorld::create(&test_db, workspace).await?;
        PublicWorld::create(&test_db, workspace, &pages).await?;
        CommentWorld::create(&test_db, workspace, &pages).await?;
        DatabaseWorld::create(&test_db, workspace, &pages).await?;
    }
    for told in TOLD {
        test_db.run(told, &[]).await?;
    }
    // A line in both logs, so that no table is empty.
    let name = WorkspaceName::try_from("Family".to_owned())?;
    db.rename_workspace(&owner, &name).await?;
    db.rename_workspace(&elsewhere, &name).await?;
    test_db.run(BY_A_RULE, &[]).await?;
    // Of the import that is over, in both.
    db.clean_up_dropped().await;
    let before = tenant_rows(&test_db, world.a.id).await?;
    assert!(
        before.iter().all(|(_, rows)| !rows.is_empty()),
        "{before:?}"
    );
    let others = tenant_rows(&test_db, world.b.id).await?;
    let counts = "SELECT (SELECT count(*) FROM pages WHERE workspace_id = $1::uuid) || ' pages, ' ||
                         (SELECT count(*) FROM memberships WHERE workspace_id = $1::uuid) || ' members'";
    let counts = test_db.texts(counts, &[&world.a.id.0.to_string()]).await?;
    let counts = counts[0].clone().context("no counts")?;
    let mut signals = db.signals();

    let slug = WorkspaceSlug::try_from("a".to_owned())?;
    let wrong = WorkspaceSlug::try_from("b".to_owned())?;
    let refused = db.delete_workspace(&owner, &wrong).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::BadRequest));
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let refused = db.delete_workspace(&admin, &slug).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);
    assert!(announced(&mut signals).is_empty());

    db.delete_workspace(&owner, &slug).await?;
    // The bytes of files go a moment later.
    db.clean_up_dropped().await;
    let after = tenant_rows(&test_db, world.a.id).await?;
    assert_eq!(after.len(), before.len());
    assert!(after.iter().all(|(_, rows)| rows.is_empty()), "{after:?}");
    assert_eq!(tenant_rows(&test_db, world.b.id).await?, others);
    let deleted = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::WorkspaceDeleted],
    };
    assert_eq!(announced(&mut signals), [deleted]);
    let (owner_id, workspace) = (world.a.owner.id.0, world.a.id.0);
    let log = test_db
        .texts(
            "SELECT action || ' ' || detail FROM instance_audit_log
              WHERE actor_id = $1::uuid AND subject_id = $2::uuid",
            &[&owner_id.to_string(), &workspace.to_string()],
        )
        .await?;
    assert_eq!(log, [Some(format!("workspace_deleted Family ({counts})"))]);

    // Whoever still holds a scope finds nothing.
    let gone = db.workspace(&owner).await;
    assert_eq!(refused_as(gone), Some(ApiErrorCode::NotFound));
    let again = db.delete_workspace(&owner, &slug).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
    test_db.close().await
}
