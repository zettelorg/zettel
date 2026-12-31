//! Somebody whose groups at the provider change between two sign-ins.

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{
    AccountSignIn, AfterGroup, ApiErrorCode, ChangeKey, Group, GroupEffect, GroupFill,
    GroupFilling, GroupList, GroupRule, InviteRole, LinkState, Loss, NewAccounts, RemovedFromGroup,
    WorkspaceRole,
};
use zettel_oidc_mock::{Misbehaviour, Persona};
use zettel_server::Config;

use super::join::{roles, workspaces};
use super::rig::{Browser, Rig, landed, sign_in};

const FAMILY: (&str, WorkspaceRole) = ("family", WorkspaceRole::Member);
const PARENT: (&str, WorkspaceRole) = ("family", WorkspaceRole::Admin);
const GUEST: (&str, WorkspaceRole) = ("wiki", WorkspaceRole::Guest);

/// `family=family:member:follow, parents=family:admin:follow, *=wiki:guest`.
fn rules(config: &mut Config) {
    let rule = |group: &str, slug: &str, role, effect| {
        Some(GroupRule {
            group: group.to_owned(),
            workspace: slug.to_owned().try_into().ok()?,
            role,
            effect,
        })
    };
    if let Some(sso) = &mut config.sso {
        let rules = [
            rule("family", "family", InviteRole::Member, GroupEffect::Follow),
            rule("parents", "family", InviteRole::Admin, GroupEffect::Follow),
            rule("*", "wiki", InviteRole::Guest, GroupEffect::Add),
        ];
        sso.workspaces = rules.into_iter().flatten().collect();
    }
}

async fn rig() -> Result<Rig> {
    let rig = Rig::with(rules).await?;
    workspaces(&rig).await?;
    rig.connect(&rig.ana, &rig.who).await?;
    Ok(rig)
}

/// Ana signs in at a new browser, and is in `groups` now.
async fn signs_in(rig: &mut Rig, groups: &[&str]) -> Result<Browser> {
    rig.who.groups = groups.iter().map(|&group| group.to_owned()).collect();
    let mut browser = Browser::default();
    let answer = rig.go(&mut browser, sign_in("/"), &rig.who).await?;
    assert_eq!(landed(&answer)?, "/");
    Ok(browser)
}

async fn is_in(
    rig: &Rig,
    browser: &mut Browser,
    expected: &[(&str, WorkspaceRole)],
    when: &str,
) -> Result<()> {
    let me = rig.me(browser).await?.context("not signed in")?;
    assert_eq!(roles(&me), expected, "{when}");
    Ok(())
}

#[tokio::test]
async fn somebody_joins_changes_group_leaves_and_comes_back() -> Result<()> {
    let mut rig = rig().await?;
    // Open all the time: her session here goes on, and has what she has.
    let mut elsewhere = signs_in(&mut rig, &["family"]).await?;
    for (groups, expected) in [
        (&["family"][..], &[FAMILY, GUEST][..]),
        (&["family", "parents"], &[PARENT, GUEST]),
        (&["family", "others"], &[FAMILY, GUEST]),
        (&["others"], &[GUEST]),
        // They look like hers.
        (&["Family", " family", "family2", "famil"], &[GUEST]),
        (&["parents"], &[PARENT, GUEST]),
    ] {
        let mut here = signs_in(&mut rig, groups).await?;
        for browser in [&mut here, &mut elsewhere] {
            is_in(&rig, browser, expected, &format!("{groups:?}")).await?;
        }
    }
    rig.db.close().await
}

