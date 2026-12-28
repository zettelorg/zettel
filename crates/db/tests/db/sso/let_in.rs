//! Whether an account that came through the provider, or that a rule for a group has let in, makes workspaces. The rule
//! itself is in `tenancy/new_workspaces.rs`.

use anyhow::{Context as _, Result};
use zettel_api::{InviteRole, InviteToken, NewWorkspaces, PasswordSignIn, WorkspaceRole};
use zettel_db::sso::{Admit, KnownGroups, SsoOutcome};
use zettel_db::{Db, SecretHash, SessionPrincipal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER, World};

use super::support::{Claims, by_secret, rules, secret, session as new_session};
use crate::support::{connect_everybody, group_rules, joins, scope, session, world};

/// Nobody has let them in, and the rules of a server decide what becomes of them.
struct Stage {
    test_db: TestDb,
    world: World,
    db: Db,
}

impl Stage {
    async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        connect_everybody(&test_db).await?;
        Ok(Self { test_db, world, db })
    }

    /// Somebody new signs in, on a server where everybody may.
    async fn arrives(
        &self,
        name: &str,
        n: u8,
        rules_say: &str,
        groups: &[&str],
    ) -> Result<SessionPrincipal> {
        let (claims, token, own) = (Claims::of(name)?, secret(n), rules());
        let person = claims.person();
        let come = self
            .db
            .sso_sign_in(&person, &own, Admit::Anyone, new_session(&token));
        anyhow::ensure!(matches!(come.await?, SsoOutcome::Done(_)), "not signed in");
        let person = by_secret(&self.db, &token).await?.context("signed in")?;
        self.follows(&person, rules_say, groups).await?;
        Ok(person)
    }

    /// The part of a sign-in that looks at the groups.
    async fn follows(&self, person: &SessionPrincipal, rules: &str, groups: &[&str]) -> Result<()> {
        let groups: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
        let rules = group_rules(rules)?;
        let known = KnownGroups::new(&groups);
        let followed = self
            .db
            .follow_groups(person.user_id(), joins(&rules), known);
        followed.await?;
        Ok(())
    }

    /// How they stand in a workspace, and whether they make their own.
    async fn stands(&self, person: &SessionPrincipal) -> Result<String> {
        let me = self.db.me(person).await?;
        let mut told: Vec<String> = me
            .workspaces
            .iter()
            .map(|one| format!("{} {}", one.slug.as_str(), one.role.as_str()))
            .collect();
        told.push(
            match me.new_workspaces {
                NewWorkspaces::Allowed => "makes",
                NewWorkspaces::NotLetIn => "not let in",
                NewWorkspaces::LimitReached { .. } | NewWorkspaces::OnlyAdmins => "something else",
            }
            .to_owned(),
        );
        Ok(told.join(", "))
    }

    async fn person(&self, actor: &Actor) -> Result<SessionPrincipal> {
        session(&self.db, actor).await?.context("signed in")
    }
}

#[tokio::test]
async fn a_rule_decides_about_somebody_new() -> Result<()> {
    let stage = Stage::new().await?;
    for (n, name, rules, expected) in [
        (1, "Ann", "", "makes"),
        // Nobody is a guest in a workspace that is not there.
        (2, "Bea", "*=nowhere:guest", "makes"),
        (3, "Cal", "others=a:guest", "makes"),
        (4, "Dee", "*=a:guest", "a guest, not let in"),
        (5, "Eve", "family=a:guest:follow", "a guest, not let in"),
        (6, "Fay", "family=a:member", "a member, makes"),
        (7, "Gil", "family=a:admin:follow", "a admin, makes"),
        (
            8,
            "Hal",
            "*=a:guest family=b:member",
            "a guest, b member, makes",
        ),
        (
            9,
            "Ida",
            "family=a:member *=b:guest",
            "a member, b guest, makes",
        ),
    ] {
        let person = stage.arrives(name, n, rules, &["family"]).await?;
        assert_eq!(stage.stands(&person).await?, expected, "{rules}");
    }
    stage.test_db.close().await
}

