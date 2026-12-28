//! What goes when somebody disconnects their account: all that rules gave them.

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, Disconnect, GroupFill, LinkState, Loss, PasswordSignIn, ProviderGift, TokenScope,
    UserId, WorkspaceRole,
};
use zettel_db::sso::{GroupRules, KnownGroups};
use zettel_db::{Committed, Db, DbError};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER};

use crate::support::{connect_everybody, group_rules, run, scope, session, world};
use crate::tenancy::{announced, log, people_changed};

/// Everybody signs in with a password as well, so no sign-in at the provider would ever take anything away.
const EVERYONE: PasswordSignIn = PasswordSignIn::Everyone;

/// `actor` signs in, and is in these groups. `parents` fills the group Friends of workspace A.
async fn signs_in(db: &Db, user: UserId, rules: &str, groups: &[&str]) -> Result<()> {
    let groups: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
    let fill = GroupFill {
        group: "parents".to_owned(),
        workspace: "a".to_owned().try_into()?,
        fills: "Friends".to_owned().try_into()?,
    };
    let rules = GroupRules {
        issuer: ISSUER,
        workspaces: &group_rules(rules)?,
        groups: &[fill],
    };
    db.follow_groups(user, rules, KnownGroups::new(&groups))
        .await?;
    Ok(())
}

async fn places(test_db: &TestDb, user: UserId) -> Result<Vec<String>> {
    let sql = "SELECT concat_ws(' ', w.slug, m.role) FROM memberships m
                 JOIN workspaces w ON w.id = m.workspace_id WHERE m.user_id = $1::uuid
                UNION ALL
               SELECT 'in ' || g.name FROM group_members gm JOIN groups g ON g.id = gm.group_id
                WHERE gm.user_id = $1::uuid
                UNION ALL
               SELECT 'token' FROM api_tokens WHERE user_id = $1::uuid
                UNION ALL
               SELECT 'connected' FROM identities WHERE user_id = $1::uuid ORDER BY 1";
    let rows = test_db.texts(sql, &[&user.0.to_string()]).await?;
    Ok(rows.into_iter().flatten().collect())
}

/// What the page says before.
async fn told(db: &Db, actor: &Actor) -> Result<(Disconnect, Vec<ProviderGift>)> {
    let principal = session(db, actor).await?.context("signed in")?;
    match db.account_sign_in(&principal, ISSUER, EVERYONE).await?.1 {
        LinkState::Linked {
            disconnect, gifts, ..
        } => Ok((disconnect, gifts)),
        LinkState::NotLinked => anyhow::bail!("not connected"),
    }
}

fn gift(workspace: &str, loss: Loss) -> Result<ProviderGift> {
    let workspace = format!("Workspace {workspace}").try_into()?;
    Ok(ProviderGift { workspace, loss })
}

/// The code of the refusal, if it is refused.
async fn disconnect(db: &Db, actor: &Actor) -> Result<Option<ApiErrorCode>> {
    let principal = session(db, actor).await?.context("signed in")?;
    match db.disconnect_identity(&principal, ISSUER, EVERYONE).await {
        Ok(()) => Ok(None),
        Err(DbError::Refused(refusal)) => Ok(Some(refusal.code)),
        Err(error) => Err(error.into()),
    }
}