/// The ways of a provider to say nothing about groups. Each of them can be a mistake in its settings that
/// is made for everybody at once.
#[tokio::test]
async fn a_provider_that_names_no_group_takes_nothing_away() -> Result<()> {
    let mut rig = rig().await?;
    signs_in(&mut rig, &["parents"]).await?;
    let says = |value: Value| vec![Misbehaviour::Claim("groups", value)];
    let silent = vec![
        Misbehaviour::NoClaim("groups"),
        Misbehaviour::Userinfo("groups", Value::Null),
    ];
    for misbehaviour in [
        silent,
        says(json!([])),
        says(json!([""])),
        says(json!("others")),
        says(json!({ "others": true })),
        says(json!(["others", 7])),
        vec![
            Misbehaviour::Claim("groups", Value::Null),
            Misbehaviour::Userinfo("groups", Value::Null),
        ],
    ] {
        let when = format!("{misbehaviour:?}");
        for how in misbehaviour {
            rig.provider.misbehave(how);
        }
        let mut browser = signs_in(&mut rig, &["others"]).await?;
        is_in(&rig, &mut browser, &[PARENT, GUEST], &when).await?;
        rig.provider.behave();
    }
    let mut browser = signs_in(&mut rig, &["others"]).await?;
    is_in(&rig, &mut browser, &[GUEST], "another group").await?;
    rig.db.close().await
}

/// Otherwise a moment of trouble with the database would leave them what their groups no longer give, until
/// they sign in again.
#[tokio::test]
async fn whoever_could_not_lose_their_place_is_not_let_in() -> Result<()> {
    let mut rig = rig().await?;
    signs_in(&mut rig, &["family"]).await?;
    let sessions = "SELECT id::text FROM sessions";
    let before = rig.count(sessions).await?;
    for sql in [
        "CREATE FUNCTION fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'no'; END $$",
        "CREATE TRIGGER fail BEFORE DELETE ON memberships FOR EACH ROW EXECUTE FUNCTION fail()",
    ] {
        rig.db.run(sql, &[]).await?;
    }
    rig.who.groups = vec!["others".to_owned()];
    let mut browser = Browser::default();
    let answer = rig.go(&mut browser, sign_in("/"), &rig.who).await?;
    assert_eq!(landed(&answer)?, "/login?sso=server_trouble");
    assert!(rig.me(&mut browser).await?.is_none());
    assert_eq!(
        rig.count(sessions).await?,
        before,
        "no session is left over"
    );

    rig.db.run("DROP TRIGGER fail ON memberships", &[]).await?;
    let mut browser = signs_in(&mut rig, &["others"]).await?;
    is_in(&rig, &mut browser, &[GUEST], "afterwards").await?;
    rig.db.close().await
}

/// A user name is what a new account is called if there is nothing better, and never a new name for an old one.
#[tokio::test]
async fn a_name_follows_the_provider_and_not_its_user_name() -> Result<()> {
    let anyone = |config: &mut Config| {
        if let Some(sso) = &mut config.sso {
            sso.new_accounts = NewAccounts::Anyone;
        }
    };
    let mut rig = Rig::with(anyone).await?;
    rig.who = Persona::new("cy");
    for (name, expected) in [
        ("", "cy"),
        ("Cy Smith", "Cy Smith"),
        ("", "Cy Smith"),
        ("  Cy Jones ", "Cy Jones"),
    ] {
        name.clone_into(&mut rig.who.name);
        let mut browser = signs_in(&mut rig, &[]).await?;
        let me = rig.me(&mut browser).await?.context("signed in")?;
        assert_eq!(
            me.display_name.as_str(),
            expected,
            "the provider says {name:?}"
        );
    }
    rig.db.close().await
}

