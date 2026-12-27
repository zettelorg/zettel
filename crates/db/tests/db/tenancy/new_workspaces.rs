//! Who makes workspaces, and how many.

use anyhow::{Context as _, Result};
use futures_util::future::join_all;
use zettel_api::{
    ApiErrorCode, InstanceRole, InviteRole, NewWorkspace, NewWorkspaces, WorkspaceName,
    WorkspaceRole, WorkspaceSlug, WorkspaceSummary,
};
use zettel_db::{
    ClientInfo, Committed, Constraint, Db, DbError, Invitee, NewWorkspaceRules, Readers,
    WorkspaceMakers, WorkspaceSignal,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use super::invite_accept::Newcomer;
use super::invites::{invite, link};
use super::{DISABLE, code, until_waiting};
use crate::support::{handle, refused_as, run, scope, session, world};

const LIMIT: Option<ApiErrorCode> = Some(ApiErrorCode::WorkspaceLimit);
const GUEST: Option<ApiErrorCode> = Some(ApiErrorCode::WorkspacesNotForGuests);
const NOT_FOR_GUESTS: NewWorkspaces = NewWorkspaces::NotForGuests;
const ALL_THREE: NewWorkspaces = NewWorkspaces::LimitReached { limit: 3 };

fn slug(slug: &str) -> Result<WorkspaceSlug> {
    Ok(WorkspaceSlug::try_from(slug.to_owned())?)
}

fn named(address: &str) -> Result<NewWorkspace> {
    Ok(NewWorkspace {
        name: WorkspaceName::try_from(format!("The {address}"))?,
        slug: slug(address)?,
    })
}

async fn make(db: &Db, actor: &Actor, address: &str) -> Result<Result<WorkspaceSummary, DbError>> {
    let person = session(db, actor).await?.context("signed in")?;
    Ok(db.create_workspace(&person, &named(address)?).await)
}

/// What the browser is told.
async fn told(db: &Db, actor: &Actor) -> Result<NewWorkspaces> {
    let person = session(db, actor).await?.context("signed in")?;
    Ok(db.me(&person).await?.new_workspaces)
}

/// The workspaces that are there, but for the two of the world.
async fn made(db: &TestDb) -> Result<Vec<String>> {
    let sql = "SELECT slug FROM workspaces WHERE created_by IS NOT NULL AND deleted_at IS NULL ORDER BY slug";
    Ok(db.texts(sql, &[]).await?.into_iter().flatten().collect())
}

#[tokio::test]
async fn creating_a_workspace_makes_its_first_owner_and_logs_both() -> Result<()> {
    let (test_db, world, db) = world().await?;
    // In no workspace, and no admin of anything.
    let ana = &world.outsider;
    let mut signals = db.signals();
    let created = make(&db, ana, "work").await??;
    assert_eq!(
        (created.name.as_str(), created.slug.as_str()),
        ("The work", "work")
    );
    assert_eq!(created.role, WorkspaceRole::Owner);
    let person = session(&db, ana).await?.context("signed in")?;
    let mine = db.me(&person).await?.workspaces;
    assert_eq!(mine.first(), Some(&created));
    let joined = Committed::Workspace {
        id: created.id,
        signals: vec![
            WorkspaceSignal::MembersChanged,
            WorkspaceSignal::AccessChanged(Readers::People(vec![ana.id])),
        ],
    };
    assert_eq!(*signals.try_recv()?, joined);
    for (sql, line) in [
        (
            "SELECT action || ' ' || detail FROM audit_log WHERE actor_id = $1::uuid",
            "member_joined owner",
        ),
        (
            "SELECT action || ' ' || detail FROM instance_audit_log WHERE actor_id = $1::uuid",
            "workspace_created The work",
        ),
    ] {
        let lines = test_db.texts(sql, &[&ana.id.0.to_string()]).await?;
        assert_eq!(lines, [Some(line.to_owned())]);
    }

    let again = make(&db, ana, "work").await?;
    assert!(
        matches!(&again, Err(DbError::Constraint { constraint, .. }) if *constraint == Constraint::SlugTaken),
        "{again:?}"
    );
    assert!(signals.try_recv().is_err(), "nothing was announced");
    test_db.close().await
}

/// Making one's own gives nothing in the others, and nobody else is in the new one.
#[tokio::test]
async fn a_new_workspace_is_its_makers_alone() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let member = &world.a.member;
    let own = make(&db, member, "own").await??;
    let there = scope(&db, member, world.a.id).await?;
    let name = WorkspaceName::try_from("Mine".to_owned())?;
    let refused = db.rename_workspace(&there, &name).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    assert!(scope(&db, member, world.b.id).await.is_err());
    // Not even an admin of the server.
    for other in [&world.a.owner, &world.instance_admin, &world.outsider] {
        assert!(scope(&db, other, own.id).await.is_err(), "{}", other.email);
    }
    test_db.close().await
}

