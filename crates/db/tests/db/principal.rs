//! Which credentials let somebody in, and into what.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use zettel_api::{
    AccessLevel, ApiErrorCode, ApiTokenSecret, McpWrites, PageId, TokenPower, TokenReach,
    TokenScope, TokenVia, WorkspaceId, WorkspaceName, WorkspaceRole,
};
use zettel_db::{
    Authority, Channel, ClientInfo, Credential, Db, Principal, Reach, Refusal, SecretHash,
};
use zettel_test_support::fixtures::PageWorld;

use crate::support::{eventually, principal, refused_as, run, scope, session, session_hash, world};

async fn token(db: &Db, secret: &str) -> Result<Option<Principal>> {
    let secret = ApiTokenSecret::try_from(secret.to_owned())?;
    Ok(db
        .principal_by_token(&SecretHash::of(&secret), Channel::Rest)
        .await?)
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

    run(
        test_db.pool(),
        "UPDATE sessions SET token_sha256 = sha256('other') WHERE user_id = $1",
        &world.a.owner,
    )
    .await?;
    assert!(session(&db, &world.a.owner).await?.is_none());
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
    let secret = session_hash(owner)?;
    let read = async |pool: &PgPool| {
        let row: (bool, Option<String>, Option<String>, i64) = sqlx::query_as(
            "SELECT last_seen_at > now() - interval '1 minute', host(ip), user_agent,
                    xmin::text::bigint
               FROM sessions WHERE id = $1",
        )
        .bind(owner.session.0)
        .fetch_one(pool)
        .await?;
        anyhow::Ok(row)
    };
    let seen = || read(test_db.pool());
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
    eventually(async || Ok(seen().await?.0)).await?;
    let used = seen().await?;
    assert_eq!(
        (used.0, used.1.as_deref(), used.2.as_deref()),
        (true, Some("2001:db8::1"), Some("two"))
    );
    db.principal_by_session(&secret, from("192.0.2.3", "three"))
        .await?;
    // Whatever is still being written is written before this returns.
    db.close().await;
    let pool = PgPool::connect(&test_db.url()).await?;
    assert_eq!(read(&pool).await?, used, "it was written again");
    pool.close().await;
    test_db.close().await
}

/// Whoever is waiting for an answer does not wait for this note, whatever keeps it.
#[tokio::test]
async fn a_lookup_answers_while_its_last_use_cannot_be_written() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let secret = world
        .a
        .api_token(&test_db, &world.a.owner, TokenScope::Read)
        .await?;
    let stale = "UPDATE sessions SET last_seen_at = now() - interval '1 hour'";
    test_db.run(stale, &[]).await?;

    let mut lock = pool.begin().await?;
    sqlx::raw_sql("LOCK TABLE sessions, api_tokens IN SHARE MODE")
        .execute(&mut *lock)
        .await?;
    let lookups = async {
        for _ in 0..20 {
            for actor in [&world.a.owner, &world.a.member, &world.a.guest, &world.both] {
                assert!(session(&db, actor).await?.is_some());
            }
            assert!(token(&db, &secret).await?.is_some());
        }
        anyhow::Ok(())
    };
    tokio::time::timeout(Duration::from_secs(4), lookups).await??;
    lock.rollback().await?;

    let fresh = "SELECT id::text FROM sessions WHERE last_seen_at > now() - interval '1 minute'";
    eventually(async || Ok(test_db.texts(fresh, &[]).await?.len() == 4)).await?;
    let used = "SELECT id::text FROM api_tokens WHERE last_used_at IS NOT NULL";
    eventually(async || Ok(test_db.texts(used, &[]).await?.len() == 1)).await?;
    test_db.close().await
}