#[tokio::test]
async fn everything_that_rules_gave_goes_with_the_connection() -> Result<()> {
    let (test_db, world, db) = world().await?;
    connect_everybody(&test_db).await?;
    let cy = &world.outsider;
    // One that takes nothing back by itself as well.
    let rules = "family=a:member:follow *=b:guest";
    let groups = &["family", "parents"];
    signs_in(&db, cy.id, rules, groups).await?;
    world.a.api_token(&test_db, cy, TokenScope::Full).await?;
    let before = ["a member", "b guest", "connected", "in Friends", "token"];
    assert_eq!(places(&test_db, cy.id).await?, before);
    let gifts = vec![gift("a", Loss::Workspace)?, gift("b", Loss::Workspace)?];
    assert_eq!(told(&db, cy).await?, (Disconnect::Allowed, gifts));

    let mut signals = db.signals();
    assert_eq!(disconnect(&db, cy).await?, None);
    assert_eq!(places(&test_db, cy.id).await?, [""; 0]);
    let heard = announced(&mut signals);
    for workspace in [&world.a, &world.b] {
        let usual = people_changed(workspace.id, cy.id);
        let is_told = |told: &Committed| {
            let (Committed::Workspace { id, signals }, Committed::Workspace { signals: usual, .. }) =
                (told, &usual)
            else {
                return false;
            };
            *id == workspace.id && usual.iter().all(|signal| signals.contains(signal))
        };
        assert!(
            heard.iter().any(is_told),
            "what is open there closes: {heard:?}"
        );
    }
    assert!(session(&db, cy).await?.is_some(), "this session stays");
    let last = log(&test_db, world.a.id).await?.pop();
    assert_eq!(
        last.as_deref(),
        Some("member_disconnected family=a:member:follow")
    );
    let last = log(&test_db, world.b.id).await?.pop();
    assert_eq!(last.as_deref(), Some("member_disconnected *=b:guest"));

    // A sign-in that has begun before is over only now.
    signs_in(&db, cy.id, rules, groups).await?;
    assert_eq!(places(&test_db, cy.id).await?, [""; 0]);
    test_db.close().await
}

#[tokio::test]
async fn what_somebody_gave_by_hand_stays_without_the_connection() -> Result<()> {
    let (test_db, world, db) = world().await?;
    connect_everybody(&test_db).await?;
    let (admin, guest, member) = (&world.a.admin, &world.a.guest, &world.a.member);
    for actor in [admin, guest, member] {
        signs_in(&db, actor.id, "", &["parents"]).await?;
    }
    let names = vec!["Friends".to_owned().try_into()?];
    // The groups of a workspace are not for guests. The member was in it before.
    for (actor, gifts) in [
        (admin, vec![gift("a", Loss::Groups { names })?]),
        (guest, vec![gift("a", Loss::Groups { names: vec![] })?]),
        (member, vec![]),
    ] {
        assert_eq!(told(&db, actor).await?, (Disconnect::Allowed, gifts));
        assert_eq!(disconnect(&db, actor).await?, None);
    }
    assert_eq!(places(&test_db, admin.id).await?, ["a admin"]);
    assert_eq!(places(&test_db, guest.id).await?, ["a guest"]);
    assert_eq!(
        places(&test_db, member.id).await?,
        ["a member", "in Friends", "token"]
    );
    let last = log(&test_db, world.a.id).await?.pop();
    assert_eq!(
        last.as_deref(),
        Some("group_member_disconnected parents=a:Friends")
    );
    test_db.close().await
}

/// They were let in as an admin, and made themselves an owner when no other could sign in.
#[tokio::test]
async fn the_last_owner_has_to_find_another_one_first() -> Result<()> {
    let (test_db, world, db) = world().await?;
    connect_everybody(&test_db).await?;
    let cy = &world.outsider;
    signs_in(&db, cy.id, "admins=a:admin:follow *=b:guest", &["admins"]).await?;
    let disable = "UPDATE users SET disabled_at = now() WHERE id = $1";
    for owner in [&world.a.owner, &world.both] {
        run(test_db.pool(), disable, owner).await?;
    }
    let own = scope(&db, cy, world.a.id).await?;
    db.change_role(&own, cy.id, WorkspaceRole::Owner).await?;

    let gifts = vec![gift("a", Loss::LastOwner)?, gift("b", Loss::Workspace)?];
    assert_eq!(told(&db, cy).await?, (Disconnect::LastOwner, gifts));
    assert_eq!(disconnect(&db, cy).await?, Some(ApiErrorCode::LastOwner));
    let all = ["a owner", "b guest", "connected"];
    assert_eq!(places(&test_db, cy.id).await?, all, "nothing has changed");

    let own = scope(&db, cy, world.a.id).await?;
    let another = world.a.admin.id;
    db.change_role(&own, another, WorkspaceRole::Owner).await?;
    assert_eq!(told(&db, cy).await?.0, Disconnect::Allowed);
    assert_eq!(disconnect(&db, cy).await?, None);
    assert_eq!(places(&test_db, cy.id).await?, [""; 0]);
    test_db.close().await
}
