//! What groups at the provider give and take away at a sign-in. Which rule gives what is a table in
//! `crates/db/src/sso/rules/decide_tests.rs`; this is about what is stored, and what follows from it.

use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, InviteLifetime, InviteRole, InviteToken, NewInvite, TokenScope, UserId,
    WorkspaceRole, WorkspaceSlug,
};
use zettel_db::sso::KnownGroups;
use zettel_db::{Committed, Db, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, World};

use crate::support::{connect_everybody, group_rules, handle, joins, principal, run, scope, world};
use crate::tenancy::{announced, code, log, people_changed, until_waiting};

const DISABLE: &str = "UPDATE users SET disabled_at = now() WHERE id = $1";

/// The two workspaces, with everybody connected to the provider.
async fn connected_world() -> Result<(TestDb, World, Db)> {
    let (test_db, world, db) = world().await?;
    connect_everybody(&test_db).await?;
    Ok((test_db, world, db))
}

/// `actor` signs in, and the provider says that they are in `groups`.
async fn signs_in(db: &Db, who: UserId, rules: &str, groups: &[&str]) -> Result<Vec<String>> {
    let groups: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
    let rules = group_rules(rules)?;
    let unknown = db.follow_groups(who, joins(&rules), KnownGroups::new(&groups));
    let unknown = unknown.await?.workspaces.into_iter();
    Ok(unknown.map(WorkspaceSlug::into).collect())
}

fn an_invite() -> Result<NewInvite> {
    Ok(NewInvite {
        role: InviteRole::Admin,
        label: String::new().try_into()?,
        lifetime: InviteLifetime::Week,
    })
}

/// `role by hand`, or the role and what each rule gave, for each workspace.
async fn stands(test_db: &TestDb, who: UserId) -> Result<Vec<String>> {
    let sql = "SELECT concat_ws(' ', w.slug, m.role,
                      coalesce((SELECT string_agg(r.provider_group || ':' || r.role
                                         || CASE WHEN r.follows THEN ':follow' ELSE '' END, ' '
                                         ORDER BY r.provider_group)
                                  FROM membership_rules r
                                 WHERE r.workspace_id = m.workspace_id AND r.user_id = m.user_id),
                               'by hand'))
                 FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
                WHERE m.user_id = $1::uuid ORDER BY 1";
    let rows = test_db.texts(sql, &[&who.0.to_string()]).await?;
    Ok(rows.into_iter().flatten().collect())
}

#[tokio::test]
async fn somebody_joins_changes_group_leaves_and_comes_back() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let cy = world.outsider.id;
    let rules = "family=a:member:follow parents=a:admin:follow staff=b:guest nobody=nowhere:guest";
    let mut signals = db.signals();
    for (groups, expected, told) in [
        (
            &["family", "staff"][..],
            &["a member family:member:follow", "b guest staff:guest"][..],
            2,
        ),
        (
            &["family", "staff"],
            &["a member family:member:follow", "b guest staff:guest"],
            0,
        ),
        (
            &["parents"],
            &["a admin parents:admin:follow", "b guest staff:guest"],
            1,
        ),
        (
            &["family", "others"],
            &["a member family:member:follow", "b guest staff:guest"],
            1,
        ),
        (&["others"], &["b guest staff:guest"], 1),
        (&["others"], &["b guest staff:guest"], 0),
        (
            &["parents"],
            &["a admin parents:admin:follow", "b guest staff:guest"],
            1,
        ),
    ] {
        assert_eq!(signs_in(&db, cy, rules, groups).await?, ["nowhere"]);
        assert_eq!(stands(&test_db, cy).await?, expected, "{groups:?}");
        assert_eq!(announced(&mut signals).len(), told, "{groups:?}");
    }
    assert_eq!(
        log(&test_db, world.a.id).await?,
        [
            "member_joined_by_group member (family=a:member:follow)",
            "member_role_changed_by_group member → admin (parents=a:admin:follow)",
            "member_role_changed_by_group admin → member (family=a:member:follow)",
            "member_removed_by_group family=a:member:follow",
            "member_joined_by_group admin (parents=a:admin:follow)",
        ]
    );
    assert_eq!(
        log(&test_db, world.b.id).await?,
        ["member_joined_by_group guest (staff=b:guest)"]
    );
    test_db.close().await
}

