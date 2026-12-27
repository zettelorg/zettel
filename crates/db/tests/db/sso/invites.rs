//! Joining a workspace through the provider: with an invite, and because of a group.

use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{InviteRole, InviteToken, NewWorkspaces, SsoFailure, WorkspaceSlug};
use zettel_db::sso::{Admit, NewPurpose, SsoOutcome, SsoPurpose, SsoSession};
use zettel_db::{AccountSignal, Committed, Db, Readers, SecretHash, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER, World};

use super::support::{Claims, by_secret, rules, secret, session, state, user, why};
use crate::identity::still_waits;
use crate::support::{run, session_hash, world};

const MEMBERS: &str = "SELECT u.display_name || ' ' || m.role FROM memberships m
    JOIN users u ON u.id = m.user_id JOIN workspaces w ON w.id = m.workspace_id
    WHERE w.slug = 'a' AND u.display_name IN ('Cy', 'Dee', 'Outsider', 'member-a') ORDER BY 1";
const JOINED: &str = "SELECT u.display_name FROM audit_log l JOIN users u ON u.id = l.subject_id
    WHERE l.action = 'member_joined' ORDER BY 1";
const JOINED_BY_GROUP: &str = "SELECT u.display_name FROM audit_log l
    JOIN users u ON u.id = l.subject_id WHERE l.action = 'member_joined_by_group' ORDER BY 1";
const OPEN: &str = "SELECT id::text FROM invites WHERE accepted_at IS NULL";

fn invite(world: &World) -> Result<SecretHash<InviteToken>> {
    let token = InviteToken::try_from(world.a.invite_token.clone())?;
    Ok(SecretHash::of(&token))
}

async fn names(db: &TestDb, sql: &'static str) -> Result<Vec<String>> {
    Ok(db.texts(sql, &[]).await?.into_iter().flatten().collect())
}

async fn accept(db: &Db, claims: &Claims, world: &World, n: u8) -> Result<SsoOutcome> {
    let (token, invite) = (secret(n), invite(world)?);
    let person = claims.person();
    Ok(db
        .sso_accept_invite(&person, &rules(), &invite, session(&token))
        .await?)
}

#[tokio::test]
async fn an_invite_makes_an_account_a_member_and_a_session() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let invite = invite(&world)?;
    db.begin_sso(&state(1), ISSUER, NewPurpose::Invite(&invite))
        .await?;
    let attempt = db.take_sso_attempt(&state(1), ISSUER).await?;
    let SsoPurpose::Invite(invite) = attempt.context("no attempt")?.purpose else {
        anyhow::bail!("not an invite");
    };

    let (cy, token) = (Claims::of("Cy")?, secret(1));
    let replaced = session_hash(&world.outsider)?;
    let new = SsoSession {
        replaces: Some(&replaced),
        ..session(&token)
    };
    let mut signals = db.signals();
    let joined = db
        .sso_accept_invite(&cy.person(), &rules(), &invite, new)
        .await?;
    let SsoOutcome::Joined(id, slug) = joined else {
        anyhow::bail!("{joined:?}");
    };
    assert_eq!(slug.as_str(), "a");
    let found = by_secret(&db, &token).await?.context("signed in")?;
    assert_eq!(found.user_id(), id);
    let me = db.me(&found).await?;
    assert_eq!(me.workspaces.len(), 1);
    assert_eq!(
        names(&test_db, MEMBERS).await?,
        ["Cy member", "member-a member"]
    );
    assert_eq!(names(&test_db, JOINED).await?, ["Cy"]);
    assert_eq!(
        names(&test_db, OPEN).await?.len(),
        1,
        "only the one of workspace B"
    );
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![
            WorkspaceSignal::MembersChanged,
            WorkspaceSignal::AccessChanged(Readers::People(vec![id])),
        ],
    };
    assert_eq!(*signals.try_recv()?, told);
    let ended = AccountSignal::SessionEnded(world.outsider.session);
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));

    let again = accept(&db, &Claims::of("Dee")?, &world, 2).await?;
    assert_eq!(why(again), Some(SsoFailure::InviteInvalid));
    test_db.close().await
}

/// The second one waits for the workspace, and must leave nothing.
#[tokio::test]
async fn two_people_with_one_link_make_one_account() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let users = "SELECT display_name FROM users";
    let before = names(&test_db, users).await?.len();
    let mut both = JoinSet::new();
    for (n, name) in [(1, "Cy"), (2, "Dee")] {
        let (db, world, claims) = (db.clone(), world.clone(), Claims::of(name)?);
        both.spawn(async move { accept(&db, &claims, &world, n).await });
    }
    let mut outcomes = Vec::new();
    while let Some(done) = both.join_next().await {
        outcomes.push(why(done??));
    }
    outcomes.sort_by_key(Option::is_some);
    assert_eq!(outcomes, [None, Some(SsoFailure::InviteInvalid)]);
    assert_eq!(names(&test_db, users).await?.len(), before + 1);
    assert_eq!(
        names(&test_db, "SELECT subject FROM identities")
            .await?
            .len(),
        1
    );
    assert_eq!(names(&test_db, JOINED).await?.len(), 1);
    test_db.close().await
}