/// The note waits for the transaction in which the credential ends, and then finds nothing to write
/// to. A session that was not used for 30 days would even come back to life.
#[tokio::test]
async fn a_late_note_does_not_touch_a_credential_that_has_ended() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let secret = a.api_token(&test_db, &a.owner, TokenScope::Read).await?;
    let stale = "UPDATE sessions SET last_seen_at = now() - interval '1 hour'";
    test_db.run(stale, &[]).await?;

    let mut ending = test_db.pool().begin().await?;
    for (actor, end) in [
        (
            &a.admin,
            "UPDATE sessions SET last_seen_at = now() - interval '30 days' WHERE user_id = $1",
        ),
        (
            &a.member,
            "UPDATE sessions SET expires_at = now() WHERE user_id = $1",
        ),
        (
            &a.guest,
            "UPDATE users SET disabled_at = now() WHERE id = $1",
        ),
        (
            &a.owner,
            "UPDATE api_tokens SET expires_at = now() WHERE user_id = $1",
        ),
    ] {
        sqlx::query(end)
            .bind(actor.id.0)
            .execute(&mut *ending)
            .await?;
    }
    sqlx::raw_sql("LOCK TABLE sessions, api_tokens IN SHARE MODE")
        .execute(&mut *ending)
        .await?;
    for actor in [&a.admin, &a.member, &a.guest] {
        assert!(session(&db, actor).await?.is_some(), "not ended yet");
    }
    assert!(token(&db, &secret).await?.is_some(), "not ended yet");
    ending.commit().await?;

    // Waits until the last note is written, or found to have no place.
    db.close().await;
    let pool = PgPool::connect(&test_db.url()).await?;
    let touched: Vec<String> = sqlx::query_scalar(
        "SELECT 'session' FROM sessions WHERE last_seen_at > now() - interval '1 minute'
            AND user_id = ANY($1)
         UNION ALL SELECT 'token' FROM api_tokens WHERE last_used_at IS NOT NULL",
    )
    .bind([a.admin.id.0, a.member.id.0, a.guest.id.0].as_slice())
    .fetch_all(&pool)
    .await?;
    assert_eq!(touched, [""; 0]);
    pool.close().await;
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
        power,
        ..
    } = found.credential()
    else {
        anyhow::bail!("not a token: {found:?}");
    };
    assert_eq!((*workspace_id, power.scope()), (a.id, TokenScope::Write));
    let used = "SELECT id::text FROM api_tokens WHERE last_used_at IS NOT NULL";
    eventually(async || Ok(test_db.texts(used, &[]).await?.len() == 1)).await?;
    assert!(db.revalidate(&found).await?.is_some());

    let unknown = ApiTokenSecret::from_bytes(&[0; 32]);
    assert!(token(&db, unknown.expose()).await?.is_none());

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
        assert_eq!((scope.shown_role(), scope.user_id()), (role, actor.id));
        assert_eq!(
            (scope.ceiling(), scope.authority()),
            (AccessLevel::Full, Authority::Session)
        );
    }
    let nowhere = db
        .enter(
            &principal(&db, &world.a.owner).await?,
            WorkspaceId::generate(),
        )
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
        assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    }
    test_db.close().await
}

/// For what goes on for a while, such as a download: whoever was let in is looked at again as they are now.
#[tokio::test]
async fn whoever_enters_again_is_who_they_are_now() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let again = db.enter_again(&member).await?;
    assert_eq!(again.shown_role(), WorkspaceRole::Member);
    let demote = "UPDATE memberships SET role = 'guest' WHERE user_id = $1";
    run(test_db.pool(), demote, &world.a.member).await?;
    let again = db.enter_again(&member).await?;
    assert_eq!(again.shown_role(), WorkspaceRole::Guest);
    assert_eq!(again.user_id(), member.user_id());
    let remove = "DELETE FROM memberships WHERE user_id = $1";
    run(test_db.pool(), remove, &world.a.member).await?;
    let gone = refused_as(db.enter_again(&member).await);
    assert_eq!(gone, Some(ApiErrorCode::NotFound));
    // A session that has ended is told to sign in, wherever its account is.
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let end = "DELETE FROM sessions WHERE user_id = $1";
    run(test_db.pool(), end, &world.a.admin).await?;
    let ended = refused_as(db.enter_again(&admin).await);
    assert_eq!(ended, Some(ApiErrorCode::Unauthenticated));
    test_db.close().await
}

/// The person is an owner of both workspaces; the token is for one of them.
#[tokio::test]
async fn a_token_enters_only_its_own_workspace() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for (scope, ceiling) in [
        (TokenScope::Read, AccessLevel::View),
        (TokenScope::Write, AccessLevel::Edit),
        (TokenScope::Full, AccessLevel::Full),
        (TokenScope::Admin, AccessLevel::Full),
    ] {
        let secret = world.a.api_token(&test_db, &world.both, scope).await?;
        let program = token(&db, &secret).await?.context("valid")?;
        let inside = db.enter(&program, world.a.id).await?;
        assert_eq!(
            (inside.ceiling(), inside.authority()),
            (ceiling, Authority::Token(scope))
        );
        assert_eq!(
            inside.may_share().is_ok(),
            ceiling == AccessLevel::Full,
            "{scope:?}"
        );
        let elsewhere = db.enter(&program, world.b.id).await;
        assert_eq!(refused_as(elsewhere), Some(ApiErrorCode::NotFound));
    }
    test_db.close().await
}