/// The account is there because somebody invited a guest. That does not wear off, until somebody lets them in as
/// more.
#[tokio::test]
async fn whoever_was_only_invited_as_a_guest_makes_none() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    invite(&db, &owner, InviteRole::Guest, 1).await?;
    let gus = Newcomer::new("gus@example.org")?;
    db.accept_invite(&link(1), gus.invitee()).await?;
    let gus = db.principal_by_session(&gus.session, ClientInfo::default());
    let gus = gus.await?.context("signed in")?;
    let refused = async |why: &str| {
        assert_eq!(db.me(&gus).await?.new_workspaces, NOT_FOR_GUESTS, "{why}");
        let made = db.create_workspace(&gus, &named("own")?).await;
        assert_eq!(refused_as(made), GUEST, "{why}");
        assert_eq!(refused_as(db.makes_workspaces(&gus).await), GUEST, "{why}");
        anyhow::Ok(())
    };
    refused("a guest").await?;
    db.remove_member(&owner, gus.user_id()).await?;
    refused("in no workspace any more").await?;
    // A second time as a guest, and elsewhere: still nothing more.
    let elsewhere = scope(&db, &world.b.owner, world.b.id).await?;
    invite(&db, &elsewhere, InviteRole::Guest, 2).await?;
    db.accept_invite(&link(2), Invitee::Current(&gus)).await?;
    refused("a guest elsewhere").await?;

    let role = WorkspaceRole::Member;
    db.change_role(&elsewhere, gus.user_id(), role).await?;
    assert_eq!(db.me(&gus).await?.new_workspaces, NewWorkspaces::Allowed);
    // They were a member once, whatever comes after it.
    db.change_role(&elsewhere, gus.user_id(), WorkspaceRole::Guest)
        .await?;
    db.create_workspace(&gus, &named("own")?).await?;
    test_db.close().await
}

#[tokio::test]
async fn a_member_who_is_a_guest_elsewhere_makes_workspaces() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ben = &world.a.member;
    let elsewhere = scope(&db, &world.b.owner, world.b.id).await?;
    invite(&db, &elsewhere, InviteRole::Guest, 1).await?;
    let person = session(&db, ben).await?.context("signed in")?;
    db.accept_invite(&link(1), Invitee::Current(&person))
        .await?;
    make(&db, ben, "own").await??;
    // Also once they are nothing but a guest.
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.remove_member(&owner, ben.id).await?;
    make(&db, ben, "another").await??;
    test_db.close().await
}

/// The outsider came through the provider: nobody has invited them.
#[tokio::test]
async fn somebody_who_came_by_themselves_makes_none_while_they_are_a_guest() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.outsider;
    assert_eq!(told(&db, ana).await?, NewWorkspaces::Allowed);
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    invite(&db, &owner, InviteRole::Guest, 1).await?;
    let person = session(&db, ana).await?.context("signed in")?;
    db.accept_invite(&link(1), Invitee::Current(&person))
        .await?;
    assert_eq!(told(&db, ana).await?, NOT_FOR_GUESTS);
    assert_eq!(refused_as(make(&db, ana, "own").await?), GUEST);
    // Otherwise they would be in no workspace, and could do nothing.
    db.remove_member(&owner, ana.id).await?;
    make(&db, ana, "own").await??;
    test_db.close().await
}

#[tokio::test]
async fn a_person_has_a_limit_and_an_admin_of_the_server_has_none() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.outsider;
    for address in ["one", "two", "three"] {
        assert_eq!(told(&db, ana).await?, NewWorkspaces::Allowed);
        make(&db, ana, address).await??;
    }
    assert_eq!(told(&db, ana).await?, ALL_THREE);
    assert_eq!(refused_as(make(&db, ana, "four").await?), LIMIT);
    // Refused before anybody looks at the address, so this tells nothing about a workspace either.
    assert_eq!(refused_as(make(&db, ana, "a").await?), LIMIT);
    // What others have made counts for them alone.
    make(&db, &world.a.member, "other").await??;
    for address in ["r1", "r2", "r3", "r4", "r5"] {
        make(&db, &world.instance_admin, address).await??;
    }
    assert_eq!(
        told(&db, &world.instance_admin).await?,
        NewWorkspaces::Allowed
    );

    // An admin of the server changes the limit where the others are, and it counts at once.
    let limit = "UPDATE instance_settings SET workspaces_per_person = 4";
    test_db.run(limit, &[]).await?;
    assert_eq!(told(&db, ana).await?, NewWorkspaces::Allowed);
    make(&db, ana, "four").await??;
    assert_eq!(refused_as(make(&db, ana, "five").await?), LIMIT);
    // Lowered, it takes nothing away.
    test_db
        .run(
            "UPDATE instance_settings SET workspaces_per_person = 1",
            &[],
        )
        .await?;
    assert_eq!(
        told(&db, ana).await?,
        NewWorkspaces::LimitReached { limit: 1 }
    );
    assert_eq!(made(&test_db).await?.len(), 4 + 1 + 5);

    // Whoever is no admin any more is counted like everybody else, with what they made as one.
    run(
        test_db.pool(),
        "UPDATE users SET instance_role = 'user' WHERE id = $1",
        &world.instance_admin,
    )
    .await?;
    assert_eq!(
        refused_as(make(&db, &world.instance_admin, "r6").await?),
        LIMIT
    );
    test_db.close().await
}

