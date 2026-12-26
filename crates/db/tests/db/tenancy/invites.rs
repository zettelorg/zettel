//! Invites as a workspace's admins see them. Using one is in `invite_accept.rs`.

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, Invite, InviteGrant, InviteId, InviteLabel, InviteLifetime, InviteRole,
    InviteStatus, InviteToken, NewInvite, TokenScope,
};
use zettel_db::{Db, Invitee, Scope, SecretHash};

use super::{announced, code, log, tenant_rows, token_scope, until_waiting};
use crate::support::{run, scope, session, world};

/// The link's secret number `n`.
pub(super) fn link(n: u8) -> SecretHash<InviteToken> {
    SecretHash::of(&InviteToken::from_bytes(&[n; 32]))
}

/// The secret that a fixture made.
pub(super) fn made(secret: &str) -> Result<SecretHash<InviteToken>> {
    Ok(SecretHash::of(&InviteToken::try_from(secret.to_owned())?))
}

pub(super) async fn invite(db: &Db, by: &Scope, role: InviteRole, n: u8) -> Result<Invite> {
    let new = NewInvite {
        role,
        label: InviteLabel::try_from("Bob".to_owned())?,
        lifetime: InviteLifetime::Week,
    };
    Ok(db.create_invite(by, &new, &link(n)).await?)
}

#[tokio::test]
async fn invites_are_listed_newest_first_with_what_became_of_them() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let new = invite(&db, &admin, InviteRole::Guest, 1).await?;
    let role = InviteRole::Guest;
    assert_eq!(new.grant, InviteGrant::Workspace { role });
    assert_eq!(
        (new.label.as_str(), &new.status),
        ("Bob", &InviteStatus::Pending)
    );
    assert_eq!(log(&test_db, world.a.id).await?, ["invite_created guest"]);
    for sql in [
        "INSERT INTO invites (workspace_id, id, token_sha256, role, label, created_at, expires_at)
         SELECT workspace_id, uuidv7(), sha256('1'), 'member', 'expired', now() - interval '2 days', now()
           FROM memberships WHERE user_id = $1",
        "INSERT INTO invites (workspace_id, id, token_sha256, role, label, created_at, expires_at, accepted_at, accepted_by)
         SELECT workspace_id, uuidv7(), sha256('2'), 'member', 'accepted', now() - interval '40 days', now(), now() - interval '29 days', user_id
           FROM memberships WHERE user_id = $1",
        "INSERT INTO invites (workspace_id, id, token_sha256, role, label, created_at, expires_at, accepted_at)
         SELECT workspace_id, uuidv7(), sha256('3'), 'member', 'long ago', now() - interval '40 days', now(), now() - interval '31 days'
           FROM memberships WHERE user_id = $1",
        "INSERT INTO invites (workspace_id, id, token_sha256, role, label, created_at, expires_at)
         SELECT workspace_id, uuidv7(), sha256('4'), 'member', 'expired long ago', now() - interval '40 days', now() - interval '31 days'
           FROM memberships WHERE user_id = $1",
    ] {
        run(test_db.pool(), sql, &world.a.member).await?;
    }

    let listed = db.invites(&admin).await?;
    let labels: Vec<_> = listed.iter().map(|invite| invite.label.as_str()).collect();
    assert_eq!(labels, ["Bob", "Ana", "expired", "accepted"]);
    assert_eq!(listed[0], new);
    assert_eq!(listed[2].status, InviteStatus::Expired);
    let InviteStatus::Accepted { by: Some(by), .. } = &listed[3].status else {
        anyhow::bail!("not accepted: {listed:?}");
    };
    assert_eq!(
        (by.user_id, by.display_name.as_str()),
        (world.a.member.id, "member-a")
    );
    test_db.close().await
}

#[tokio::test]
async fn an_invite_lasts_as_long_as_was_asked_for() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    for (n, lifetime) in [(1, InviteLifetime::Day), (2, InviteLifetime::Month)] {
        let new = NewInvite {
            role: InviteRole::Member,
            label: InviteLabel::try_from(String::new())?,
            lifetime,
        };
        let made = db.create_invite(&admin, &new, &link(n)).await?;
        let days: i32 = sqlx::query_scalar(
            "SELECT extract(day FROM expires_at - created_at)::int FROM invites WHERE id = $1",
        )
        .bind(made.id.0)
        .fetch_one(test_db.pool())
        .await?;
        assert_eq!(days, i32::from(lifetime.days()));
    }
    test_db.close().await
}