/// How far a token goes is part of the scope, so nothing further down has to remember to ask.
#[tokio::test]
async fn a_token_does_not_do_more_than_its_scope_for_an_owner() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let name = WorkspaceName::try_from("New".to_owned())?;
    for (scope, write, manage) in [
        (TokenScope::Read, false, false),
        (TokenScope::Write, true, false),
        (TokenScope::Full, true, false),
        (TokenScope::Admin, true, true),
    ] {
        let secret = world.a.api_token(&test_db, &world.a.owner, scope).await?;
        let program = token(&db, &secret).await?.context("valid")?;
        let program = db.enter(&program, world.a.id).await?;
        assert_eq!(program.authority(), Authority::Token(scope));
        assert_eq!(program.shown_role(), WorkspaceRole::Owner);
        let acts_as = if manage {
            WorkspaceRole::Admin
        } else {
            WorkspaceRole::Member
        };
        assert_eq!(program.acting_role(), acts_as, "{scope:?}");
        assert!(program.require(WorkspaceRole::Member).is_ok());
        assert_eq!(
            program.require(WorkspaceRole::Admin).is_ok(),
            manage,
            "{scope:?}"
        );
        assert_eq!(
            program.require(WorkspaceRole::Owner),
            Err(Refusal::TAKES_A_PERSON),
            "what only owners do takes a person"
        );
        let renamed = db.rename_workspace(&program, &name).await;
        assert_eq!(renamed.is_ok(), write && manage, "{scope:?}: {renamed:?}");
    }
    let person = self::scope(&db, &world.a.owner, world.a.id).await?;
    assert!(person.require(WorkspaceRole::Owner).is_ok());
    let guest = self::scope(&db, &world.a.guest, world.a.id).await?;
    assert_eq!(
        guest.require(WorkspaceRole::Member),
        Err(Refusal::ROLE_TOO_LOW)
    );
    test_db.close().await
}

/// A token whose owner was asked whether AI clients may write with it, and did not agree. Those only read with it, as ever,
/// whatever its scope, and every other program does what the scope says.
#[tokio::test]
async fn a_token_that_was_refused_to_ai_clients_only_reads_for_them() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let held = "UPDATE api_tokens SET mcp_writes_everywhere = FALSE
                 WHERE user_id = $1 AND mcp_writes_everywhere";
    let refused = TokenReach::Workspace {
        mcp: Some(McpWrites::Refused),
    };
    for scope in [TokenScope::Write, TokenScope::Full, TokenScope::Admin] {
        let secret = a.api_token(&test_db, &a.owner, scope).await?;
        run(test_db.pool(), held, &a.owner).await?;
        let hash = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
        for (channel, authority) in [
            (Channel::Rest, Authority::Token(scope)),
            (Channel::Mcp, Authority::HeldToReading),
        ] {
            let found = db.principal_by_token(&hash, channel).await?;
            let found = found.context("valid")?;
            let again = db.revalidate(&found).await?.context("still valid")?;
            for principal in [found, again] {
                let inside = db.enter(&principal, a.id).await?;
                assert_eq!(inside.authority(), authority, "{scope:?} {channel:?}");
                let told = db.current_token(&principal).await?.token;
                assert_eq!((told.scope, told.reach), (scope, refused));
            }
        }
    }
    let held = Authority::HeldToReading;
    assert_eq!(held.reaches(TokenScope::Read), Ok(()));
    for needs in [TokenScope::Write, TokenScope::Full, TokenScope::Admin] {
        assert_eq!(held.reaches(needs), Err(Refusal::HELD_TO_READING));
    }
    assert_eq!(held.is_a_person(), Err(Refusal::TAKES_A_PERSON));
    test_db.close().await
}

