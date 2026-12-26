//! Which credentials let somebody in, and into what.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use tokio::task::JoinSet;
use zettel_api::{AccessLevel, ApiErrorCode, SessionId, TokenScope, WorkspaceId, WorkspaceRole};
use zettel_db::{
    ClientInfo, Credential, Db, DbError, NewSession, Principal, SecretHash, SessionPrincipal, Via,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

async fn world() -> Result<(TestDb, World, Db)> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let db = Db::from_pool(test_db.pool().clone());
    Ok((test_db, world, db))
}

async fn session(db: &Db, actor: &Actor) -> Result<Option<SessionPrincipal>, DbError> {
    let secret = SecretHash::of(&actor.session_token);
    db.principal_by_session(&secret, ClientInfo::default())
        .await
}

async fn principal(db: &Db, actor: &Actor) -> Result<Principal> {
    Ok(session(db, actor).await?.context("not signed in")?.into())
}

async fn token(db: &Db, secret: &str) -> Result<Option<Principal>, DbError> {
    db.principal_by_token(&SecretHash::of(secret)).await
}

fn code<T>(result: Result<T, DbError>) -> Option<ApiErrorCode> {
    match result {
        Err(DbError::Refused(refusal)) => Some(refusal.code),
        Ok(_)
        | Err(DbError::Constraint { .. } | DbError::Unavailable(_) | DbError::Internal(_)) => None,
    }
}

async fn run(pool: &PgPool, sql: &'static str, actor: &Actor) -> Result<()> {
    let done = sqlx::query(sql).bind(actor.id.0).execute(pool).await?;
    assert_eq!(done.rows_affected(), 1, "{sql}");
    Ok(())
}

#[tokio::test]
async fn a_session_is_found_by_its_secret() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = session(&db, &world.a.owner).await?.context("signed in")?;
    assert_eq!(owner.user_id(), world.a.owner.id);
    assert_eq!(owner.session_id(), world.a.owner.session);
    assert!(owner.instance_admin().is_none());
    let root = session(&db, &world.instance_admin).await?;
    let root = root.context("signed in")?.instance_admin();
    assert_eq!(
        root.map(|admin| admin.user_id()),
        Some(world.instance_admin.id)
    );

    let unknown = SecretHash::of("00");
    let client = ClientInfo::default();
    assert!(db.principal_by_session(&unknown, client).await?.is_none());
    // The secret of one kind of credential is not looked up as the other.
    assert!(token(&db, &world.a.owner.session_token).await?.is_none());
    test_db.close().await
}

/// Each of these ends a session, for a request and for a connection that is already open.
#[tokio::test]
async fn an_ended_session_is_not_valid() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let people = [
        &world.a.owner,
        &world.a.admin,
        &world.a.member,
        &world.a.guest,
    ];
    let ends = [
        "UPDATE sessions SET expires_at = now() WHERE user_id = $1",
        "UPDATE sessions SET last_seen_at = now() - interval '30 days' WHERE user_id = $1",
        "UPDATE users SET disabled_at = now() WHERE id = $1",
        "DELETE FROM sessions WHERE user_id = $1",
    ];
    for (actor, end) in people.into_iter().zip(ends) {
        let open = principal(&db, actor).await?;
        let still = db.revalidate(&open).await?.context("still valid")?;
        assert_eq!(still.user_id(), actor.id);
        run(test_db.pool(), end, actor).await?;
        assert!(session(&db, actor).await?.is_none(), "{end}");
        assert!(db.revalidate(&open).await?.is_none(), "{end}");
    }
    test_db.close().await
}

#[tokio::test]
async fn the_last_use_of_a_session_is_written_once_in_five_minutes() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = &world.a.owner;
    let secret = SecretHash::of(&owner.session_token);
    let seen = || async {
        let row: (bool, Option<String>, Option<String>, i64) = sqlx::query_as(
            "SELECT last_seen_at > now() - interval '1 minute', host(ip), user_agent,
                    xmin::text::bigint
               FROM sessions WHERE id = $1",
        )
        .bind(owner.session.0)
        .fetch_one(test_db.pool())
        .await?;
        anyhow::Ok(row)
    };
    let from = |ip: &str, user_agent: &'static str| {
        let ip: Option<IpAddr> = ip.parse().ok();
        ClientInfo {
            ip,
            user_agent: Some(user_agent),
        }
    };

    let fresh = seen().await?;
    db.principal_by_session(&secret, from("192.0.2.1", "one"))
        .await?;
    assert_eq!(seen().await?, fresh, "a session just made is not stale");

    run(
        test_db.pool(),
        "UPDATE sessions SET last_seen_at = now() - interval '6 minutes' WHERE user_id = $1",
        owner,
    )
    .await?;
    assert!(
        db.principal_by_session(&secret, from("2001:db8::1", "two"))
            .await?
            .is_some()
    );
    let used = seen().await?;
    assert_eq!(
        (used.0, used.1.as_deref(), used.2.as_deref()),
        (true, Some("2001:db8::1"), Some("two"))
    );
    db.principal_by_session(&secret, from("192.0.2.3", "three"))
        .await?;
    assert_eq!(seen().await?, used, "it was written again");
    test_db.close().await
}

