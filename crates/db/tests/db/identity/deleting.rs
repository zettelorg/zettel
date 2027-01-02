//! Deleting an account: nothing says any more who it was, and nobody else loses anything.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, Grantee, ParentRef, TakeoverReason, UserId, WorkspaceAfter,
};
use zettel_db::{AccountSignal, Committed, Db, InstanceAdmin, SessionPrincipal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture, ISSUER, PageWorld, PublicWorld, Tree, World};

use crate::support::{handle, refused_as, scope, session, world};
use crate::tenancy::{furnish, log};

async fn caller(db: &Db, actor: &Actor) -> Result<SessionPrincipal> {
    session(db, actor).await?.context("not signed in")
}

async fn root(db: &Db, world: &World) -> Result<InstanceAdmin> {
    let root = caller(db, &world.instance_admin).await?;
    root.instance_admin().context("not an admin")
}

/// Deletes the account of somebody, and lets them leave everywhere.
async fn delete(db: &Db, world: &World, whom: &Actor) -> Result<()> {
    db.delete_user(&root(db, world).await?, whom.id).await?;
    db.clean_up_dropped().await;
    Ok(())
}

/// The first column of `sql`, which takes one value.
async fn found(test_db: &TestDb, sql: &'static str, value: &str) -> Result<Vec<String>> {
    let rows = test_db.texts(sql, &[value]).await?;
    Ok(rows.into_iter().flatten().collect())
}

/// The pages of a workspace with this state, by title.
async fn titles(test_db: &TestDb, workspace: &Fixture, is_trashed: bool) -> Result<Vec<String>> {
    let id = workspace.id.0.to_string();
    let sql = if is_trashed {
        "SELECT title FROM pages WHERE workspace_id = $1::uuid AND trashed_at IS NOT NULL ORDER BY title"
    } else {
        "SELECT title FROM pages WHERE workspace_id = $1::uuid AND trashed_at IS NULL ORDER BY title"
    };
    found(test_db, sql, &id).await
}

const A_MONTH_LATER: [&str; 3] = [
    "UPDATE users SET deleted_at = deleted_at - interval '30 days' WHERE deleted_at IS NOT NULL",
    "UPDATE spaces SET goes_at = goes_at - interval '30 days' WHERE goes_at IS NOT NULL",
    "UPDATE workspaces SET goes_at = goes_at - interval '30 days' WHERE goes_at IS NOT NULL",
];

async fn a_month_later(test_db: &TestDb, db: &Db) -> Result<()> {
    for sql in A_MONTH_LATER {
        test_db.run(sql, &[]).await?;
    }
    db.clean_up().await;
    Ok(())
}