/// Giving a workspace away or leaving it makes no room for another one.
#[tokio::test]
async fn it_counts_who_made_a_workspace_and_not_who_owns_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let (ana, ben) = (&world.outsider, &world.a.member);
    test_db
        .run(
            "UPDATE instance_settings SET workspaces_per_person = 1",
            &[],
        )
        .await?;
    let given = make(&db, ana, "given").await??;
    test_db
        .run(
            "INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1::uuid, $2::uuid, 'member')",
            &[&given.id.0.to_string(), &ben.id.0.to_string()],
        )
        .await?;
    let owner = scope(&db, ana, given.id).await?;
    db.change_role(&owner, ben.id, WorkspaceRole::Owner).await?;
    db.remove_member(&owner, ana.id).await?;
    let person = session(&db, ana).await?.context("signed in")?;
    assert_eq!(db.me(&person).await?.workspaces, []);
    assert_eq!(refused_as(make(&db, ana, "more").await?), LIMIT);
    // Ben owns it now, and has made none.
    make(&db, ben, "bens").await??;

    let owner = scope(&db, ben, given.id).await?;
    db.delete_workspace(&owner, &given.slug).await?;
    make(&db, ana, "more").await??;
    test_db.close().await
}

/// Otherwise the room that all workspaces of somebody may take would be no limit.
#[tokio::test]
async fn a_deleted_workspace_counts_until_its_files_are_gone() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.outsider;
    test_db
        .run(
            "UPDATE instance_settings SET workspaces_per_person = 1",
            &[],
        )
        .await?;
    let full = make(&db, ana, "full").await??;
    test_db
        .run(
            "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, sha256, media_type, charged_bytes)
             VALUES ($1::uuid, uuidv7(), 1, 'ready', 5, sha256('bytes'), 'text/plain', storage_charge(5))",
            &[&full.id.0.to_string()],
        )
        .await?;
    let owner = scope(&db, ana, full.id).await?;
    db.delete_workspace(&owner, &full.slug).await?;
    assert_eq!(
        told(&db, ana).await?,
        NewWorkspaces::LimitReached { limit: 1 }
    );
    assert_eq!(refused_as(make(&db, ana, "next").await?), LIMIT);

    db.clean_up_dropped().await;
    assert_eq!(told(&db, ana).await?, NewWorkspaces::Allowed);
    let next = make(&db, ana, "next").await??;
    // One without files makes room at once.
    let owner = scope(&db, ana, next.id).await?;
    db.delete_workspace(&owner, &next.slug).await?;
    make(&db, ana, "last").await??;
    test_db.close().await
}

/// By way of two servers, which have only the database in common.
#[tokio::test]
async fn ten_at_once_do_not_get_past_the_limit() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.outsider;
    let person = session(&db, ana).await?.context("signed in")?;
    let servers = [db, handle(&test_db)];
    let new: Vec<_> = (0..10)
        .map(|n| named(&format!("w{n}")))
        .collect::<Result<_>>()?;
    let making = new.iter().enumerate().map(|(n, new)| {
        let server = &servers[n % servers.len()];
        server.create_workspace(&person, new)
    });
    let (done, refused): (Vec<_>, Vec<_>) =
        join_all(making).await.into_iter().partition(Result::is_ok);
    assert_eq!((done.len(), refused.len()), (3, 7), "{refused:?}");
    assert!(
        refused
            .into_iter()
            .all(|refused| refused_as(refused) == LIMIT)
    );
    assert_eq!(made(&test_db).await?.len(), 3);
    test_db.close().await
}