#[tokio::test]
async fn a_token_is_valid_until_it_expires_or_its_owner_cannot_use_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let (a, pool) = (&world.a, test_db.pool());
    let secret = a.api_token(&test_db, &a.owner, TokenScope::Write).await?;
    let found = token(&db, &secret).await?.context("valid")?;
    assert_eq!(found.user_id(), a.owner.id);
    let Credential::Token {
        workspace_id,
        scope,
        ..
    } = found.credential()
    else {
        anyhow::bail!("not a token: {found:?}");
    };
    assert_eq!((*workspace_id, *scope), (a.id, TokenScope::Write));
    let used: bool =
        sqlx::query_scalar("SELECT last_used_at IS NOT NULL FROM api_tokens WHERE user_id = $1")
            .bind(a.owner.id.0)
            .fetch_one(pool)
            .await?;
    assert!(used);
    assert!(db.revalidate(&found).await?.is_some());

    let wrong = format!("{secret}0");
    assert!(token(&db, &wrong).await?.is_none());

    for (actor, end) in [
        (
            &a.member,
            "UPDATE api_tokens SET expires_at = now() WHERE user_id = $1",
        ),
        (
            &a.admin,
            "UPDATE users SET disabled_at = now() WHERE id = $1",
        ),
        (&a.guest, "DELETE FROM memberships WHERE user_id = $1"),
    ] {
        let secret = a.api_token(&test_db, actor, TokenScope::Read).await?;
        let open = token(&db, &secret).await?.context("valid")?;
        sqlx::query(end).bind(actor.id.0).execute(pool).await?;
        assert!(token(&db, &secret).await?.is_none(), "{end}");
        assert!(db.revalidate(&open).await?.is_none(), "{end}");
    }
    test_db.close().await
}

#[tokio::test]
async fn only_members_enter_a_workspace() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for (actor, role) in [
        (&world.a.owner, WorkspaceRole::Owner),
        (&world.a.admin, WorkspaceRole::Admin),
        (&world.a.member, WorkspaceRole::Member),
        (&world.a.guest, WorkspaceRole::Guest),
    ] {
        let scope = db.enter(&principal(&db, actor).await?, world.a.id).await?;
        assert_eq!((scope.role(), scope.user_id()), (role, actor.id));
        assert_eq!(
            (scope.ceiling(), scope.via()),
            (AccessLevel::Full, Via::Session)
        );
    }
    let nowhere = db
        .enter(&principal(&db, &world.a.owner).await?, WorkspaceId::new())
        .await;
    let nowhere = nowhere.err().context("no such workspace")?.to_string();
    for stranger in [&world.b.owner, &world.outsider, &world.instance_admin] {
        let stranger = principal(&db, stranger).await?;
        let refused = db.enter(&stranger, world.a.id).await;
        let message = refused.as_ref().err().map(ToString::to_string);
        assert_eq!(
            message.as_ref(),
            Some(&nowhere),
            "the answers must not differ"
        );
        assert_eq!(code(refused), Some(ApiErrorCode::NotFound));
    }
    test_db.close().await
}

/// The person is an owner of both workspaces; the token is for one of them.
#[tokio::test]
async fn a_token_enters_only_its_own_workspace() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for (scope, ceiling) in [
        (TokenScope::Read, AccessLevel::View),
        (TokenScope::Write, AccessLevel::Full),
        (TokenScope::Admin, AccessLevel::Full),
    ] {
        let secret = world.a.api_token(&test_db, &world.both, scope).await?;
        let program = token(&db, &secret).await?.context("valid")?;
        let inside = db.enter(&program, world.a.id).await?;
        assert_eq!((inside.ceiling(), inside.via()), (ceiling, Via::Token));
        let elsewhere = db.enter(&program, world.b.id).await;
        assert_eq!(code(elsewhere), Some(ApiErrorCode::NotFound));
    }
    test_db.close().await
}

