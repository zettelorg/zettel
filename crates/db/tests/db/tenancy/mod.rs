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

use anyhow::Result;
use tokio::sync::broadcast::Receiver;
use zettel_api::{ApiErrorCode, TokenReach, UserId, WorkspaceId};
use zettel_db::{Committed, DbError, Readers, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{
    AssistantWorld, BodyWorld, CommentWorld, DatabaseWorld, Fixture, ImportWorld, PageWorld,
    TagWorld,
};

use crate::support::token_scope;

/// The reach of most tokens here.
pub(crate) const EVERYWHERE: TokenReach = TokenReach::EVERYWHERE;

const DISABLE: &str = "UPDATE users SET disabled_at = now() WHERE id = $1";
const ENABLE: &str = "UPDATE users SET disabled_at = NULL WHERE id = $1";

/// What a client would be told, for a refusal and for a violated constraint alike.
pub(crate) fn code<T>(result: Result<T, DbError>) -> Option<ApiErrorCode> {
    match result {
        Err(DbError::Refused(refusal) | DbError::RefusedNamed { refusal, .. }) => {
            Some(refusal.code)
        }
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

/// In every workspace a program has changed a value, and what it took can be put back.
const TAKEN: [&str; 2] = [
    "INSERT INTO taken_values (workspace_id, page_id, property_id, user_id, token_id, slot)
     SELECT v.workspace_id, v.page_id, v.property_id, m.user_id, uuidv7(), uuidv7()
       FROM property_values v JOIN memberships m ON m.workspace_id = v.workspace_id
     ON CONFLICT DO NOTHING",
    "INSERT INTO token_activity_values (workspace_id, activity_id, page_id, property_id, was, became)
     SELECT v.workspace_id, a.id, v.page_id, v.property_id, '\"Then\"', '\"Now\"'
       FROM property_values v JOIN token_activity a ON a.workspace_id = v.workspace_id
     ON CONFLICT DO NOTHING",
];

/// Pages with text, files, tags and comments, databases with rows, columns and views, an import, the assistant and
/// a conversation with it: for a test that needs a row of the workspace in every table.
pub(crate) async fn furnish(db: &TestDb, workspace: &Fixture) -> Result<PageWorld> {
    let pages = PageWorld::create(db, workspace).await?;
    BodyWorld::create(db, workspace, &pages).await?;
    TagWorld::create(db, workspace, &pages).await?;
    CommentWorld::create(db, workspace, &pages).await?;
    DatabaseWorld::create(db, workspace, &pages).await?;
    for statement in TAKEN {
        db.run(statement, &[]).await?;
    }
    ImportWorld::create(db, workspace, &pages).await?;
    AssistantWorld::create(db, workspace).await?;
    AssistantWorld::talk(db, workspace, &workspace.member, pages.child).await?;
    let again = "INSERT INTO search_again (workspace_id, pages) VALUES ($1::uuid, ARRAY[$2::uuid])";
    let ids = [workspace.id.0.to_string(), pages.root.0.to_string()];
    let meaning = "INSERT INTO page_meaning (workspace_id, page_id, search_version, made_by, of_text, of_comments)
        VALUES ($1::uuid, $2::uuid, gen_random_uuid(), decode(repeat('00', 16), 'hex'), '\\x01', '\\x02')";
    let done = "INSERT INTO meaning_done (workspace_id, made_by)
        SELECT workspace_id, made_by FROM page_meaning WHERE workspace_id = $1::uuid AND page_id = $2::uuid";
    for statement in [again, meaning, done] {
        db.run(statement, &ids.each_ref().map(String::as_str))
            .await?;
    }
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
    db.until_waiting(usize::try_from(count)?).await
}
