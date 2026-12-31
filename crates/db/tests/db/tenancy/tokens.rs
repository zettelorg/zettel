//! API tokens.

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, ApiTokenId, ApiTokenSecret, McpWrites, NewApiToken, SpaceId, TokenLifetime,
    TokenName, TokenReach, TokenScope, WorkspaceRole,
};
use zettel_db::{Channel, Committed, Credential, SecretHash, WorkspaceSignal};
use zettel_test_support::fixtures::PageWorld;

use super::{DISABLE, ENABLE, EVERYWHERE, announced, code, log};
use crate::support::{run, scope, world};

fn new(name: &str, scope: TokenScope) -> Result<NewApiToken> {
    Ok(NewApiToken {
        name: TokenName::try_from(name.to_owned())?,
        scope,
        reach: EVERYWHERE,
        lifetime: TokenLifetime::Week,
    })
}

fn secret(n: u8) -> ApiTokenSecret {
    ApiTokenSecret::from_bytes(&[n; 32])
}

#[tokio::test]
async fn a_token_works_until_its_owner_revokes_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let made = db
        .create_api_token(&member, &new("Backup", TokenScope::Write)?, &secret(1))
        .await?;
    assert_eq!(
        (made.name.as_str(), made.scope),
        ("Backup", TokenScope::Write)
    );
    assert_eq!(made.last_four, secret(1).last_four());
    assert_eq!(made.last_used_at, None);
    let listed = db.api_tokens(&member).await?;
    let ids: Vec<_> = listed.iter().map(|token| token.id).collect();
    assert_eq!(
        (ids, &listed[0]),
        (vec![made.id, world.a.token], &made),
        "newest first"
    );
    let days: i32 = sqlx::query_scalar(
        "SELECT extract(day FROM expires_at - created_at)::int FROM api_tokens WHERE id = $1",
    )
    .bind(made.id.0)
    .fetch_one(test_db.pool())
    .await?;
    assert_eq!(days, 7);

    let hash = SecretHash::of(&secret(1));
    let program = db
        .principal_by_token(&hash, Channel::Rest)
        .await?
        .context("not valid")?;
    assert_eq!(program.user_id(), world.a.member.id);
    let Credential::Token {
        id,
        workspace_id,
        power,
        ..
    } = program.credential()
    else {
        anyhow::bail!("not a token");
    };
    assert_eq!(
        (*id, *workspace_id, power.scope()),
        (made.id, world.a.id, TokenScope::Write)
    );

    let mut signals = db.signals();
    db.revoke_api_token(&member, made.id).await?;
    assert!(db.principal_by_token(&hash, Channel::Rest).await?.is_none());
    let ended = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::TokenEnded(made.id)],
    };
    assert_eq!(announced(&mut signals), [ended]);
    let again = db.revoke_api_token(&member, made.id).await;
    assert_eq!(code(again), Some(ApiErrorCode::NotFound));
    let lines = log(&test_db, world.a.id).await?;
    assert_eq!(lines, ["token_created write", "token_revoked"]);
    test_db.close().await
}

#[tokio::test]
async fn nobody_sees_or_revokes_the_token_of_another() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for actor in [&world.a.owner, &world.a.guest] {
        let other = scope(&db, actor, world.a.id).await?;
        assert!(db.api_tokens(&other).await?.is_empty());
        for id in [world.a.token, world.b.token, ApiTokenId::generate()] {
            let refused = db.revoke_api_token(&other, id).await;
            assert_eq!(code(refused), Some(ApiErrorCode::NotFound));
        }
    }
    let own = scope(&db, &world.a.member, world.a.id).await?;
    assert_eq!(db.api_tokens(&own).await?.len(), 1);
    assert!(log(&test_db, world.a.id).await?.is_empty());
    test_db.close().await
}

#[tokio::test]
async fn an_admin_token_takes_an_admin_and_any_token_a_member() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let forbidden = Some(ApiErrorCode::Forbidden);
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let admin = new("Admin", TokenScope::Admin)?;
    let refused = db.create_api_token(&member, &admin, &secret(1)).await;
    assert_eq!(code(refused), forbidden);
    let able = scope(&db, &world.a.admin, world.a.id).await?;
    db.create_api_token(&able, &admin, &secret(1)).await?;

    // Someone who became a guest keeps what they need to clean up.
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let role = WorkspaceRole::Guest;
    db.change_role(&owner, world.a.member.id, role).await?;
    let read = new("Read", TokenScope::Read)?;
    let refused = db.create_api_token(&member, &read, &secret(2)).await;
    assert_eq!(code(refused), forbidden, "the role is the one of now");
    let guest = scope(&db, &world.a.member, world.a.id).await?;
    let own = db.api_tokens(&guest).await?;
    db.revoke_api_token(&guest, own[0].id).await?;
    assert!(db.api_tokens(&guest).await?.is_empty());
    test_db.close().await
}