#[tokio::test]
async fn a_group_that_is_filled_says_so_to_whoever_would_change_it() -> Result<()> {
    let with_group = |config: &mut Config| {
        rules(config);
        let fill = (|| {
            Some(GroupFill {
                group: "parents".to_owned(),
                workspace: "family".to_owned().try_into().ok()?,
                fills: "Grown-ups".to_owned().try_into().ok()?,
            })
        })();
        if let Some(sso) = &mut config.sso {
            sso.groups = fill.into_iter().collect();
        }
    };
    let mut rig = Rig::with(with_group).await?;
    workspaces(&rig).await?;
    rig.connect(&rig.ana, &rig.who).await?;

    let mut root = Browser::of(&rig.root);
    let workspace = rig.me(&mut root).await?.context("signed in")?.workspaces[0].id;
    let groups = format!("/api/workspaces/{}/groups", workspace.0);
    let made = root
        .post(&rig.app, &groups, json!({ "name": "Grown-ups" }))
        .await?;
    let made: Group = made.json()?;
    signs_in(&mut rig, &["parents"]).await?;
    let listed = root
        .get(&rig.app, &groups)
        .await?
        .json::<GroupList>()?
        .items;
    let nobody_by_hand = GroupFilling::Provider {
        by_hand_ids: vec![],
    };
    assert_eq!(
        (&listed[0].member_ids[..], &listed[0].filling),
        (&[rig.ana.id][..], &nobody_by_hand)
    );

    let place = format!("{groups}/{}/members/{}", made.id.0, rig.ana.id.0);
    let refused = root
        .delete(&rig.app, &format!("{groups}/{}", made.id.0))
        .await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
    let body = refused.error()?;
    assert!(
        body.message
            .contains("the sign-in provider fills this group"),
        "{body:?}"
    );
    // An admin takes her out at once, and is told that this need not be the end of it.
    let out: RemovedFromGroup = root.delete(&rig.app, &place).await?.json()?;
    assert_eq!(out.afterwards, AfterGroup::MayComeBack);
    let listed = root
        .get(&rig.app, &groups)
        .await?
        .json::<GroupList>()?
        .items;
    assert_eq!(listed[0].member_ids, []);
    signs_in(&mut rig, &["parents"]).await?;
    let listed = root
        .get(&rig.app, &groups)
        .await?
        .json::<GroupList>()?
        .items;
    assert_eq!(listed[0].member_ids, [rig.ana.id]);
    signs_in(&mut rig, &["family"]).await?;
    let listed = root
        .get(&rig.app, &groups)
        .await?
        .json::<GroupList>()?
        .items;
    assert_eq!(listed[0].member_ids, []);
    rig.db.close().await
}

/// The pages of the workspace are gone for them, as for somebody whom an admin has removed.
#[tokio::test]
async fn whoever_has_left_the_group_finds_no_workspace() -> Result<()> {
    let mut rig = rig().await?;
    let mut browser = signs_in(&mut rig, &["family"]).await?;
    let me = rig.me(&mut browser).await?.context("signed in")?;
    let tree = format!("/api/workspaces/{}/tree", me.workspaces[0].id.0);
    assert!(browser.get(&rig.app, &tree).await?.status.is_success());
    signs_in(&mut rig, &["others"]).await?;
    let answer = browser.get(&rig.app, &tree).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    // The session is as good as before.
    let session = rig.app.call(Method::GET, "/api/session").cookie(&rig.ana);
    assert!(session.send().await?.status.is_success());
    rig.db.close().await
}

/// Everybody may sign in with a password here, and Ana has one. Nobody would ever look at her groups again.
#[tokio::test]
async fn whoever_disconnects_keeps_nothing_that_a_rule_gave() -> Result<()> {
    let mut rig = rig().await?;
    signs_in(&mut rig, &["parents"]).await?;
    let mut ana = Browser::of(&rig.ana);
    is_in(&rig, &mut ana, &[PARENT, GUEST], "before").await?;
    let shown: AccountSignIn = ana.get(&rig.app, "/api/me/sign-in").await?.json()?;
    let LinkState::Linked { gifts, .. } = &shown.providers[0].link else {
        anyhow::bail!("not connected");
    };
    let told: Vec<_> = gifts
        .iter()
        .map(|gift| (gift.workspace.as_str(), &gift.loss))
        .collect();
    assert_eq!(
        told,
        [("Family", &Loss::Workspace), ("Wiki", &Loss::Workspace)]
    );

    ana.key = Some(ChangeKey::generate());
    let path = "/api/me/sign-in/oidc";
    assert_eq!(ana.delete(&rig.app, path).await?.status.as_u16(), 204);
    is_in(&rig, &mut ana, &[], "disconnected").await?;

    // Connected again, she has it all again, and the old request does not take it a second time.
    rig.connect(&rig.ana, &rig.who).await?;
    signs_in(&mut rig, &["parents"]).await?;
    let late = ana.delete(&rig.app, path).await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    is_in(&rig, &mut ana, &[PARENT, GUEST], "connected again").await?;
    rig.db.close().await
}