/// Looks at every table, so that one that is new is looked at too.
#[tokio::test]
async fn no_row_anywhere_says_who_it_was() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let member = &world.a.member;
    let pages = furnish(&test_db, &world.a).await?;
    PublicWorld::create(&test_db, &world.a, &pages).await?;
    member.connect(test_db.pool(), ISSUER, None).await?;
    member.is_connecting(test_db.pool(), ISSUER).await?;
    let invited = "INSERT INTO invites (workspace_id, id, token_sha256, role, label, expires_at, accepted_at, accepted_by)
        VALUES ($1::uuid, gen_random_uuid(), sha256('m'), 'member', 'member-a', now(), now(), $2::uuid)";
    let ids = [world.a.id.0.to_string(), member.id.0.to_string()];
    test_db.run(invited, &[&ids[0], &ids[1]]).await?;
    let wrote = "SELECT count(*)::text FROM comments WHERE author_id = $1::uuid";
    let before = found(&test_db, wrote, &member.id.0.to_string()).await?;
    let mut signals = db.signals();

    db.delete_own_account(&caller(&db, member).await?).await?;
    let first = (*signals.try_recv()?).clone();
    let Committed::Account(first) = first else {
        anyhow::bail!("not about an account: {first:?}");
    };
    assert!(first.contains(&AccountSignal::UserDisabled(member.id)));
    // Every way in has ended before anything else happens.
    assert!(session(&db, member).await?.is_none());
    for table in [
        "SELECT issuer FROM identities WHERE user_id = $1::uuid",
        "SELECT issuer FROM sso_attempts WHERE user_id = $1::uuid",
        "SELECT issuer FROM sso_pending_links WHERE user_id = $1::uuid",
        "SELECT issuer FROM sso_disconnected WHERE user_id = $1::uuid",
        "SELECT page_id::text FROM public_links WHERE kept_by = $1::uuid",
    ] {
        let left = found(&test_db, table, &member.id.0.to_string()).await?;
        assert!(left.is_empty(), "{table}: {left:?}");
    }
    db.clean_up_dropped().await;
    let of = "SELECT workspace_id::text FROM memberships WHERE user_id = $1::uuid";
    assert!(
        found(&test_db, of, &member.id.0.to_string())
            .await?
            .is_empty()
    );

    let everything = "SELECT c.relname || ': ' || row
           FROM pg_class c CROSS JOIN LATERAL (SELECT unnest(xpath('//r/text()', query_to_xml(
                  format('SELECT to_jsonb(t) AS r FROM %I t', c.relname), true, false, ''))::text[]) AS row) AS of_table
          WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r' AND row LIKE '%' || $1 || '%'";
    // It finds a row at all.
    assert!(!found(&test_db, everything, "admin-a").await?.is_empty());
    let left = found(&test_db, everything, "member-a").await?;
    assert!(left.is_empty(), "{left:#?}");

    // What they said is there, and is by somebody who can be shown.
    assert_eq!(
        found(&test_db, wrote, &member.id.0.to_string()).await?,
        before
    );
    let name = "SELECT display_name FROM users WHERE id = $1::uuid";
    let name = found(&test_db, name, &member.id.0.to_string()).await?;
    assert_eq!(name, ["Deleted person"]);
    test_db.close().await
}

/// What stands in the way, and what is said of each workspace before.
#[tokio::test]
async fn whoever_is_needed_cannot_go() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = &world.a.owner;
    let me = caller(&db, owner).await?;
    let fate = async |user: UserId| -> Result<Vec<(String, WorkspaceAfter)>> {
        let all = db.deletion_of(&root(&db, &world).await?, user).await?;
        let all = all.workspaces.into_iter();
        Ok(all
            .map(|it| (it.slug.as_str().to_owned(), it.after))
            .collect())
    };
    let own = db.own_deletion(&me).await?.workspaces;
    assert_eq!(own.len(), 1);
    assert_eq!(
        own[0].after,
        WorkspaceAfter::Stays,
        "`both` owns it as well"
    );
    assert_eq!(
        fate(owner.id).await?,
        [],
        "an admin is told of the others only"
    );

    let other = world.both.id.0.to_string();
    let lower = "UPDATE memberships SET role = 'member' WHERE user_id = $1::uuid";
    test_db.run(lower, &[&other]).await?;
    assert_eq!(
        fate(owner.id).await?,
        [("a".to_owned(), WorkspaceAfter::NeedsOwner)]
    );
    let refused = db.delete_own_account(&me).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::LastOwner));
    let refused = db.delete_user(&root(&db, &world).await?, owner.id).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::LastOwner));

    // The last admin, themselves and by nobody else.
    let admin = caller(&db, &world.instance_admin).await?;
    let refused = db.delete_own_account(&admin).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::LastAdmin));
    let root = root(&db, &world).await?;
    let refused = db.delete_user(&root, world.instance_admin.id).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    let refused = db.delete_user(&root, UserId::generate()).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));

    // Somebody left their browser open.
    let old =
        "UPDATE sessions SET created_at = now() - interval '16 minutes' WHERE user_id = $1::uuid";
    test_db.run(old, &[&world.a.guest.id.0.to_string()]).await?;
    let refused = db
        .delete_own_account(&caller(&db, &world.a.guest).await?)
        .await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Reauthenticate));
    let gone = "SELECT display_name FROM users WHERE deleted_at IS NOT NULL AND $1 = ''";
    assert!(found(&test_db, gone, "").await?.is_empty());
    test_db.close().await
}