const HASH: &str = "$argon2id$checked";

async fn with_password(pool: &PgPool, actor: &Actor) -> Result<()> {
    run(
        pool,
        "UPDATE users SET password_hash = '$argon2id$checked' WHERE id = $1",
        actor,
    )
    .await
}

fn new_session(token: &SecretHash) -> NewSession<'_> {
    NewSession {
        token,
        ip: Some(IpAddr::from([192, 0, 2, 1])),
        user_agent: None,
    }
}

async fn sessions_of(pool: &PgPool, actor: &Actor) -> Result<Vec<SessionId>> {
    let ids = sqlx::query_scalar("SELECT id FROM sessions WHERE user_id = $1 ORDER BY id")
        .bind(actor.id.0)
        .fetch_all(pool)
        .await?;
    Ok(ids.into_iter().map(SessionId).collect())
}

#[tokio::test]
async fn signing_in_makes_a_session_and_lists_the_workspaces() -> Result<()> {
    let (test_db, world, db) = world().await?;
    with_password(test_db.pool(), &world.both).await?;
    let secret = SecretHash::of("new secret");
    let long = "é".repeat(500);
    let session = NewSession {
        user_agent: Some(&long),
        ..new_session(&secret)
    };
    let me = db.start_session(world.both.id, HASH, session).await?;
    assert_eq!(me.user_id, world.both.id);
    let slugs: Vec<&str> = me.workspaces.iter().map(|w| w.slug.as_str()).collect();
    assert_eq!(slugs, ["a", "b"]);

    let found = db
        .principal_by_session(&secret, ClientInfo::default())
        .await?;
    let found = found.context("signed in")?;
    assert_eq!(db.me(&found).await?, me);
    let stored: (String, i32, bool) = sqlx::query_as(
        "SELECT host(ip), char_length(user_agent),
                expires_at BETWEEN now() + interval '179 days' AND now() + interval '180 days'
           FROM sessions WHERE id = $1",
    )
    .bind(found.session_id().0)
    .fetch_one(test_db.pool())
    .await?;
    assert_eq!(stored, ("192.0.2.1".to_owned(), 400, true));
    test_db.close().await
}

/// Between checking a password and storing the session, the account changes in another
/// transaction. The sign-in has to wait for it, and then see it.
#[tokio::test]
async fn a_sign_in_does_not_outlive_a_reset_or_a_disabled_account() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let changes = [
        (
            &world.a.owner,
            "UPDATE users SET password_hash = 'other' WHERE id = $1",
        ),
        (
            &world.a.admin,
            "UPDATE users SET password_hash = NULL WHERE id = $1",
        ),
        (
            &world.a.member,
            "UPDATE users SET disabled_at = now() WHERE id = $1",
        ),
    ];
    for (actor, change) in changes {
        with_password(test_db.pool(), actor).await?;
        let mut other = test_db.pool().begin().await?;
        sqlx::query(change)
            .bind(actor.id.0)
            .execute(&mut *other)
            .await?;

        let mut signing_in = JoinSet::new();
        signing_in.spawn({
            let (db, user) = (db.clone(), actor.id);
            async move {
                let secret = SecretHash::of(change);
                db.start_session(user, HASH, new_session(&secret)).await
            }
        });
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(
            signing_in.try_join_next().is_none(),
            "it did not wait: {change}"
        );
        other.commit().await?;
        let refused = signing_in.join_next().await.context("no task")??;
        assert_eq!(
            code(refused),
            Some(ApiErrorCode::InvalidCredentials),
            "{change}"
        );
        assert_eq!(sessions_of(test_db.pool(), actor).await?, [actor.session]);
    }
    test_db.close().await
}

#[tokio::test]
async fn a_wrong_hash_or_an_account_without_a_password_cannot_sign_in() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let secret = SecretHash::of("new secret");
    let forget = "UPDATE users SET password_hash = NULL WHERE id = $1";
    run(test_db.pool(), forget, &world.outsider).await?;
    let no_password = db
        .start_session(world.outsider.id, "", new_session(&secret))
        .await;
    assert_eq!(code(no_password), Some(ApiErrorCode::InvalidCredentials));
    with_password(test_db.pool(), &world.outsider).await?;
    let wrong = db
        .start_session(world.outsider.id, "x", new_session(&secret))
        .await;
    assert_eq!(code(wrong), Some(ApiErrorCode::InvalidCredentials));
    assert_eq!(
        sessions_of(test_db.pool(), &world.outsider).await?,
        [world.outsider.session]
    );
    test_db.close().await
}