#[tokio::test]
async fn a_token_is_worth_what_its_owner_is() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let all = new("All", TokenScope::Admin)?;
    db.create_api_token(&admin, &all, &secret(1)).await?;
    let hash = SecretHash::of(&secret(1));

    run(test_db.pool(), DISABLE, &world.a.admin).await?;
    assert!(
        db.principal_by_token(&hash, Channel::Rest).await?.is_none(),
        "disabled"
    );
    run(test_db.pool(), ENABLE, &world.a.admin).await?;
    let program = db
        .principal_by_token(&hash, Channel::Rest)
        .await?
        .context("enabled")?;

    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let role = WorkspaceRole::Member;
    db.change_role(&owner, world.a.admin.id, role).await?;
    let demoted = db.enter(&program, world.a.id).await?;
    let refused = db.invites(&demoted).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden), "demoted");

    db.remove_member(&owner, world.a.admin.id).await?;
    assert!(
        db.principal_by_token(&hash, Channel::Rest).await?.is_none(),
        "removed"
    );
    test_db.close().await
}

fn with_reach(name: &str, scope: TokenScope, reach: TokenReach) -> Result<NewApiToken> {
    Ok(NewApiToken {
        reach,
        ..new(name, scope)?
    })
}

#[tokio::test]
async fn a_token_goes_as_far_as_was_asked_for_and_no_other_pair_exists() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let space_id = pages.team.id;
    let mut made = Vec::new();
    for reach in [TokenReach::Space { space_id }, EVERYWHERE] {
        for scope in TokenScope::ALL {
            let n = u8::try_from(made.len())?;
            let new = with_reach("Script", *scope, reach)?;
            let token = db.create_api_token(&owner, &new, &secret(n)).await;
            if !reach.fits(*scope) {
                assert_eq!(code(token), Some(ApiErrorCode::BadRequest), "{new:?}");
                continue;
            }
            let token = token?;
            assert_eq!((token.scope, token.reach), (*scope, reach));
            made.insert(0, token);
        }
    }
    assert_eq!(made.len(), 6);
    let mcp = Some(McpWrites::Refused);
    for scope in TokenScope::ALL {
        let new = with_reach("Script", *scope, TokenReach::Workspace { mcp })?;
        let token = db.create_api_token(&owner, &new, &secret(9)).await;
        if *scope == TokenScope::Read {
            made.insert(0, token?);
        } else {
            let said = token.as_ref().err().map(ToString::to_string);
            assert!(said.is_some_and(|it| it.contains("only read has the scope `read`")));
            assert_eq!(code(token), Some(ApiErrorCode::BadRequest), "{scope:?}");
        }
    }
    assert_eq!(db.api_tokens(&owner).await?, made, "newest first");
    test_db.close().await
}

#[tokio::test]
async fn a_token_is_made_only_for_a_space_that_its_owner_can_open() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = PageWorld::create(&test_db, &world.a).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let both = scope(&db, &world.both, world.a.id).await?;
    // The member opens a page in `closed`, but not the space.
    for (who, space_id) in [
        (&member, a.closed.id),
        (&member, a.empty.id),
        (&member, b.team.id),
        (&both, b.team.id),
        (&both, a.private.id),
        (&member, SpaceId::generate()),
    ] {
        let new = with_reach("Script", TokenScope::Read, TokenReach::Space { space_id })?;
        let refused = db.create_api_token(who, &new, &secret(1)).await;
        let message = refused.as_ref().err().map(ToString::to_string);
        assert_eq!(message.as_deref(), Some("no such space"));
        assert_eq!(code(refused), Some(ApiErrorCode::NotFound));
    }
    assert!(log(&test_db, world.a.id).await?.is_empty());
    let space_id = a.private.id;
    let new = with_reach("Script", TokenScope::Write, TokenReach::Space { space_id })?;
    db.create_api_token(&member, &new, &secret(1)).await?;
    // Admins read the log, and the name of a private space is not for them.
    let lines = log(&test_db, world.a.id).await?;
    assert_eq!(lines, ["token_created write"]);
    test_db.close().await
}

#[tokio::test]
async fn a_token_ends_with_its_space_and_never_becomes_one_for_everything() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    for (n, space_id) in [(1, pages.empty.id), (2, pages.team.id)] {
        let new = with_reach("Script", TokenScope::Read, TokenReach::Space { space_id })?;
        db.create_api_token(&owner, &new, &secret(n)).await?;
    }
    db.create_api_token(&owner, &new("All", TokenScope::Read)?, &secret(3))
        .await?;
    sqlx::query("DELETE FROM spaces WHERE id = $1")
        .bind(pages.empty.id.0)
        .execute(test_db.pool())
        .await?;
    for (n, lives) in [(1, false), (2, true), (3, true)] {
        let hash = SecretHash::of(&secret(n));
        let found = db.principal_by_token(&hash, Channel::Rest).await?;
        assert_eq!(found.is_some(), lives, "token {n}");
    }
    test_db.close().await
}
