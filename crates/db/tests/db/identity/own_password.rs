//! Changing one's own password, and what may not change once a session has ended.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, ApiTokenSecret, DisplayName, NewApiToken, NewPassword, PasswordInput, ResetToken,
    TokenLifetime, TokenName, TokenScope,
};
use zettel_db::sso::{AttemptState, NewPurpose};
use zettel_db::{
    AccountSignal, ClientInfo, Committed, Db, DbError, PasswordHash, ResetIssuer, SecretHash,
    SessionPrincipal, SessionSecret, VerifiedPassword,
};
use zettel_test_support::fixtures::{Actor, ISSUER, PASSWORD};

use super::still_waits;
use crate::support::{refused_as, run, scope, session, world};

fn new_hash() -> Result<PasswordHash> {
    let new = NewPassword::try_from("battery staple".to_owned())?;
    Ok(PasswordHash::of(&new))
}

/// The secret that the browser gets for its session.
fn renewed() -> SecretHash<SessionSecret> {
    SecretHash::of(&SessionSecret::from_bytes(&[8; 32]))
}

/// Whoever has the renewed secret.
async fn after_change(db: &Db) -> Result<SessionPrincipal> {
    let client = ClientInfo::default();
    let found = db.principal_by_session(&renewed(), client).await?;
    found.context("the new secret does not work")
}

async fn verified(db: &Db, principal: &SessionPrincipal) -> Result<VerifiedPassword> {
    let hash = db.own_password_hash(principal).await?;
    let typed = PasswordInput::try_from(PASSWORD.to_owned())?;
    hash.context("no password")?
        .verify(&typed)
        .context("the wrong password")
}

async fn signed_in(db: &Db, actor: &Actor) -> Result<SessionPrincipal> {
    session(db, actor).await?.context("not signed in")
}

#[tokio::test]
async fn a_new_password_shuts_out_whoever_knew_the_old_one() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let ana = &world.outsider;
    let second = ana.elsewhere(pool).await?;
    for actor in [ana, &world.both] {
        actor.connect(pool, ISSUER, None).await?;
        actor.is_connecting(pool, ISSUER).await?;
    }
    let this = signed_in(&db, ana).await?;
    let mut signals = db.signals();
    let new = new_hash()?;
    let old = verified(&db, &this).await?;
    db.change_password(&this, &old, &new, &renewed()).await?;

    let this = after_change(&db).await?;
    assert_eq!(this.user_id(), ana.id);
    assert!(session(&db, &second).await?.is_none());
    let ended = AccountSignal::UserSessionsEnded {
        user_id: ana.id,
        except: Some(ana.session),
    };
    // The other sessions are over. This one is not, but goes by another id.
    let other_id = AccountSignal::SessionRenewed {
        old: ana.session,
        new: this.session_id(),
    };
    let told = Committed::Account(vec![ended, other_id]);
    assert_eq!(*signals.try_recv()?, told);
    assert_eq!(db.own_password_hash(&this).await?, Some(new.clone()));
    let left = "SELECT 'link' FROM password_resets WHERE user_id = $1::uuid
                UNION ALL SELECT 'attempt' FROM sso_attempts WHERE user_id = $1::uuid
                UNION ALL SELECT 'question' FROM sso_pending_links WHERE user_id = $1::uuid";
    let of = async |actor: &Actor| test_db.texts(left, &[&actor.id.0.to_string()]).await;
    assert_eq!(of(ana).await?, []);
    assert_eq!(of(&world.both).await?.len(), 2);

    // The proof was for the old password.
    let again = db.change_password(&this, &old, &new, &renewed()).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::InvalidCredentials));
    test_db.close().await
}

/// What happens to the account in another transaction, while a change of it waits.
const MEANWHILE: [(&str, ApiErrorCode); 4] = [
    // Whoever signs out, or is signed out by the provider, locks the session only.
    (
        "DELETE FROM sessions WHERE user_id = $1",
        ApiErrorCode::Unauthenticated,
    ),
    (
        "UPDATE users SET password_hash = NULL WHERE id = $1",
        ApiErrorCode::InvalidCredentials,
    ),
    (
        "UPDATE users SET disabled_at = now() WHERE id = $1",
        ApiErrorCode::Unauthenticated,
    ),
    (
        "WITH locked AS (SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE)
         DELETE FROM sessions s USING locked WHERE s.user_id = locked.id",
        ApiErrorCode::Unauthenticated,
    ),
];

#[tokio::test]
async fn a_password_is_not_changed_with_what_was_true_before() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let new = new_hash()?;
    let a = &world.a;
    let people = [&a.guest, &a.owner, &a.admin, &a.member];
    for (actor, (sql, code)) in people.into_iter().zip(MEANWHILE) {
        let this = signed_in(&db, actor).await?;
        let old = verified(&db, &this).await?;
        let mut other = test_db.pool().begin().await?;
        sqlx::query(sql)
            .bind(actor.id.0)
            .execute(&mut *other)
            .await?;
        let mut changing = JoinSet::new();
        let (handle, new) = (db.clone(), new.clone());
        changing.spawn(async move { handle.change_password(&this, &old, &new, &renewed()).await });
        still_waits(&test_db, &mut changing, 1).await?;
        other.commit().await?;
        let refused = changing.join_next().await.context("no task")??;
        assert_eq!(refused_as(refused), Some(code), "{sql}");
    }
    test_db.close().await
}

