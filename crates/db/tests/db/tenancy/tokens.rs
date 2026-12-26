//! API tokens.

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, ApiTokenId, ApiTokenSecret, NewApiToken, TokenLifetime, TokenName, TokenScope,
    WorkspaceRole,
};
use zettel_db::{Committed, Credential, SecretHash, WorkspaceSignal};

use super::{DISABLE, ENABLE, announced, code, log};
use crate::support::{run, scope, world};

fn new(name: &str, scope: TokenScope) -> Result<NewApiToken> {
    Ok(NewApiToken {
        name: TokenName::try_from(name.to_owned())?,
        scope,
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
    let program = db.principal_by_token(&hash).await?.context("not valid")?;
    assert_eq!(program.user_id(), world.a.member.id);
    let Credential::Token {
        id,
        workspace_id,
        scope,
    } = program.credential()
    else {
        anyhow::bail!("not a token");
    };
    assert_eq!(
        (*id, *workspace_id, *scope),
        (made.id, world.a.id, TokenScope::Write)
    );

    let mut signals = db.signals();
    db.revoke_api_token(&member, made.id).await?;
    assert!(db.principal_by_token(&hash).await?.is_none());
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
    assert!(db.principal_by_token(&hash).await?.is_none(), "disabled");
    run(test_db.pool(), ENABLE, &world.a.admin).await?;
    let program = db.principal_by_token(&hash).await?.context("enabled")?;

    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let role = WorkspaceRole::Member;
    db.change_role(&owner, world.a.admin.id, role).await?;
    let demoted = db.enter(&program, world.a.id).await?;
    let refused = db.invites(&demoted).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden), "demoted");

    db.remove_member(&owner, world.a.admin.id).await?;
    assert!(db.principal_by_token(&hash).await?.is_none(), "removed");
    test_db.close().await
}