/// The people of `World` were there before any rule was.
#[tokio::test]
async fn what_somebody_gave_by_hand_stays() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let rules = "family=a:guest:follow";
    let mut signals = db.signals();
    for actor in [&world.a.admin, &world.a.member, &world.a.guest] {
        let before = stands(&test_db, actor.id).await?;
        for groups in [&["family"][..], &["others"]] {
            signs_in(&db, actor.id, rules, groups).await?;
            assert_eq!(stands(&test_db, actor.id).await?, before, "{groups:?}");
        }
    }
    assert!(announced(&mut signals).is_empty());

    // An admin gives somebody whom the rule let in another role. From then on it is theirs to end.
    let cy = world.outsider.id;
    signs_in(&db, cy, rules, &["family"]).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let same = WorkspaceRole::Guest;
    db.change_role(&admin, cy, same).await?;
    assert_eq!(stands(&test_db, cy).await?, ["a guest family:guest:follow"]);
    db.change_role(&admin, cy, WorkspaceRole::Member).await?;
    for groups in [&["family"][..], &["others"]] {
        signs_in(&db, cy, rules, groups).await?;
        assert_eq!(stands(&test_db, cy).await?, ["a member by hand"]);
    }
    // Removed by hand, the rule lets them in again as long as they are in the group.
    db.remove_member(&admin, cy).await?;
    signs_in(&db, cy, rules, &["others"]).await?;
    assert_eq!(stands(&test_db, cy).await?, [""; 0]);
    signs_in(&db, cy, rules, &["family"]).await?;
    assert_eq!(stands(&test_db, cy).await?, ["a guest family:guest:follow"]);
    test_db.close().await
}

/// Otherwise an admin whom a rule let in could stay for good, by making themselves a member just before they
/// leave the group.
#[tokio::test]
async fn nobody_keeps_a_place_by_changing_their_own_role() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let (cy, rules) = (&world.outsider, "parents=a:admin:follow");
    signs_in(&db, cy.id, rules, &["parents"]).await?;
    let own = scope(&db, cy, world.a.id).await?;
    db.change_role(&own, cy.id, WorkspaceRole::Member).await?;
    assert_eq!(
        stands(&test_db, cy.id).await?,
        ["a member parents:admin:follow"]
    );
    signs_in(&db, cy.id, rules, &["others"]).await?;
    assert_eq!(stands(&test_db, cy.id).await?, [""; 0]);

    // Still in the group, the rule gives them its role again.
    signs_in(&db, cy.id, rules, &["parents"]).await?;
    let own = scope(&db, cy, world.a.id).await?;
    db.change_role(&own, cy.id, WorkspaceRole::Guest).await?;
    signs_in(&db, cy.id, rules, &["parents"]).await?;
    assert_eq!(
        stands(&test_db, cy.id).await?,
        ["a admin parents:admin:follow"]
    );
    test_db.close().await
}