#[tokio::test]
async fn after_a_refusal_the_invite_is_still_open() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let taken = Claims::of("Outsider")?;
    let mut nameless = Claims::of("Cy")?;
    nameless.email = None;
    let gone = &world.a.guest;
    gone.connect(test_db.pool(), ISSUER, None).await?;
    let disable = "UPDATE users SET disabled_at = now() WHERE id = $1";
    run(test_db.pool(), disable, gone).await?;
    let mut disabled = Claims::of("Gone")?;
    disabled.subject = gone.subject();
    for (claims, expected) in [
        (&taken, SsoFailure::EmailTaken),
        (&nameless, SsoFailure::EmailMissing),
        (&disabled, SsoFailure::AccountDisabled),
    ] {
        let refused = accept(&db, claims, &world, 1).await?;
        assert_eq!(why(refused), Some(expected));
        assert_eq!(names(&test_db, OPEN).await?.len(), 2);
    }
    assert_eq!(
        names(&test_db, "SELECT session_id::text FROM sso_sessions").await?,
        [""; 0]
    );
    test_db.close().await
}

/// Somebody with an account joins with it, and a member just gets in.
#[tokio::test]
async fn whoever_has_an_account_uses_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let connect = async |actor: &Actor| {
        actor.connect(pool, ISSUER, None).await?;
        let mut claims = Claims::of("Any")?;
        claims.subject = actor.subject();
        anyhow::Ok(claims)
    };
    let member = connect(&world.a.member).await?;
    let done = accept(&db, &member, &world, 1).await?;
    assert!(matches!(&done, SsoOutcome::Joined(id, slug)
        if *id == world.a.member.id && slug.as_str() == "a"));
    assert!(by_secret(&db, &secret(1)).await?.is_some());
    assert_eq!(names(&test_db, OPEN).await?.len(), 2, "still open");
    assert_eq!(names(&test_db, JOINED).await?, [""; 0]);

    let outsider = connect(&world.outsider).await?;
    assert_eq!(
        user(accept(&db, &outsider, &world, 2).await?)?,
        world.outsider.id
    );
    assert_eq!(
        names(&test_db, MEMBERS).await?,
        ["Outsider member", "member-a member"]
    );
    test_db.close().await
}

/// The admin withdraws it while the person is at the provider.
#[tokio::test]
async fn an_invite_that_was_withdrawn_meanwhile_opens_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    test_db.run("DELETE FROM invites", &[]).await?;
    let refused = accept(&db, &Claims::of("Cy")?, &world, 1).await?;
    assert_eq!(why(refused), Some(SsoFailure::InviteInvalid));
    assert_eq!(
        names(&test_db, "SELECT subject FROM identities").await?,
        [""; 0]
    );
    test_db.close().await
}

/// A password reset of whoever made the invite deletes it, and commits while the acceptance waits for
/// that account. The account that was made for the newcomer must go as well.
#[tokio::test]
async fn an_invite_that_a_reset_ends_meanwhile_leaves_no_account() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let users = "SELECT display_name FROM users";
    let before = names(&test_db, users).await?.len();
    let mut reset = test_db.pool().begin().await?;
    for sql in [
        "SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE",
        "DELETE FROM invites WHERE created_by = $1",
    ] {
        sqlx::query(sql)
            .bind(world.a.admin.id.0)
            .execute(&mut *reset)
            .await?;
    }
    let mut accepting = JoinSet::new();
    accepting.spawn({
        let (db, world, cy) = (db.clone(), world.clone(), Claims::of("Cy")?);
        async move { accept(&db, &cy, &world, 1).await }
    });
    still_waits(&test_db, &mut accepting, 1).await?;
    reset.commit().await?;
    let refused = accepting.join_next().await.context("no task")???;
    assert_eq!(why(refused), Some(SsoFailure::InviteInvalid));
    assert_eq!(names(&test_db, users).await?.len(), before);
    assert!(by_secret(&db, &secret(1)).await?.is_none());
    test_db.close().await
}

fn wanted(all: &[(&str, InviteRole)]) -> Result<Vec<(WorkspaceSlug, InviteRole)>> {
    all.iter()
        .map(|(slug, role)| Ok(((*slug).to_owned().try_into()?, *role)))
        .collect()
}