#[tokio::test]
async fn a_renewed_link_replaces_the_old_one_and_belongs_to_whoever_renewed_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let old = made(&world.a.invite_token)?;
    let expires_at = db.preview_invite(&old, None).await?.expires_at;
    let renewed = db
        .renew_invite_link(&owner, world.a.invite, &link(1))
        .await?;
    assert_eq!(
        renewed, expires_at,
        "a new link does not make it last longer"
    );
    let gone = db.preview_invite(&old, None).await;
    assert_eq!(code(gone), Some(ApiErrorCode::LinkInvalid));
    let shown = db.preview_invite(&link(1), None).await?;
    let by = shown.invited_by.context("nobody")?;
    assert_eq!(by.as_str(), "owner-a");
    assert_eq!(log(&test_db, world.a.id).await?, ["invite_link_renewed"]);

    // Its first creator has nothing to do with it any more.
    db.remove_member(&owner, world.a.admin.id).await?;
    db.preview_invite(&link(1), None).await?;
    test_db.close().await
}

#[tokio::test]
async fn an_invite_that_is_over_gets_no_new_link() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    for sql in [
        "UPDATE invites SET expires_at = now() WHERE created_by = $1",
        "UPDATE invites SET expires_at = now() + interval '1 day', accepted_at = now()
          WHERE created_by = $1",
    ] {
        run(test_db.pool(), sql, &world.a.admin).await?;
        let refused = db.renew_invite_link(&admin, world.a.invite, &link(1)).await;
        assert_eq!(code(refused), Some(ApiErrorCode::Conflict), "{sql}");
    }
    assert!(log(&test_db, world.a.id).await?.is_empty());
    test_db.close().await
}

#[tokio::test]
async fn a_withdrawn_invite_is_gone() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let mut signals = db.signals();
    db.revoke_invite(&admin, world.a.invite).await?;
    let gone = db.preview_invite(&made(&world.a.invite_token)?, None).await;
    assert_eq!(code(gone), Some(ApiErrorCode::LinkInvalid));
    assert!(db.invites(&admin).await?.is_empty());
    let again = db.revoke_invite(&admin, world.a.invite).await;
    assert_eq!(code(again), Some(ApiErrorCode::NotFound));
    assert_eq!(log(&test_db, world.a.id).await?, ["invite_revoked"]);
    assert!(
        announced(&mut signals).is_empty(),
        "nobody shows invites live"
    );
    test_db.close().await
}

#[tokio::test]
async fn invites_are_for_admins_and_stay_in_their_workspace() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let not_found = Some(ApiErrorCode::NotFound);
    for id in [world.b.invite, InviteId::generate()] {
        assert_eq!(code(db.revoke_invite(&admin, id).await), not_found);
        let renewed = db.renew_invite_link(&admin, id, &link(1)).await;
        assert_eq!(code(renewed), not_found);
    }
    db.preview_invite(&made(&world.b.invite_token)?, None)
        .await?;

    let member = scope(&db, &world.a.member, world.a.id).await?;
    let reader = token_scope(&test_db, &db, &world.a, &world.a.owner, TokenScope::Write).await?;
    let new = NewInvite {
        role: InviteRole::Admin,
        label: InviteLabel::try_from(String::new())?,
        lifetime: InviteLifetime::Day,
    };
    for who in [&member, &reader] {
        for refused in [
            code(db.invites(who).await),
            code(db.create_invite(who, &new, &link(1)).await),
            code(db.revoke_invite(who, world.a.invite).await),
            code(db.renew_invite_link(who, world.a.invite, &link(1)).await),
        ] {
            assert_eq!(refused, Some(ApiErrorCode::Forbidden));
        }
    }
    assert!(log(&test_db, world.a.id).await?.is_empty());
    test_db.close().await
}

/// Whoever used it is a member now, so withdrawing it would do nothing and the log would lie.
#[tokio::test]
async fn an_invite_that_was_accepted_cannot_be_withdrawn() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let outsider = session(&db, &world.outsider).await?.context("signed in")?;
    let token = made(&world.a.invite_token)?;
    db.accept_invite(&token, Invitee::Current(&outsider))
        .await?;
    let before = tenant_rows(&test_db, world.a.id).await?;
    let refused = db.revoke_invite(&admin, world.a.invite).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Conflict));
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);

    // One that has only expired can go.
    let old = invite(&db, &admin, InviteRole::Guest, 1).await?;
    sqlx::query("UPDATE invites SET expires_at = now() WHERE id = $1")
        .bind(old.id.0)
        .execute(test_db.pool())
        .await?;
    db.revoke_invite(&admin, old.id).await?;
    test_db.close().await
}

/// A password reset of its maker deletes an invite without the lock of the workspace.
#[tokio::test]
async fn an_invite_that_ends_meanwhile_is_not_logged_as_withdrawn() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let mut reset = test_db.pool().begin().await?;
    sqlx::query("DELETE FROM invites WHERE id = $1")
        .bind(world.a.invite.0)
        .execute(&mut *reset)
        .await?;
    let revoking = db.revoke_invite(&admin, world.a.invite);
    let ending = async {
        until_waiting(&test_db, 1).await?;
        anyhow::Ok(reset.commit().await?)
    };
    let (revoked, ended) = tokio::join!(revoking, ending);
    ended?;
    assert_eq!(code(revoked), Some(ApiErrorCode::NotFound));
    assert!(log(&test_db, world.a.id).await?.is_empty());
    test_db.close().await
}
