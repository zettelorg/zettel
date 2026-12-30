//! Getting into a workspace on the way: with an invite, and because of a group.

use anyhow::{Context as _, Result};
use axum::http::StatusCode;
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, GroupEffect, GroupRule, InviteRole, Me, PasswordSignIn, WorkspaceRole,
};
use zettel_oidc_mock::{Misbehaviour, Persona};
use zettel_server::Config;
use zettel_test_support::fixtures::Actor;

use super::rig::{Browser, Rig, START, landed, sign_in};

pub(super) const TOKEN: &str = "abababababababababababababababababababababababababababababababab";

pub(super) fn invite(token: &str) -> Value {
    json!({ "purpose": "invite", "token": token })
}

/// Two workspaces of Root's, and an invite into the first.
pub(super) async fn workspaces(rig: &Rig) -> Result<()> {
    let root = rig.root.id.0.to_string();
    for sql in [
        "INSERT INTO workspaces (id, name, slug)
         VALUES (gen_random_uuid(), 'Family', 'family'), (gen_random_uuid(), 'Wiki', 'wiki')",
        "INSERT INTO memberships (workspace_id, user_id, role)
         SELECT w.id, u.id, 'owner' FROM workspaces w, users u WHERE u.instance_role = 'admin'",
    ] {
        rig.db.run(sql, &[]).await?;
    }
    let sql = "INSERT INTO invites (workspace_id, id, token_sha256, role, created_by, expires_at)
               SELECT id, gen_random_uuid(), sha256(convert_to($1, 'UTF8')), 'member', $2::uuid,
                      now() + interval '1 day' FROM workspaces WHERE slug = 'family'";
    rig.db.run(sql, &[TOKEN, &root]).await?;
    Ok(())
}

pub(super) fn roles(me: &Me) -> Vec<(&str, WorkspaceRole)> {
    me.workspaces
        .iter()
        .map(|workspace| (workspace.slug.as_str(), workspace.role))
        .collect()
}