/// An admin of the server deletes an account, also one that is disabled. It is in no list any more, nobody makes anything of
/// it, and the address can have a new one.
#[tokio::test]
async fn a_deleted_account_is_no_account_any_more() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = root(&db, &world).await?;
    let gone = &world.outsider;
    db.delete_user(&root, gone.id).await?;
    let users = db.users(&root).await?;
    assert!(users.iter().all(|user| user.id != gone.id));
    let enable = db.change_user(
        &root,
        gone.id,
        zettel_api::UserChange::Enable,
        zettel_api::PasswordSignIn::Everyone,
    );
    assert_eq!(refused_as(enable.await), Some(ApiErrorCode::NotFound));
    let token = zettel_db::SecretHash::of(&zettel_api::ResetToken::from_bytes(&[7; 32]));
    let by = zettel_db::ResetIssuer::Admin(&root, gone.id);
    assert_eq!(
        refused_as(db.create_reset(by, &token).await),
        Some(ApiErrorCode::NotFound)
    );
    let again = db.delete_user(&root, gone.id).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
    Actor::create(test_db.pool(), "Outsider", zettel_api::InstanceRole::User).await?;
    let line = "SELECT action FROM instance_audit_log WHERE subject_id = $1::uuid ORDER BY id DESC LIMIT 1";
    let line = found(&test_db, line, &gone.id.0.to_string()).await?;
    assert_eq!(line, ["user_deleted"]);
    test_db.close().await
}

/// ```text
/// private
///   diary       nobody else's
///     draft     nobody else's
///   garden      nobody else's, and it has a shared page
///     seeds     the admin may edit it
///       beds    with it
///     tools     nobody else's
/// ```
async fn shared_from_a_private_space(test_db: &TestDb, world: &World) -> Result<PageWorld> {
    let pages = PageWorld::create(test_db, &world.a).await?;
    let tree = Tree::new(test_db, &world.a).by(&world.a.member);
    let below = |page_id| ParentRef::Page { page_id };
    tree.page(below(pages.diary), "Draft").await?;
    let garden = tree.page(pages.private.top(), "Garden").await?;
    let seeds = tree.page(below(garden), "Seeds").await?;
    let list = tree.extend(seeds).await?;
    let admin = Grantee::User {
        user_id: world.a.admin.id,
    };
    tree.grant(list, admin, AccessLevel::Edit).await?;
    tree.page(below(seeds), "Beds").await?;
    tree.page(below(garden), "Tools").await?;
    Ok(pages)
}

#[tokio::test]
async fn private_pages_go_after_a_month_and_shared_ones_stay() -> Result<()> {
    let (test_db, world, db) = world().await?;
    shared_from_a_private_space(&test_db, &world).await?;
    let shared = titles(&test_db, &world.a, false).await?;
    delete(&db, &world, &world.a.member).await?;

    let of_others = [
        "Budget",
        "Left behind",
        "Minutes",
        "Notes for Gus",
        "Plan",
        "Salaries",
    ];
    let mut stay: Vec<_> = of_others
        .into_iter()
        .chain(["Garden", "Seeds", "Beds"])
        .collect();
    stay.sort_unstable();
    assert!(shared.len() > stay.len());
    assert_eq!(titles(&test_db, &world.a, false).await?, stay);
    let in_the_trash = ["Diary", "Draft", "Old budget", "Old plan", "Tools"];
    assert_eq!(titles(&test_db, &world.a, true).await?, in_the_trash);
    assert_eq!(
        log(&test_db, world.a.id).await?.last().map(String::as_str),
        Some("member_deleted")
    );

    // Nothing goes before its time, and what was in the trash of a team space stays there.
    db.clean_up().await;
    assert_eq!(titles(&test_db, &world.a, true).await?, in_the_trash);
    a_month_later(&test_db, &db).await?;
    assert_eq!(
        titles(&test_db, &world.a, true).await?,
        ["Old budget", "Old plan"]
    );
    assert_eq!(titles(&test_db, &world.a, false).await?, stay);
    let due = "SELECT id::text FROM spaces WHERE goes_at IS NOT NULL AND $1 = ''";
    assert!(found(&test_db, due, "").await?.is_empty());
    test_db.close().await
}