#[tokio::test]
async fn a_group_brings_people_in_and_changes_nothing_for_members() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let both = wanted(&[
        ("nowhere", InviteRole::Guest),
        ("a", InviteRole::Guest),
        ("b", InviteRole::Admin),
    ])?;
    let unknown = db.join_by_group(world.outsider.id, &both).await?;
    assert_eq!(
        unknown
            .iter()
            .map(WorkspaceSlug::as_str)
            .collect::<Vec<_>>(),
        ["nowhere"]
    );
    assert_eq!(
        names(&test_db, MEMBERS).await?,
        ["Outsider guest", "member-a member"]
    );
    assert_eq!(
        names(&test_db, JOINED_BY_GROUP).await?,
        ["Outsider", "Outsider"]
    );

    // Neither lowered nor raised, and nobody waits for anything: the workspace is locked meanwhile.
    let mut locked = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM workspaces FOR UPDATE")
        .execute(&mut *locked)
        .await?;
    let raise = wanted(&[("a", InviteRole::Admin)])?;
    for actor in [&world.outsider, &world.a.member] {
        let done = db.join_by_group(actor.id, &raise);
        tokio::time::timeout(Duration::from_secs(2), done).await??;
    }
    locked.rollback().await?;
    assert_eq!(
        names(&test_db, MEMBERS).await?,
        ["Outsider guest", "member-a member"]
    );
    assert_eq!(names(&test_db, JOINED_BY_GROUP).await?.len(), 2);
    test_db.close().await
}

#[tokio::test]
async fn two_sign_ins_at_once_join_once_and_a_disabled_account_never() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut both = JoinSet::new();
    for _ in 0..2 {
        let (db, user) = (db.clone(), world.outsider.id);
        let place = wanted(&[("a", InviteRole::Member)])?;
        both.spawn(async move { db.join_by_group(user, &place).await });
    }
    while let Some(done) = both.join_next().await {
        done??;
    }
    assert_eq!(names(&test_db, JOINED_BY_GROUP).await?, ["Outsider"]);

    let gone = &world.b.guest;
    let disable = "UPDATE users SET disabled_at = now() WHERE id = $1";
    run(test_db.pool(), disable, gone).await?;
    let place = wanted(&[("a", InviteRole::Member)])?;
    db.join_by_group(gone.id, &place).await?;
    assert_eq!(names(&test_db, JOINED_BY_GROUP).await?, ["Outsider"]);
    test_db.close().await
}

/// Every way to an account through the provider, and what a rule for a group does to it.
#[tokio::test]
async fn whom_the_provider_and_its_rules_let_in_makes_workspaces() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let told = async |n: u8| {
        let person = by_secret(&db, &secret(n)).await?.context("signed in")?;
        anyhow::Ok(db.me(&person).await?.new_workspaces)
    };
    let (allowed, not_let_in) = (NewWorkspaces::Allowed, NewWorkspaces::NotLetIn);
    test_db
        .run("UPDATE invites SET role = 'guest'", &[])
        .await?;
    accept(&db, &Claims::of("Cy")?, &world, 1).await?;
    assert_eq!(told(1).await?, not_let_in, "invited as a guest");
    test_db.run("DELETE FROM memberships", &[]).await?;
    assert_eq!(told(1).await?, not_let_in, "and gone");

    let by_themselves = async |name: &str, n: u8, rules_say: &[(&str, InviteRole)]| {
        let claims = Claims::of(name)?;
        let token = secret(n);
        let (person, rules) = (claims.person(), rules());
        let come = db.sso_sign_in(&person, &rules, Admit::Anyone, session(&token));
        let SsoOutcome::Done(id) = come.await? else {
            anyhow::bail!("not signed in");
        };
        for (slug, role) in rules_say {
            let slug = WorkspaceSlug::try_from((*slug).to_owned())?;
            db.join_by_group(id, &[(slug, *role)]).await?;
        }
        told(n).await
    };
    let (guest, member) = (InviteRole::Guest, InviteRole::Member);
    assert_eq!(by_themselves("Dee", 2, &[]).await?, allowed);
    // There is no such workspace, so nobody is a guest in it.
    let nowhere = [("nowhere", guest)];
    assert_eq!(by_themselves("Eve", 3, &nowhere).await?, allowed);
    let only_guest = [("a", guest)];
    assert_eq!(by_themselves("Fay", 4, &only_guest).await?, not_let_in);
    test_db.run("DELETE FROM memberships", &[]).await?;
    assert_eq!(told(4).await?, not_let_in, "after leaving");
    assert_eq!(by_themselves("Fay", 5, &only_guest).await?, not_let_in);
    let both = [("a", guest), ("b", member)];
    assert_eq!(by_themselves("Gil", 6, &both).await?, allowed);
    test_db.close().await
}
