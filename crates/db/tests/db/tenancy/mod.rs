//! Workspaces, members, groups, invites, API tokens and the audit log.

mod audit;
mod credentials;
mod groups;
mod invite_accept;
mod invites;
mod member_races;
mod members;
mod tokens;
mod workspaces;

use std::sync::Arc;

use anyhow::{Context as _, Result};
use tokio::sync::broadcast::Receiver;
use zettel_api::{ApiErrorCode, ApiTokenSecret, TokenScope, WorkspaceId};
use zettel_db::{Committed, Db, DbError, Scope, SecretHash, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture};

const DISABLE: &str = "UPDATE users SET disabled_at = now() WHERE id = $1";
const ENABLE: &str = "UPDATE users SET disabled_at = NULL WHERE id = $1";

/// What a client would be told, for a refusal and for a violated constraint alike.
fn code<T>(result: Result<T, DbError>) -> Option<ApiErrorCode> {
    match result {
        Err(DbError::Refused(refusal)) => Some(refusal.code),
        Err(DbError::Constraint { constraint, .. }) => Some(constraint.code()),
        Ok(_) | Err(DbError::Unavailable(_) | DbError::Internal(_)) => None,
    }
}

/// A workspace's log, oldest line first: what happened, and its detail.
async fn log(db: &TestDb, workspace: WorkspaceId) -> Result<Vec<String>> {
    let lines = db
        .texts(
            "SELECT concat_ws(' ', action, detail) FROM audit_log
              WHERE workspace_id = $1::uuid ORDER BY id",
            &[&workspace.0.to_string()],
        )
        .await?;
    Ok(lines.into_iter().flatten().collect())
}

/// Everything announced since the last call.
fn announced(signals: &mut Receiver<Arc<Committed>>) -> Vec<Committed> {
    std::iter::from_fn(|| signals.try_recv().ok())
        .map(|committed| (*committed).clone())
        .collect()
}

/// What any change to members and groups announces.
fn people_changed(workspace: WorkspaceId) -> Committed {
    Committed::Workspace {
        id: workspace,
        signals: vec![
            WorkspaceSignal::MembersChanged,
            WorkspaceSignal::AccessChanged,
        ],
    }
}

/// `actor` through an API token.
async fn token_scope(
    test_db: &TestDb,
    db: &Db,
    fixture: &Fixture,
    actor: &Actor,
    scope: TokenScope,
) -> Result<Scope> {
    let secret = fixture.api_token(test_db, actor, scope).await?;
    let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
    let program = db.principal_by_token(&secret).await?;
    Ok(db
        .enter(&program.context("not a valid token")?, fixture.id)
        .await?)
}