/// Also where only admins sign in with a password: this is how everybody else gets an account then.
#[tokio::test]
async fn an_invite_leads_through_the_provider_into_its_workspace() -> Result<()> {
    let strict = |config: &mut Config| config.password_sign_in = PasswordSignIn::Admins;
    let rig = Rig::with(strict).await?;
    workspaces(&rig).await?;
    let cy = Persona::new("cy");
    let mut browser = Browser::default();
    let answer = rig.go(&mut browser, invite(TOKEN), &cy).await?;
    assert_eq!(landed(&answer)?, "/w/family");
    let me = rig.me(&mut browser).await?.context("signed in")?;
    assert_eq!(roles(&me), [("family", WorkspaceRole::Member)]);

    let answer = Browser::default()
        .post(&rig.app, START, invite(TOKEN))
        .await?;
    assert_eq!(answer.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let unknown = invite(&"cd".repeat(32));
    let answer = Browser::default().post(&rig.app, START, unknown).await?;
    assert_eq!(answer.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    // The person is known now.
    let answer = rig.go(&mut Browser::default(), sign_in("/"), &cy).await?;
    assert_eq!(landed(&answer)?, "/");
    rig.db.close().await
}

#[tokio::test]
async fn an_invite_that_ends_meanwhile_or_does_not_fit_is_told_apart() -> Result<()> {
    let rig = Rig::new().await?;
    workspaces(&rig).await?;
    let mut taken = Persona::new("eve");
    taken.email = rig.ana.email.clone();
    let mut browser = Browser::default();
    let answer = rig.go(&mut browser, invite(TOKEN), &taken).await?;
    assert_eq!(landed(&answer)?, "/login?sso=email_taken");

    let cy = Persona::new("cy");
    let back = rig.at_provider(&mut browser, invite(TOKEN), &cy).await?;
    rig.db.run("DELETE FROM invites", &[]).await?;
    let answer = browser.follow(&rig.app, &back).await?;
    assert_eq!(landed(&answer)?, "/login?sso=invite_invalid");
    assert!(rig.me(&mut browser).await?.is_none());
    assert_eq!(rig.count("SELECT email FROM users").await?, 2);
    rig.db.close().await
}

/// A new session takes the place of the old one here too.
#[tokio::test]
async fn an_invite_ends_the_session_the_browser_had() -> Result<()> {
    let rig = Rig::new().await?;
    workspaces(&rig).await?;
    let before = Browser::of(&rig.ana);
    let cy = Persona::new("cy");
    let answer = rig.go(&mut before.clone(), invite(TOKEN), &cy).await?;
    assert_eq!(landed(&answer)?, "/w/family");
    assert!(rig.me(&mut before.clone()).await?.is_none());
    rig.db.close().await
}

fn rules(config: &mut Config) {
    let rule = |group: &str, slug: &str, role| {
        let workspace = slug.to_owned().try_into().ok()?;
        let group = group.to_owned();
        Some(GroupRule {
            group,
            workspace,
            role,
            effect: GroupEffect::Add,
        })
    };
    if let Some(sso) = &mut config.sso {
        sso.workspaces = [
            rule("*", "wiki", InviteRole::Guest),
            rule("family", "family", InviteRole::Member),
            rule("*", "nowhere", InviteRole::Guest),
        ]
        .into_iter()
        .flatten()
        .collect();
    }
}

#[tokio::test]
async fn a_rule_that_only_adds_brings_people_into_workspaces_and_never_out() -> Result<()> {
    let mut rig = Rig::with(rules).await?;
    workspaces(&rig).await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let guest = ("wiki", WorkspaceRole::Guest);
    let member = ("family", WorkspaceRole::Member);
    let mut browser = Browser::default();
    for (groups, expected) in [
        (&["Family"][..], &[guest][..]),
        (&["family"], &[member, guest]),
        (&[], &[member, guest]),
    ] {
        rig.who.groups = groups.iter().map(|&group| group.to_owned()).collect();
        let answer = rig.go(&mut browser, sign_in("/"), &rig.who).await?;
        assert_eq!(landed(&answer)?, "/", "an unknown workspace is no failure");
        let me = rig.me(&mut browser).await?.context("signed in")?;
        assert_eq!(roles(&me), expected, "{groups:?}");
    }

    // Somebody else, about whose groups nothing is said.
    let ben = Actor::create(rig.db.pool(), "Ben", zettel_api::InstanceRole::User).await?;
    let mut who = Persona::new("ben");
    who.groups = vec!["family".to_owned()];
    rig.connect(&ben, &who).await?;
    rig.provider.misbehave(Misbehaviour::NoClaim("groups"));
    let silent = Misbehaviour::Userinfo("groups", json!(null));
    rig.provider.misbehave(silent);
    rig.go(&mut browser, sign_in("/"), &who).await?;
    let me = rig.me(&mut browser).await?.context("signed in")?;
    assert_eq!(roles(&me), [guest]);
    rig.db.close().await
}

/// The rule names a workspace that is not there yet, or was deleted. Whoever made one with its address would be the
/// owner of what everybody in the group joins, and writes in.
#[tokio::test]
async fn nobody_makes_the_workspace_that_a_group_leads_to() -> Result<()> {
    let rig = Rig::with(rules).await?;
    let new = |slug: &str| json!({ "name": "Kitchen", "slug": slug });
    let let_in = "UPDATE users SET let_in = 'by_provider' WHERE display_name = 'Ana'";
    rig.db.run(let_in, &[]).await?;
    let mut ana = Browser::of(&rig.ana);
    let path = "/api/workspaces";
    for reserved in ["nowhere", "wiki", "family"] {
        let refused = ana.post(&rig.app, path, new(reserved)).await?;
        assert_eq!(refused.refused_as()?, (409, ApiErrorCode::SlugTaken));
    }
    let own = ana.post(&rig.app, path, new("anas")).await?;
    assert_eq!(own.status, StatusCode::CREATED);
    let mut root = Browser::of(&rig.root);
    let made = root.post(&rig.app, path, new("nowhere")).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    rig.db.close().await
}

/// `*=wiki:guest` for everybody: leaving the wiki does not make more of anybody than the rule says, nor does coming back.
#[tokio::test]
async fn a_guest_by_a_rule_makes_none_also_after_leaving() -> Result<()> {
    let rig = Rig::with(|config| {
        rules(config);
        if let Some(sso) = &mut config.sso {
            sso.new_accounts = zettel_api::NewAccounts::Anyone;
        }
    })
    .await?;
    workspaces(&rig).await?;
    let mut cy = Browser::default();
    let new = json!({ "name": "Own", "slug": "own" });
    for again in [false, true] {
        rig.go(&mut cy, sign_in("/"), &Persona::new("cy")).await?;
        let me = rig.me(&mut cy).await?.context("signed in")?;
        assert_eq!(roles(&me), [("wiki", WorkspaceRole::Guest)]);
        let wiki = me.workspaces[0].id.0;
        let leave = format!("/api/workspaces/{wiki}/members/{}", me.user_id.0);
        let left = cy.delete(&rig.app, &leave).await?;
        assert_eq!(left.status, StatusCode::NO_CONTENT);
        let refused = cy.post(&rig.app, "/api/workspaces", new.clone()).await?;
        let not_let_in = (403, ApiErrorCode::WorkspacesNotLetIn);
        assert_eq!(refused.refused_as()?, not_let_in, "{again}");
    }
    rig.db.close().await
}