/// A rule that does not follow its group lets somebody in, and after that it has nothing to say about them.
#[tokio::test]
async fn nobody_becomes_an_admin_again_by_a_rule_that_only_adds() -> Result<()> {
    // Each case for itself, so that all that are wrong are told.
    let mut wrong = Vec::new();
    for (when, then, groups) in [
        // In the group still, and gone from it.
        ("admins=a:admin", "admins=a:admin", &["admins"][..]),
        ("admins=a:admin", "admins=a:admin", &["others"]),
        // The rule is deleted, and another one is about the workspace.
        ("admins=a:admin", "staff=a:guest", &["others"]),
        ("admins=a:admin", "staff=a:guest", &["staff"]),
        ("admins=a:admin", "staff=a:guest:follow", &["staff"]),
        // It did follow its group, before it was deleted.
        ("admins=a:admin:follow", "staff=a:guest", &["others"]),
        (
            "admins=a:admin:follow",
            "staff=a:guest",
            &["staff", "admins"],
        ),
    ] {
        let (test_db, world, db) = connected_world().await?;
        let cy = &world.outsider;
        signs_in(&db, cy.id, when, &["admins"]).await?;
        let own = scope(&db, cy, world.a.id).await?;
        db.change_role(&own, cy.id, WorkspaceRole::Member).await?;
        signs_in(&db, cy.id, then, groups).await?;
        let now = scope(&db, cy, world.a.id).await?.shown_role();
        if now != WorkspaceRole::Member {
            wrong.push(format!("{now:?}: {when}, then {then} in {groups:?}"));
        }
        // Nor if somebody else has done it.
        let admin = scope(&db, &world.a.admin, world.a.id).await?;
        db.change_role(&admin, cy.id, WorkspaceRole::Guest).await?;
        signs_in(&db, cy.id, then, groups).await?;
        assert_eq!(stands(&test_db, cy.id).await?, ["a guest by hand"]);
        test_db.close().await?;
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    Ok(())
}

/// The other one would make a stranger an admin.
#[tokio::test]
async fn leaving_a_group_never_raises_a_role() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let cy = world.outsider.id;
    let rules = "family=a:member:follow admins=a:admin";
    for groups in [
        &["family"][..],
        &["family", "admins"],
        &["admins"],
        &["others"],
    ] {
        signs_in(&db, cy, rules, groups).await?;
        let stands = stands(&test_db, cy).await?;
        assert!(stands[0].starts_with("a member "), "{groups:?}: {stands:?}");
    }
    test_db.close().await
}

/// What the provider says when a scope or a mapping is missing there.
#[tokio::test]
async fn without_a_group_nobody_loses_anything() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let cy = world.outsider.id;
    let rules = "family=a:member:follow parents=a:admin:follow *=b:guest:follow";
    signs_in(&db, cy, rules, &["family", "parents"]).await?;
    let before = stands(&test_db, cy).await?;
    assert_eq!(before.len(), 2);
    let mut signals = db.signals();
    for none in [&[][..], &[""]] {
        signs_in(&db, cy, rules, none).await?;
        assert_eq!(stands(&test_db, cy).await?, before);
    }
    assert!(announced(&mut signals).is_empty());
    // Any other group is an answer.
    signs_in(&db, cy, rules, &["others"]).await?;
    assert_eq!(stands(&test_db, cy).await?, ["b guest *:guest:follow"]);
    test_db.close().await
}

/// No owner is left who can sign in, so an admin whom a rule let in makes themselves one.
#[tokio::test]
async fn the_last_owner_stays_whatever_their_groups_are() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let (cy, rules) = (&world.outsider, "parents=a:admin:follow");
    signs_in(&db, cy.id, rules, &["parents"]).await?;
    for owner in [&world.a.owner, &world.both] {
        run(test_db.pool(), DISABLE, owner).await?;
    }
    let own = scope(&db, cy, world.a.id).await?;
    db.change_role(&own, cy.id, WorkspaceRole::Owner).await?;
    for groups in [&["others"][..], &["parents"]] {
        signs_in(&db, cy.id, rules, groups).await?;
        let stands = stands(&test_db, cy.id).await?;
        assert_eq!(stands, ["a owner parents:admin:follow"], "{groups:?}");
    }
    test_db.close().await
}

/// Their account was connected when they signed in, and is not any more.
#[tokio::test]
async fn nobody_gets_anything_who_is_not_connected() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let cy = world.outsider.id;
    signs_in(&db, cy, "family=a:member", &["family"]).await?;
    assert_eq!(stands(&test_db, cy).await?, [""; 0]);
    test_db.close().await
}

