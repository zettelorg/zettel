//! Changing a workspace.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, NewWorkspace, WorkspaceName, WorkspaceSlug};
use zettel_db::{Committed, Constraint, DbError, WorkspaceSignal};

use crate::support::{refused_as, scope, session, world};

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
async fn creating_a_workspace_makes_its_first_owner_and_logs_both() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = session(&db, &world.instance_admin)
        .await?
        .context("signed in")?;
    let admin = root.instance_admin().context("an admin")?;
    let new = NewWorkspace {
        name: WorkspaceName::try_from("Work".to_owned())?,
        slug: WorkspaceSlug::try_from("work".to_owned())?,
    };
    let mut signals = db.signals();
    let created = db.create_workspace(&admin, &new).await?;
    assert_eq!((&created.name, &created.slug), (&new.name, &new.slug));
    let mine = db.me(&root).await?.workspaces;
    assert_eq!(mine.first(), Some(&created));
    let joined = Committed::Workspace {
        id: created.id,
        signals: vec![
            WorkspaceSignal::MembersChanged,
            WorkspaceSignal::AccessChanged,
        ],
    };
    assert_eq!(*signals.try_recv()?, joined);
    let root = world.instance_admin.id.0.to_string();
    for (sql, line) in [
        (
            "SELECT action || ' ' || detail FROM audit_log WHERE actor_id = $1::uuid",
            "member_joined owner",
        ),
        (
            "SELECT action || ' ' || detail FROM instance_audit_log WHERE actor_id = $1::uuid",
            "workspace_created Work",
        ),
    ] {
        assert_eq!(test_db.texts(sql, &[&root]).await?, [Some(line.to_owned())]);
    }

    let again = db.create_workspace(&admin, &new).await;
    assert!(
        matches!(&again, Err(DbError::Constraint { constraint, .. }) if *constraint == Constraint::SlugTaken),
        "{again:?}"
    );
    assert!(signals.try_recv().is_err(), "nothing was announced");
    test_db.close().await
}