/// What somebody was let in as is not taken back with the workspace: whoever was a member once was let in. And whom a
/// rule made only a guest does not get more by losing even that.
#[tokio::test]
async fn it_stays_when_the_rule_takes_them_out() -> Result<()> {
    let stage = Stage::new().await?;
    let rules = "family=a:member:follow visitors=a:guest:follow";
    let cy = stage.arrives("Cy", 1, rules, &["visitors"]).await?;
    assert_eq!(stage.stands(&cy).await?, "a guest, not let in");
    stage.follows(&cy, rules, &["others"]).await?;
    assert_eq!(stage.stands(&cy).await?, "not let in");
    stage.follows(&cy, rules, &["visitors"]).await?;
    assert_eq!(stage.stands(&cy).await?, "a guest, not let in");
    // Nor when the rule is gone.
    stage.follows(&cy, "", &["others"]).await?;
    assert_eq!(stage.stands(&cy).await?, "a guest, not let in");

    // The rule gives a guest more: nobody joins, only the role changes.
    stage.follows(&cy, rules, &["family"]).await?;
    assert_eq!(stage.stands(&cy).await?, "a member, makes");
    stage.follows(&cy, rules, &["visitors"]).await?;
    assert_eq!(stage.stands(&cy).await?, "a guest, makes");
    stage.follows(&cy, rules, &["others"]).await?;
    assert_eq!(stage.stands(&cy).await?, "makes");
    stage.test_db.close().await
}

/// Disconnecting takes the same away as leaving the group, and gives nothing.
#[tokio::test]
async fn it_stays_when_they_disconnect() -> Result<()> {
    for (rules, before, after) in [
        ("*=a:guest", "a guest, not let in", "not let in"),
        ("*=a:guest:follow", "a guest, not let in", "not let in"),
        ("*=a:member:follow", "a member, makes", "makes"),
        ("", "makes", "makes"),
    ] {
        let stage = Stage::new().await?;
        // They have a password as well, or they could not disconnect.
        let cy = stage.person(&stage.world.outsider).await?;
        stage.follows(&cy, rules, &["family"]).await?;
        assert_eq!(stage.stands(&cy).await?, before, "{rules}");
        let everyone = PasswordSignIn::Everyone;
        stage.db.disconnect_identity(&cy, ISSUER, everyone).await?;
        assert_eq!(stage.stands(&cy).await?, after, "{rules}");
        stage.test_db.close().await?;
    }
    Ok(())
}

/// A person makes more of somebody whom a rule let in as a guest, or puts them out by hand.
#[tokio::test]
async fn it_goes_by_what_a_person_gave_as_well() -> Result<()> {
    let stage = Stage::new().await?;
    let rules = "*=a:guest";
    let owner = scope(&stage.db, &stage.world.a.owner, stage.world.a.id).await?;
    let cy = stage.arrives("Cy", 1, rules, &["family"]).await?;
    stage.db.remove_member(&owner, cy.user_id()).await?;
    assert_eq!(stage.stands(&cy).await?, "not let in");
    stage.follows(&cy, rules, &["family"]).await?;
    let member = WorkspaceRole::Member;
    stage.db.change_role(&owner, cy.user_id(), member).await?;
    assert_eq!(stage.stands(&cy).await?, "a member, makes");

    // Where no admin of the server made the workspace, a role that somebody gives there says nothing. A rule does: an
    // admin of the server wrote it.
    let by_others = "UPDATE workspaces SET made_by_admin = FALSE WHERE slug = 'a'";
    stage.test_db.run(by_others, &[]).await?;
    let dee = stage.arrives("Dee", 2, rules, &["family"]).await?;
    stage.db.change_role(&owner, dee.user_id(), member).await?;
    assert_eq!(stage.stands(&dee).await?, "a member, not let in");
    let eve = stage
        .arrives("Eve", 3, "family=a:member", &["family"])
        .await?;
    assert_eq!(stage.stands(&eve).await?, "a member, makes");
    stage.test_db.close().await
}

/// An invite makes the account then, and says what it is. The provider only says who they are.
#[tokio::test]
async fn an_invite_through_the_provider_lets_in_as_what_it_is_for() -> Result<()> {
    let stage = Stage::new().await?;
    let token = InviteToken::try_from(stage.world.a.invite_token.clone())?;
    let invite = SecretHash::of(&token);
    for (n, role, expected) in [
        (1, InviteRole::Guest, "a guest, not let in"),
        (2, InviteRole::Member, "a member, makes"),
    ] {
        let again = "UPDATE invites SET role = $1, accepted_at = NULL, accepted_by = NULL";
        stage.test_db.run(again, &[role.as_str()]).await?;
        let (claims, token, own) = (Claims::of(&format!("Cy{n}"))?, secret(n), rules());
        let person = claims.person();
        let db = &stage.db;
        db.sso_accept_invite(&person, &own, &invite, new_session(&token))
            .await?;
        let person = by_secret(db, &token).await?.context("signed in")?;
        assert_eq!(stage.stands(&person).await?, expected);
        stage
            .test_db
            .run(
                "DELETE FROM memberships WHERE user_id = $1::uuid",
                &[&person.user_id().0.to_string()],
            )
            .await?;
        let (_, after) = expected.split_once(", ").context("no workspace")?;
        assert_eq!(stage.stands(&person).await?, after);
    }
    stage.test_db.close().await
}
