//! What a large list costs, in statements: they are what a database over a network is waited for.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};
use zettel_db::sso::{ScimGroupChange, ScimMembers};
use zettel_test_support::fixtures::ISSUER;

use super::Listed;

/// Generous, and far from one for each member.
const MOST: usize = 60;

/// Counts the statements that sqlx says it has run on this thread, which is the only one of a test.
#[derive(Clone, Default)]
struct Statements(Arc<AtomicUsize>);

impl Subscriber for Statements {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == "sqlx::query"
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, _: &Event<'_>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

async fn count<T>(work: impl Future<Output = T>) -> (T, usize) {
    let statements = Statements::default();
    let guard = tracing::subscriber::set_default(statements.clone());
    let done = work.await;
    drop(guard);
    (done, statements.0.load(Ordering::Relaxed))
}

/// Everybody in a company is in one group. One of them comes, it is renamed, emptied, and deleted.
#[tokio::test]
async fn ten_thousand_members_cost_no_more_statements_than_a_few() -> Result<()> {
    let server = Listed::new("").await?;
    let many = "WITH new AS (INSERT INTO users (id, email, display_name, let_in)
                    SELECT gen_random_uuid(), 'new-' || n || '@example.org', 'New ' || n, 'by_provider'
                      FROM generate_series(1, 10000) AS n RETURNING id, email),
                 p AS (INSERT INTO scim_people (id, issuer, subject, user_name, is_active)
                    SELECT gen_random_uuid(), $1, email, email, TRUE FROM new RETURNING id),
                 i AS (INSERT INTO identities (issuer, subject, user_id, provider_groups, last_used_at)
                    SELECT $1, email, id, '{}', now() FROM new),
                 m AS (INSERT INTO memberships (workspace_id, user_id, role)
                    SELECT w.id, new.id, 'member' FROM new, workspaces w WHERE w.slug = 'a')
                INSERT INTO membership_rules (workspace_id, user_id, provider_group, role, follows)
                SELECT w.id, new.id, 'everybody', 'member', TRUE FROM new, workspaces w WHERE w.slug = 'a'";
    server.test.run(many, &[ISSUER]).await?;
    let all = "SELECT id::text FROM scim_people";
    let all = server.test.texts(all, &[]).await?.into_iter().flatten();
    let all: Vec<uuid::Uuid> = all.map(|id| id.parse()).collect::<Result<_, _>>()?;
    let group = server.group("everybody", &[]).await?;
    server
        .members(&group, ScimMembers::Add(all[1..].to_vec()))
        .await?;

    let one = ScimMembers::Add(vec![all[0]]);
    let changes = [
        ScimGroupChange {
            members: vec![one],
            ..ScimGroupChange::default()
        },
        ScimGroupChange {
            name: Some("all".to_owned()),
            ..ScimGroupChange::default()
        },
        ScimGroupChange {
            members: vec![ScimMembers::Are(Vec::new())],
            ..ScimGroupChange::default()
        },
    ];
    for change in changes {
        let changed = server
            .db
            .change_scim_group(&server.caller, group.id, &change);
        let (done, statements) = count(changed).await;
        done?;
        assert!(statements > 3, "they are counted");
        assert!(statements <= MOST, "{statements} for {change:?}");
    }
    // One who comes locks the accounts of nobody else: another's is locked here, by whoever signs in at the moment.
    let mut other = server.test.pool().begin().await?;
    let lock = "SELECT 1 FROM users u JOIN identities i ON i.user_id = u.id JOIN scim_people p ON p.subject = i.subject
                 WHERE p.id = $1 FOR UPDATE OF u";
    sqlx::query(lock).bind(all[1]).execute(&mut *other).await?;
    server
        .members(&group, ScimMembers::Add(vec![all[0]]))
        .await?;
    other.rollback().await?;
    let gone = server.db.delete_scim_group(&server.caller, group.id);
    let (done, statements) = count(gone).await;
    done?;
    assert!(statements <= MOST, "{statements}");
    server.test.close().await
}