#[tokio::test]
async fn a_private_space_with_nothing_left_in_it_goes_as_well() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    delete(&db, &world, &world.a.member).await?;
    let space = pages.private.id.0.to_string();
    let is_there = "SELECT id::text FROM spaces WHERE id = $1::uuid";
    assert_eq!(found(&test_db, is_there, &space).await?.len(), 1);
    a_month_later(&test_db, &db).await?;
    assert!(found(&test_db, is_there, &space).await?.is_empty());
    test_db.close().await
}

/// An admin of the workspace has a month to take the space over, and then nothing of it goes.
#[tokio::test]
async fn an_admin_can_keep_what_is_in_the_private_space() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    delete(&db, &world, &world.a.member).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let why = TakeoverReason::try_from("The recipes are in it".to_owned())?;
    db.take_over(&admin, pages.private.list, &why).await?;
    a_month_later(&test_db, &db).await?;
    assert!(
        titles(&test_db, &world.a, true)
            .await?
            .contains(&"Diary".to_owned())
    );
    test_db.close().await
}

/// A workspace where they were alone is there for a month, for nobody. If somebody has come in by then, it stays.
#[tokio::test]
async fn a_workspace_with_nobody_else_goes_after_a_month() -> Result<()> {
    for somebody_came in [false, true] {
        let (test_db, world, db) = world().await?;
        PageWorld::create(&test_db, &world.a).await?;
        let owner = &world.a.owner;
        let alone = "DELETE FROM memberships WHERE workspace_id = $1::uuid AND user_id <> $2::uuid";
        let (a, me) = (world.a.id.0.to_string(), owner.id.0.to_string());
        test_db.run(alone, &[&a, &me]).await?;
        let root = root(&db, &world).await?;
        let fate = db.deletion_of(&root, owner.id).await?.workspaces;
        assert_eq!(fate[0].after, WorkspaceAfter::Goes);
        delete(&db, &world, owner).await?;
        let is_there = "SELECT slug FROM workspaces WHERE id = $1::uuid AND deleted_at IS NULL";
        db.clean_up().await;
        assert_eq!(found(&test_db, is_there, &a).await?, ["a"]);
        if somebody_came {
            let join = "INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1::uuid, $2::uuid, 'member')";
            let guest = world.outsider.id.0.to_string();
            test_db.run(join, &[&a, &guest]).await?;
        }
        a_month_later(&test_db, &db).await?;
        let left = found(&test_db, is_there, &a).await?;
        assert_eq!(left.len(), usize::from(somebody_came));
        let logged =
            "SELECT detail FROM instance_audit_log WHERE action = 'workspace_deleted' AND $1 = ''";
        assert_eq!(
            found(&test_db, logged, "").await?.len(),
            usize::from(!somebody_came)
        );
        test_db.close().await?;
    }
    Ok(())
}

/// Two owners go at the same moment, or one leaves while the other goes: whoever is left as the only one stays in the
/// workspace, without a name, until there is an owner.
#[tokio::test]
async fn the_only_owner_leaves_once_there_is_another() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let (owner, both) = (&world.a.owner, &world.both);
    // Nobody else can have got past the question, so the account is emptied by hand.
    db.delete_user(&root(&db, &world).await?, owner.id).await?;
    let lower = "UPDATE memberships SET role = 'member' WHERE user_id = $1::uuid AND workspace_id = $2::uuid";
    let (other, a) = (both.id.0.to_string(), world.a.id.0.to_string());
    test_db.run(lower, &[&other, &a]).await?;
    db.clean_up_dropped().await;
    let still = "SELECT role FROM memberships WHERE user_id = $1::uuid";
    let owner = owner.id.0.to_string();
    assert_eq!(found(&test_db, still, &owner).await?, ["owner"]);
    let raise = "UPDATE memberships SET role = 'owner' WHERE user_id = $1::uuid";
    test_db.run(raise, &[&other]).await?;
    // By another server, which goes on.
    handle(&test_db).clean_up().await;
    assert!(found(&test_db, still, &owner).await?.is_empty());
    test_db.close().await
}