/// Two that wait for the same moment: the second one counts what the first one made while it waited.
#[tokio::test]
async fn the_last_place_is_taken_once() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.outsider;
    let person = session(&db, ana).await?.context("signed in")?;
    test_db
        .run(
            "UPDATE instance_settings SET workspaces_per_person = 1",
            &[],
        )
        .await?;
    let mut tx = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(ana.id.0)
        .execute(&mut *tx)
        .await?;
    let (one, two) = (named("one")?, named("two")?);
    let letting_go = async {
        until_waiting(&test_db, 2).await?;
        anyhow::Ok(tx.commit().await?)
    };
    let (one, two, let_go) = tokio::join!(
        db.create_workspace(&person, &one),
        db.create_workspace(&person, &two),
        letting_go,
    );
    let_go?;
    let refused: Vec<_> = [one, two].into_iter().filter(Result::is_err).collect();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused
            .into_iter()
            .all(|refused| refused_as(refused) == LIMIT)
    );
    assert_eq!(made(&test_db).await?.len(), 1);
    test_db.close().await
}

#[tokio::test]
async fn where_only_admins_make_workspaces_nobody_else_does() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let db = db.with_new_workspaces(NewWorkspaceRules {
        makers: WorkspaceMakers::Admins,
        ..NewWorkspaceRules::default()
    });
    for actor in [&world.outsider, &world.a.guest, &world.a.owner, &world.both] {
        assert_eq!(told(&db, actor).await?, NewWorkspaces::OnlyAdmins);
        let refused = refused_as(make(&db, actor, "work").await?);
        assert_eq!(refused, Some(ApiErrorCode::WorkspacesByAdmins));
    }
    assert_eq!(
        told(&db, &world.instance_admin).await?,
        NewWorkspaces::Allowed
    );
    make(&db, &world.instance_admin, "work").await??;
    assert_eq!(made(&test_db).await?, ["work"]);
    test_db.close().await
}

/// Whoever made one there would get everybody in the group as a member, with all that they write.
#[tokio::test]
async fn an_address_that_a_group_leads_to_is_for_admins() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let db = db.with_new_workspaces(NewWorkspaceRules {
        reserved: [slug("smith-family")?].into(),
        ..NewWorkspaceRules::default()
    });
    let reserved = make(&db, &world.outsider, "smith-family").await?;
    make(&db, &world.instance_admin, "work").await??;
    let taken = make(&db, &world.outsider, "work").await?;
    // Nobody learns that it is reserved.
    let words = |result: &Result<WorkspaceSummary, DbError>| match result {
        Ok(made) => format!("{made:?}"),
        Err(error) => error.to_string(),
    };
    assert_eq!(words(&reserved), words(&taken));
    assert_eq!((code(reserved), code(taken)), {
        let taken = Some(ApiErrorCode::SlugTaken);
        (taken, taken)
    });
    make(&db, &world.instance_admin, "smith-family").await??;
    test_db.close().await
}

/// The body of the request took so long that something about the caller has changed.
#[tokio::test]
async fn only_somebody_who_still_may_makes_a_workspace() -> Result<()> {
    let new = named("work")?;
    let demoted = "UPDATE users SET instance_role = 'user' WHERE id = $1";
    let signed_out = "DELETE FROM sessions WHERE user_id = $1";
    let by_admins = ApiErrorCode::WorkspacesByAdmins;
    for (ended, makers, why) in [
        (demoted, WorkspaceMakers::Admins, by_admins),
        (
            DISABLE,
            WorkspaceMakers::Admins,
            ApiErrorCode::Unauthenticated,
        ),
        (
            signed_out,
            WorkspaceMakers::Admins,
            ApiErrorCode::Unauthenticated,
        ),
        (
            DISABLE,
            WorkspaceMakers::Anyone,
            ApiErrorCode::Unauthenticated,
        ),
        (
            signed_out,
            WorkspaceMakers::Anyone,
            ApiErrorCode::Unauthenticated,
        ),
    ] {
        let (test_db, world, db) = world().await?;
        let db = db.with_new_workspaces(NewWorkspaceRules {
            makers,
            ..NewWorkspaceRules::default()
        });
        let root = &world.instance_admin;
        let person = session(&db, root).await?.context("signed in")?;
        assert_eq!(person.instance_role(), InstanceRole::Admin);
        // Whoever changes admins holds this lock until they are done.
        let mut tx = test_db.pool().begin().await?;
        sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
            .execute(&mut *tx)
            .await?;
        sqlx::query(ended).bind(root.id.0).execute(&mut *tx).await?;
        let making = db.create_workspace(&person, &new);
        let ending = async {
            until_waiting(&test_db, 1).await?;
            anyhow::Ok(tx.commit().await?)
        };
        let (refused, committed) = tokio::join!(making, ending);
        committed?;
        assert_eq!(refused_as(refused), Some(why), "{ended} {makers:?}");
        assert!(made(&test_db).await?.is_empty(), "{ended} {makers:?}");
        test_db.close().await?;
    }
    Ok(())
}
