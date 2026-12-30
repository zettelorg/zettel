//! What a yes is for: what was shown, by somebody who may, and nothing else.

use anyhow::Result;
use tokio::task::JoinSet;
use zettel_api::ApiErrorCode;
use zettel_db::sso::{GroupRules, KnownGroups};
use zettel_test_support::fixtures::ISSUER;

use super::{Server, change, joins, remove, shown, stands};
use crate::support::refused_as;

/// Between the look and the yes somebody else has come into the group.
#[tokio::test]
async fn a_yes_is_for_what_was_shown_and_nothing_else() -> Result<()> {
    let server = Server::new("").await?;
    let edit = joins("family", "a", "admin", "follow")?;
    let seen = server.preview(&edit).await?.seen;
    let cy = &server.world.outsider;
    server.in_groups(cy, &["family"]).await?;
    let settings = server.settings();
    let yes = server
        .db
        .change_sso_rules(&server.root, settings, &edit, &seen);
    assert_eq!(refused_as(yes.await), Some(ApiErrorCode::Conflict));
    let other = joins("family", "a", "guest", "follow")?;
    let seen = server.preview(&edit).await?.seen;
    let yes = server
        .db
        .change_sso_rules(&server.root, settings, &other, &seen);
    assert_eq!(refused_as(yes.await), Some(ApiErrorCode::Conflict));
    assert_eq!(server.rules().await?, []);
    assert_eq!(server.log().await?, Vec::<String>::new());
    assert_eq!(
        shown(&server.set(&edit).await?),
        ["Outsider: joins as admin"]
    );
    server.test.close().await
}

/// Two admins say yes at the same moment, each to what they were shown.
#[tokio::test]
async fn two_admins_take_turns() -> Result<()> {
    let server = Server::new("").await?;
    let edit = joins("family", "a", "member", "follow")?;
    let seen = server.preview(&edit).await?.seen;
    let mut both = JoinSet::new();
    for _ in 0..2 {
        let (db, root) = (server.db.clone(), server.root.clone());
        let (edit, seen) = (edit.clone(), seen.clone());
        both.spawn(async move {
            let settings = GroupRules {
                issuer: ISSUER,
                workspaces: &[],
                groups: &[],
            };
            db.change_sso_rules(&root, settings, &edit, &seen).await
        });
    }
    let mut refused = Vec::new();
    while let Some(done) = both.join_next().await {
        refused.push(refused_as(done?));
    }
    refused.sort_by_key(Option::is_some);
    assert_eq!(refused, [None, Some(ApiErrorCode::Conflict)]);
    assert_eq!(server.rules().await?.len(), 1);

    // And whoever is no admin any more says nothing.
    let demote = "UPDATE users SET instance_role = 'user' WHERE id = $1::uuid";
    let root = server.world.instance_admin.id.0.to_string();
    server.test.run(demote, &[&root]).await?;
    let edit = remove(&server.id().await?)?;
    let seen = server.preview(&edit).await?.seen;
    let settings = server.settings();
    let late = server
        .db
        .change_sso_rules(&server.root, settings, &edit, &seen);
    assert_eq!(refused_as(late.await), Some(ApiErrorCode::Forbidden));
    server.test.close().await
}

/// More would hold the lock of the workspace for too long. The settings bring people in one by one.
#[tokio::test]
async fn a_change_is_for_five_hundred_things_at_most() -> Result<()> {
    let server = Server::new("").await?;
    let more = "WITH new AS (
                    INSERT INTO users (id, email, display_name, let_in)
                    SELECT gen_random_uuid(), 'new-' || n || '@example.org', 'New ' || n, 'by_provider'
                      FROM generate_series(1, 501) AS n RETURNING id, email)
                INSERT INTO identities (issuer, subject, user_id, provider_groups)
                SELECT $1, email, id, '{family}' FROM new";
    server.test.run(more, &[ISSUER]).await?;
    let edit = joins("family", "a", "member", "follow")?;
    let too_many = server.preview(&edit).await;
    assert_eq!(refused_as(too_many), Some(ApiErrorCode::Conflict));
    let one = "UPDATE identities SET provider_groups = NULL WHERE subject = 'new-7@example.org'";
    server.test.run(one, &[]).await?;
    let shown = server.set(&edit).await?;
    assert_eq!((shown.effect_count, shown.effects.len()), (500, 200));
    let there = "SELECT 'x' FROM memberships m JOIN identities i USING (user_id) WHERE i.subject LIKE 'new-%'";
    assert_eq!(server.test.texts(there, &[]).await?.len(), 500);
    server.test.close().await
}

/// The rule that is taken away does nothing by it, so what it does looks the same. But it is another rule by then.
#[tokio::test]
async fn a_yes_is_for_the_rule_as_it_was_shown() -> Result<()> {
    let server = Server::new("").await?;
    server
        .set(&joins("family", "a", "member", "follow")?)
        .await?;
    let id = server.id().await?;
    let gone = remove(&id)?;
    let seen = server.preview(&gone).await?.seen;
    server.set(&change(&id, "admin", "add")?).await?;
    let settings = server.settings();
    let yes = server
        .db
        .change_sso_rules(&server.root, settings, &gone, &seen);
    assert_eq!(refused_as(yes.await), Some(ApiErrorCode::Conflict));
    assert_eq!(server.rules().await?.len(), 1);
    server.test.close().await
}

/// Somebody is looked at with the rules of a moment ago, and an admin has changed them since. What the older ones say is
/// not what stays.
#[tokio::test]
async fn whoever_is_looked_at_by_older_rules_is_looked_at_once_more() -> Result<()> {
    let server = Server::new("").await?;
    let older = server.db.sso_rules_with(server.settings()).await?;
    server
        .set(&joins("family", "a", "member", "follow")?)
        .await?;
    let cy = &server.world.outsider;
    server.in_groups(cy, &["family"]).await?;
    let groups = ["family".to_owned()];
    let known = KnownGroups::new(&groups);
    let rules = (server.settings(), &older);
    server.db.follow_all_rules(cy.id, rules, known).await?;
    let there = stands(&server).await?;
    assert!(there.contains(&"a Outsider member".to_owned()));
    server.test.close().await
}
