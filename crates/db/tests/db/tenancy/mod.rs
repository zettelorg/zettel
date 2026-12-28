//! Workspaces, members, groups, invites, API tokens and the audit log.

mod activity;
mod audit;
mod credentials;
mod given_spaces;
mod groups;
mod invite_accept;
mod invites;
mod isolation;
mod member_races;
mod members;
mod new_workspaces;
mod page_invite_ends;
mod page_invites;
mod stale_roles;
mod tokens;
mod workspaces;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::sync::broadcast::Receiver;
use zettel_api::{ApiErrorCode, McpWrites, TokenReach, UserId, WorkspaceId};
use zettel_db::{Committed, DbError, Readers, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{
    AssistantWorld, BodyWorld, CommentWorld, Fixture, ImportWorld, PageWorld, TagWorld,
};

use crate::support::token_scope;

/// The reach of most tokens here.
pub(crate) const EVERYWHERE: TokenReach = TokenReach::Workspace {
    mcp: McpWrites::Refused,
};

const DISABLE: &str = "UPDATE users SET disabled_at = now() WHERE id = $1";
const ENABLE: &str = "UPDATE users SET disabled_at = NULL WHERE id = $1";

/// What a client would be told, for a refusal and for a violated constraint alike.
pub(crate) fn code<T>(result: Result<T, DbError>) -> Option<ApiErrorCode> {
    match result {
        Err(DbError::Refused(refusal)) => Some(refusal.code),
        Err(DbError::Constraint { constraint, .. }) => Some(constraint.code()),
        Ok(_)
        | Err(DbError::Unavailable(_) | DbError::OutcomeUnknown(_) | DbError::Internal(_)) => None,
    }
}

/// A workspace's log, oldest line first: what happened, and its detail.
pub(crate) async fn log(db: &TestDb, workspace: WorkspaceId) -> Result<Vec<String>> {
    let lines = db
        .texts(
            "SELECT concat_ws(' ', action, detail) FROM audit_log
              WHERE workspace_id = $1::uuid ORDER BY id",
            &[&workspace.0.to_string()],
        )
        .await?;
    Ok(lines.into_iter().flatten().collect())
}

/// Pages with text, files, tags and comments, an import, the assistant and a conversation with it: for a test that
/// needs a row of the workspace in every table.
pub(crate) async fn furnish(db: &TestDb, workspace: &Fixture) -> Result<PageWorld> {
    let pages = PageWorld::create(db, workspace).await?;
    BodyWorld::create(db, workspace, &pages).await?;
    TagWorld::create(db, workspace, &pages).await?;
    CommentWorld::create(db, workspace, &pages).await?;
    ImportWorld::create(db, workspace, &pages).await?;
    AssistantWorld::create(db, workspace).await?;
    AssistantWorld::talk(db, workspace, &workspace.member, pages.child).await?;
    Ok(pages)
}

/// Every table that has rows of workspaces, and those of this one, as text. The tables come from the
/// catalog, so a new one is looked at too. Only `last_used_at` is left out: using a token changes it.
pub(crate) async fn tenant_rows(
    db: &TestDb,
    workspace: WorkspaceId,
) -> Result<Vec<(String, String)>> {
    let rows = sqlx::query_as(
        "SELECT c.relname::text, query_to_xml(format(
                  'SELECT to_jsonb(t) - ''last_used_at'' AS r FROM %I t
                    WHERE workspace_id = %L ORDER BY 1', c.relname, $1), true, true, '')::text
           FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid
          WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'
            AND a.attname = 'workspace_id'
            -- What is left to delete, which has a test of its own.
            AND c.relname <> 'dropped_blobs'
          ORDER BY c.relname",
    )
    .bind(workspace.0)
    .fetch_all(db.pool())
    .await?;
    Ok(rows)
}

/// Everything announced since the last call.
pub(crate) fn announced(signals: &mut Receiver<Arc<Committed>>) -> Vec<Committed> {
    std::iter::from_fn(|| signals.try_recv().ok())
        .map(|committed| (*committed).clone())
        .collect()
}

/// What a change to the role or the groups of `person` announces.
pub(crate) fn people_changed(workspace: WorkspaceId, person: UserId) -> Committed {
    Committed::Workspace {
        id: workspace,
        signals: vec![
            WorkspaceSignal::MembersChanged,
            WorkspaceSignal::AccessChanged(Readers::People(vec![person])),
        ],
    }
}

/// Returns once `count` statements wait for a lock that another connection holds. Fails if they do not:
/// then nothing kept them from going on.
pub(crate) async fn until_waiting(db: &TestDb, count: i64) -> Result<()> {
    let waiting = async {
        loop {
            let now: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity
                  WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(db.pool())
            .await?;
            if now >= count {
                return anyhow::Ok(());
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(3), waiting)
        .await
        .with_context(|| format!("{count} statements should wait for a lock"))?
}