/// What goes on for long asks with every page who its reader is by now, and whether what they came in with is
/// good still: one question, which gives the page only to somebody who is let in.
#[tokio::test]
async fn whoever_comes_to_the_next_page_is_asked_what_they_came_in_with() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let member = scope(&db, &a.member, a.id).await?;
    let (now, page) = db.enter_again_at(&member, pages.root).await?;
    assert_eq!(now.shown_role(), WorkspaceRole::Member);
    assert_eq!(page.map(|page| page.page_id()), Some(pages.root));
    // A page that is not theirs, and one that is nowhere, are no page, and they are who they were.
    for hidden in [pages.orphaned, PageId::generate()] {
        let (now, page) = db.enter_again_at(&member, hidden).await?;
        assert_eq!(now.shown_role(), WorkspaceRole::Member);
        assert!(page.is_none(), "{page:?}");
    }
    let demote = "UPDATE memberships SET role = 'guest' WHERE user_id = $1";
    run(test_db.pool(), demote, &a.member).await?;
    let (now, _) = db.enter_again_at(&member, pages.root).await?;
    assert_eq!(now.shown_role(), WorkspaceRole::Guest);
    let remove = "DELETE FROM memberships WHERE user_id = $1";
    run(test_db.pool(), remove, &a.member).await?;
    let gone = refused_as(db.enter_again_at(&member, pages.root).await);
    assert_eq!(gone, Some(ApiErrorCode::NotFound));

    // A session that has ended gets no page, though its account could read it.
    let admin = scope(&db, &a.admin, a.id).await?;
    assert!(db.enter_again_at(&admin, pages.root).await?.1.is_some());
    let end = "DELETE FROM sessions WHERE user_id = $1";
    run(test_db.pool(), end, &a.admin).await?;
    let ended = refused_as(db.enter_again_at(&admin, pages.root).await);
    assert_eq!(ended, Some(ApiErrorCode::Unauthenticated));

    // A token that was revoked, or whose owner was disabled, gets none either.
    for end in [
        "DELETE FROM api_tokens WHERE user_id = $1",
        "UPDATE users SET disabled_at = now() WHERE id = $1",
    ] {
        let secret = a.api_token(&test_db, &a.owner, TokenScope::Read).await?;
        let program = token(&db, &secret).await?.context("no such token")?;
        let program = db.enter(&program, a.id).await?;
        assert!(db.enter_again_at(&program, pages.root).await?.1.is_some());
        run(test_db.pool(), end, &a.owner).await?;
        let ended = refused_as(db.enter_again_at(&program, pages.root).await);
        assert_eq!(ended, Some(ApiErrorCode::Unauthenticated), "{end}");
    }
    test_db.close().await
}

/// Its scope is what a token may do, and its space is where, whichever way it came.
#[tokio::test]
async fn what_a_token_may_do_is_its_scope_whichever_way_it_came() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let (a, team) = (&world.a, pages.team.id);
    for scope in TokenScope::ALL {
        for space in [None, Some(team)] {
            if space.is_some() && *scope > TokenScope::Write {
                continue;
            }
            let secret = match space {
                None => a.api_token(&test_db, &a.owner, *scope).await?,
                Some(space) => a.space_token(&test_db, &a.owner, *scope, space).await?,
            };
            let reach = space.map_or(Reach::Workspace, Reach::Space);
            let hash = SecretHash::of(&ApiTokenSecret::try_from(secret.clone())?);
            // The assistant shows the session of a person. No token is anybody on its way.
            let as_the_assistant = db.principal_by_token(&hash, Channel::Assistant).await?;
            assert!(as_the_assistant.is_none(), "{scope:?} {reach:?}");
            for (channel, via) in [
                (Channel::Rest, TokenVia::Rest),
                (Channel::Mcp, TokenVia::Mcp),
            ] {
                let what = format!("{scope:?} {reach:?} {channel:?}");
                let found = db.principal_by_token(&hash, channel).await?;
                let found = found.context("valid")?;
                // A connection that stays open is looked at in the same way.
                let again = db.revalidate(&found).await?.context("still valid")?;
                for principal in [found, again] {
                    let Credential::Token {
                        power,
                        space: goes,
                        via: by,
                        ..
                    } = principal.credential()
                    else {
                        anyhow::bail!("not a token");
                    };
                    let counts = TokenPower::OfScope(*scope);
                    assert_eq!((*power, *goes, *by), (counts, space, via), "{what}");
                    let inside = db.enter(&principal, a.id).await?;
                    assert_eq!(inside.authority(), Authority::Token(*scope), "{what}");
                    assert_eq!(inside.reach(), reach, "{what}");
                    assert_eq!(inside.is_confined(), reach != Reach::Workspace, "{what}");
                }
            }
        }
    }
    let person = self::scope(&db, &a.owner, a.id).await?;
    assert_eq!(
        (person.reach(), person.is_confined()),
        (Reach::Workspace, false)
    );
    test_db.close().await
}
