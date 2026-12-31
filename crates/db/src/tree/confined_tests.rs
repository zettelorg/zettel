//! What a token for one space finds under the lock, where it would write.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, ApiTokenSecret, PageId, ParentRef, SpaceId, TokenScope};
use zettel_test_support::fixtures::PageWorld;

use crate::write::tests::world;
use crate::{Authority, Channel, DbError, Refusal, SecretHash};

fn refusal<T>(result: Result<T, DbError>) -> Option<Refusal> {
    match result {
        Err(DbError::Refused(refusal) | DbError::RefusedNamed { refusal, .. }) => Some(refusal),
        Ok(_)
        | Err(
            DbError::Constraint { .. }
            | DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Internal(_),
        ) => None,
    }
}

/// The person has full access to all of it.
#[tokio::test]
async fn a_confined_token_puts_pages_where_only_readers_of_the_space_are() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    sqlx::query(
        "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
         SELECT workspace_id, id, $2, 40 FROM access_lists WHERE workspace_id = $1",
    )
    .bind(world.a.id.0)
    .bind(world.both.id.0)
    .execute(test_db.pool())
    .await?;
    let secret = world
        .a
        .space_token(&test_db, &world.both, TokenScope::Write, pages.team.id)
        .await?;
    let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
    let program = db.principal_by_token(&secret, Channel::Rest).await?;
    let scope = db.enter(&program.context("valid")?, world.a.id).await?;
    let mut tx = db.write_in(&scope).await?;

    let edit = AccessLevel::Edit;
    let page = |page_id: PageId| ParentRef::Page { page_id };
    let space = |space_id: SpaceId| ParentRef::Space { space_id };
    for good in [space(pages.team.id), page(pages.root), page(pages.child)] {
        let place = tx.container(good, edit).await?;
        assert_eq!((place.space_id(), place.level()), (pages.team.id, edit));
    }
    for (elsewhere, why) in [
        (page(pages.extended), Refusal::LEVEL_TOO_LOW),
        (page(pages.restricted), Refusal::NO_PAGE),
        (page(pages.shared), Refusal::NO_PAGE),
        (page(pages.diary), Refusal::NO_PAGE),
        (space(pages.closed.id), Refusal::NO_SPACE),
        (space(pages.private.id), Refusal::NO_SPACE),
    ] {
        let refused = tx.container(elsewhere, edit).await;
        assert_eq!(refusal(refused), Some(why), "{elsewhere:?}");
    }
    // It can still read there, and nobody has full access through it, whatever the person has: they are told that it is the
    // token.
    tx.live_page(pages.extended, AccessLevel::View).await?;
    let full = tx.live_page(pages.root, AccessLevel::Full).await;
    let too_small = Authority::Token(TokenScope::Write).reaches_there(AccessLevel::Full);
    assert_eq!(refusal(full), too_small.err());
    drop(tx);
    test_db.close().await
}