/// Everything that ends when an admin removes somebody ends here too, because it is the same function.
#[tokio::test]
async fn whoever_loses_their_place_loses_what_came_with_it() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    PageWorld::create(&test_db, &world.a).await?;
    let (cy, rules) = (&world.outsider, "parents=a:admin:follow");
    signs_in(&db, cy.id, rules, &["parents"]).await?;
    world.a.api_token(&test_db, cy, TokenScope::Full).await?;
    let own = scope(&db, cy, world.a.id).await?;
    let secret = SecretHash::of(&InviteToken::from_bytes(&[7; 32]));
    db.create_invite(&own, &an_invite()?, &secret).await?;
    let what = [
        "INSERT INTO group_members SELECT workspace_id, id, $1 FROM groups WHERE name = 'Friends'
            AND workspace_id IN (SELECT id FROM workspaces WHERE slug = 'a')",
        "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
         SELECT workspace_id, id, $1, 40 FROM access_lists WHERE page_id IS NOT NULL
          ORDER BY id LIMIT 1",
    ];
    for sql in what {
        run(test_db.pool(), sql, cy).await?;
    }
    let left = "SELECT 'token' FROM api_tokens WHERE user_id = $1::uuid
                UNION ALL SELECT 'group' FROM group_members WHERE user_id = $1::uuid
                UNION ALL SELECT 'grant' FROM access_grants WHERE user_id = $1::uuid
                UNION ALL SELECT 'invite' FROM invites WHERE created_by = $1::uuid
                UNION ALL SELECT 'space' FROM spaces WHERE owner_id = $1::uuid";
    let id = cy.id.0.to_string();
    let before = test_db.texts(left, &[&id]).await?;
    assert!(before.len() >= 5, "{before:?}");

    let mut signals = db.signals();
    signs_in(&db, cy.id, rules, &["others"]).await?;
    assert_eq!(test_db.texts(left, &[&id]).await?, []);
    let told = announced(&mut signals);
    let [Committed::Workspace { signals, .. }] = &told[..] else {
        anyhow::bail!("{told:?}");
    };
    let Committed::Workspace { signals: usual, .. } = people_changed(world.a.id, cy.id) else {
        anyhow::bail!("not in a workspace");
    };
    for signal in usual {
        assert!(signals.contains(&signal), "{signals:?}");
    }
    // They are signed in still, and the workspace is not there for them.
    let session = principal(&db, cy).await?;
    let again = db.enter(&session, world.a.id).await;
    assert_eq!(code(again), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

#[tokio::test]
async fn an_admin_who_becomes_less_loses_their_invites() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let rules = "family=a:member:follow parents=a:admin:follow";
    let cy = &world.outsider;
    signs_in(&db, cy.id, rules, &["family", "parents"]).await?;
    let own = scope(&db, cy, world.a.id).await?;
    let secret = SecretHash::of(&InviteToken::from_bytes(&[7; 32]));
    db.create_invite(&own, &an_invite()?, &secret).await?;
    signs_in(&db, cy.id, rules, &["family"]).await?;
    let open = db.preview_invite(&secret, None).await;
    assert_eq!(code(open), Some(ApiErrorCode::LinkInvalid));
    test_db.close().await
}

#[tokio::test]
async fn whoever_loses_nothing_waits_for_nobody() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let rules = "family=a:member:follow *=b:guest";
    let cy = world.outsider.id;
    signs_in(&db, cy, rules, &["family"]).await?;
    let mut locked = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM workspaces FOR UPDATE")
        .execute(&mut *locked)
        .await?;
    for user in [cy, world.a.member.id] {
        let done = signs_in(&db, user, "family=a:member:follow", &["family"]);
        tokio::time::timeout(Duration::from_secs(2), done).await??;
    }
    locked.rollback().await?;
    test_db.close().await
}