/// Leaves `owner` as the only one in this workspace.
async fn alone(test_db: &TestDb, workspace: &Fixture) -> Result<()> {
    let sql = "DELETE FROM memberships WHERE workspace_id = $1::uuid AND user_id <> $2::uuid";
    let (id, owner) = (workspace.id.0.to_string(), workspace.owner.id.0.to_string());
    test_db.run(sql, &[&id, &owner]).await?;
    Ok(())
}

const LEFT: &str = "SELECT slug FROM workspaces WHERE deleted_at IS NULL AND $1 = '' ORDER BY 1";

/// Somebody is let in four weeks after the workspace was left, and deletes their account as well.
#[tokio::test]
async fn whoever_goes_last_has_their_own_month() -> Result<()> {
    let (test_db, world, db) = world().await?;
    alone(&test_db, &world.a).await?;
    delete(&db, &world, &world.a.owner).await?;
    for sql in [
        "UPDATE workspaces SET goes_at = goes_at - interval '28 days' WHERE goes_at IS NOT NULL",
        "UPDATE users SET deleted_at = deleted_at - interval '28 days' WHERE deleted_at IS NOT NULL",
    ] {
        test_db.run(sql, &[]).await?;
    }
    let join = "INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1::uuid, $2::uuid, 'member')";
    let (a, late) = (world.a.id.0.to_string(), world.outsider.id.0.to_string());
    test_db.run(join, &[&a, &late]).await?;
    delete(&db, &world, &world.outsider).await?;
    let due =
        "SELECT (goes_at > now() + interval '29 days')::text FROM workspaces WHERE id = $1::uuid";
    assert_eq!(found(&test_db, due, &a).await?, ["true"]);
    // It is set once, and not again each time that somebody looks.
    let date = "SELECT goes_at::text FROM workspaces WHERE id = $1::uuid";
    let before = found(&test_db, date, &a).await?;
    db.clean_up().await;
    assert_eq!(found(&test_db, date, &a).await?, before);
    test_db.close().await
}

/// The one that is due first cannot be ended.
#[tokio::test]
async fn a_workspace_that_cannot_be_ended_does_not_hold_up_the_next() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for workspace in [&world.a, &world.b] {
        alone(&test_db, workspace).await?;
        delete(&db, &world, &workspace.owner).await?;
    }
    let stuck =
        "ALTER TABLE workspaces ADD CONSTRAINT stuck CHECK (slug <> 'a' OR deleted_at IS NULL)";
    test_db.run(stuck, &[]).await?;
    a_month_later(&test_db, &db).await?;
    assert_eq!(found(&test_db, LEFT, "").await?, ["a"]);
    test_db.close().await
}

/// Somebody was let in and deletes their account when the workspace is due already, and the server stops before it has
/// looked at that. The hourly clean-up of the next one ends workspaces first.
#[tokio::test]
async fn a_workspace_that_is_due_waits_for_whoever_has_just_gone() -> Result<()> {
    let (test_db, world, db) = world().await?;
    alone(&test_db, &world.a).await?;
    delete(&db, &world, &world.a.owner).await?;
    for sql in A_MONTH_LATER {
        test_db.run(sql, &[]).await?;
    }
    let join = "INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1::uuid, $2::uuid, 'member')";
    let (a, late) = (world.a.id.0.to_string(), world.outsider.id.0.to_string());
    test_db.run(join, &[&a, &late]).await?;
    db.delete_user(&root(&db, &world).await?, world.outsider.id)
        .await?;
    handle(&test_db).clean_up().await;
    assert_eq!(found(&test_db, LEFT, "").await?, ["a", "b"]);
    let due =
        "SELECT (goes_at > now() + interval '29 days')::text FROM workspaces WHERE id = $1::uuid";
    assert_eq!(found(&test_db, due, &a).await?, ["true"]);
    a_month_later(&test_db, &db).await?;
    assert_eq!(found(&test_db, LEFT, "").await?, ["b"]);
    test_db.close().await
}