/// Somebody with a stolen cookie sends the head of a request, is signed out, and sends the rest.
#[tokio::test]
async fn a_session_that_has_ended_changes_nothing_any_more() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.both;
    let thief = ana.elsewhere(test_db.pool()).await?;
    let stolen = signed_in(&db, &thief).await?;
    let this = signed_in(&db, ana).await?;
    db.end_other_sessions(&this).await?;

    let name = DisplayName::try_from("Eve".to_owned())?;
    let mut refused: Vec<Result<(), DbError>> = Vec::new();
    refused.push(db.update_profile(&stolen, &name).await.map(drop));
    refused.push(db.end_other_sessions(&stolen).await);
    refused.push(db.end_own_session(&stolen, ana.session).await);
    for result in refused {
        assert_eq!(refused_as(result), Some(ApiErrorCode::Unauthenticated));
    }
    assert_ne!(db.me(&this).await?.display_name, name);
    assert!(session(&db, ana).await?.is_some());
    test_db.close().await
}

/// A copy of the cookie of the very session that changes the password is worth nothing afterwards.
#[tokio::test]
async fn the_session_that_changes_the_password_gets_another_secret_and_stays() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let ana = &world.outsider;
    ana.connect(pool, ISSUER, Some("admins")).await?;
    ana.began_at(pool, ISSUER).await?;
    let about = "SELECT concat_ws(' ', s.user_agent, s.created_at, s.expires_at, o.issuer)
                   FROM sessions s JOIN sso_sessions o ON o.session_id = s.id
                  WHERE s.user_id = $1::uuid";
    let user = ana.id.0.to_string();
    let before = test_db.texts(about, &[&user]).await?;
    let this = signed_in(&db, ana).await?;
    let old = verified(&db, &this).await?;
    db.change_password(&this, &old, &new_hash()?, &renewed())
        .await?;

    assert!(session(&db, ana).await?.is_none(), "the copy still works");
    let after = after_change(&db).await?;
    assert_ne!(after.session_id(), this.session_id());
    // It still belongs to the provider, and is as old as it was.
    assert!(after.instance_admin().is_some());
    assert_eq!(test_db.texts(about, &[&user]).await?, before);
    // So does whoever asks for it by its id, like an open socket at its next check.
    assert!(db.revalidate(&this.into()).await?.is_none());
    test_db.close().await
}

/// An intruder sends the head of a request with the copy, and the body once the password has changed.
#[tokio::test]
async fn a_request_that_began_with_the_old_secret_changes_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let ana = &world.a.owner;
    let promote = "UPDATE users SET instance_role = 'admin' WHERE id = $1";
    run(pool, promote, ana).await?;
    let copy = signed_in(&db, ana).await?;
    let admin = copy.instance_admin().context("an admin")?;
    let in_a = scope(&db, ana, world.a.id).await?;
    let old = verified(&db, &copy).await?;
    db.change_password(&copy, &old, &new_hash()?, &renewed())
        .await?;

    let name = DisplayName::try_from("Eve".to_owned())?;
    let renamed = db.update_profile(&copy, &name).await.map(drop);
    let ended = db.end_other_sessions(&copy).await;
    let link = SecretHash::of(&ResetToken::from_bytes(&[1; 32]));
    let link = db.create_reset(ResetIssuer::Admin(&admin, ana.id), &link);
    let token = NewApiToken {
        name: TokenName::try_from("Eve".to_owned())?,
        scope: TokenScope::Admin,
        reach: crate::tenancy::EVERYWHERE,
        lifetime: TokenLifetime::Year,
    };
    let secret = ApiTokenSecret::from_bytes(&[5; 32]);
    let token = db.create_api_token(&in_a, &token, &secret).await.map(drop);
    let state = SecretHash::of(&AttemptState::new("state"));
    let connected = db.begin_sso(&state, ISSUER, NewPurpose::Link(&copy)).await;
    let signed_out = Some(ApiErrorCode::Unauthenticated);
    for (what, result, code) in [
        ("rename", renamed, signed_out),
        ("sign out the others", ended, signed_out),
        (
            "reset link",
            link.await.map(drop),
            Some(ApiErrorCode::Forbidden),
        ),
        ("API token", token, signed_out),
        ("connect", connected, signed_out),
    ] {
        assert_eq!(refused_as(result), code, "{what}");
    }
    after_change(&db).await?;
    test_db.close().await
}

/// The request with the copy was first: the change waits for it, and ends what it made.
#[tokio::test]
async fn a_link_that_the_copy_is_making_ends_with_the_change() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.instance_admin;
    let copy = signed_in(&db, ana).await?;
    let admin = copy.instance_admin().context("an admin")?;
    let (old, new) = (verified(&db, &copy).await?, new_hash()?);
    let mut held = test_db.pool().begin().await?;
    sqlx::query("LOCK TABLE instance_audit_log IN SHARE MODE")
        .execute(&mut *held)
        .await?;
    let mut making = JoinSet::new();
    let (handle, user) = (db.clone(), world.outsider.id);
    making.spawn(async move {
        let link = SecretHash::of(&ResetToken::from_bytes(&[1; 32]));
        let by = ResetIssuer::Admin(&admin, user);
        handle.create_reset(by, &link).await.map(drop)
    });
    still_waits(&test_db, &mut making, 1).await?;
    let (handle, mut changing) = (db.clone(), JoinSet::new());
    changing.spawn(async move { handle.change_password(&copy, &old, &new, &renewed()).await });
    still_waits(&test_db, &mut changing, 2).await?;
    held.commit().await?;
    making.join_next().await.context("no task")???;
    changing.join_next().await.context("no task")???;
    let left = "SELECT 'link' FROM password_resets";
    assert_eq!(test_db.texts(left, &[]).await?, []);
    test_db.close().await
}