/// Each handle is like a server of its own, so they meet only in Postgres.
#[tokio::test]
async fn two_sign_ins_at_once_do_one_thing_and_a_disabled_account_gets_nothing() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let (cy, rules) = (world.outsider.id, "family=a:member:follow");
    for groups in [&["family"][..], &["others"]] {
        let mut both = JoinSet::new();
        for _ in 0..2 {
            let db = handle(&test_db);
            both.spawn(async move { signs_in(&db, cy, rules, groups).await });
        }
        while let Some(done) = both.join_next().await {
            done??;
        }
    }
    assert_eq!(
        log(&test_db, world.a.id).await?,
        [
            "member_joined_by_group member (family=a:member:follow)",
            "member_removed_by_group family=a:member:follow",
        ]
    );
    let gone = &world.b.guest;
    run(test_db.pool(), DISABLE, gone).await?;
    signs_in(&db, gone.id, rules, &["family"]).await?;
    assert_eq!(stands(&test_db, gone.id).await?, ["b guest by hand"]);
    test_db.close().await
}

/// The rule has seen a membership of its own, and waits. Meanwhile an admin makes it one by hand.
#[tokio::test]
async fn an_admin_who_was_faster_is_heard() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let (cy, rules) = (world.outsider.id, "family=a:member:follow");
    signs_in(&db, cy, rules, &["family"]).await?;
    let mut admin = test_db.pool().begin().await?;
    for sql in [
        "SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE",
        "DELETE FROM membership_rules WHERE workspace_id = $1",
    ] {
        let done = sqlx::query(sql).bind(world.a.id.0);
        done.execute(&mut *admin).await?;
    }
    let deciding = async {
        until_waiting(&test_db, 1).await?;
        anyhow::Ok(admin.commit().await?)
    };
    let (left, decided) = tokio::join!(signs_in(&db, cy, rules, &["others"]), deciding);
    decided?;
    left?;
    assert_eq!(stands(&test_db, cy).await?, ["a member by hand"]);
    test_db.close().await
}

/// One workspace cannot be written to. The others are in line all the same, and whoever asked is told.
#[tokio::test]
async fn one_failure_does_not_save_the_other_places() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let (cy, rules) = (
        world.outsider.id,
        "family=a:member:follow family=b:member:follow",
    );
    signs_in(&db, cy, rules, &["family"]).await?;
    sqlx::raw_sql(
        "CREATE FUNCTION fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'no'; END $$;
         CREATE TRIGGER fail BEFORE DELETE ON memberships FOR EACH ROW
            WHEN (OLD.role = 'member') EXECUTE FUNCTION fail();",
    )
    .execute(test_db.pool())
    .await?;
    sqlx::query("UPDATE memberships SET role = 'guest' WHERE user_id = $1 AND workspace_id = $2")
        .bind(cy.0)
        .bind(world.b.id.0)
        .execute(test_db.pool())
        .await?;
    let done = signs_in(&db, cy, rules, &["others"]).await;
    let error = done.err().context("it says that all went well")?;
    assert!(format!("{error:?}").contains("no"), "{error:?}");
    assert_eq!(
        stands(&test_db, cy).await?,
        ["a member family:member:follow"]
    );
    test_db.close().await
}

#[tokio::test]
async fn a_deleted_workspace_takes_what_rules_gave_with_it() -> Result<()> {
    let (test_db, world, db) = connected_world().await?;
    let cy: &Actor = &world.outsider;
    signs_in(&db, cy.id, "family=a:member:follow", &["family"]).await?;
    delete_a(&db, &world).await?;
    assert_eq!(stands(&test_db, cy.id).await?, [""; 0]);
    let rows = "SELECT provider_group FROM membership_rules";
    assert_eq!(test_db.texts(rows, &[]).await?, []);
    test_db.close().await
}

async fn delete_a(db: &Db, world: &World) -> Result<()> {
    let owner = scope(db, &world.a.owner, world.a.id).await?;
    Ok(db
        .delete_workspace(&owner, &"a".to_owned().try_into()?)
        .await?)
}
