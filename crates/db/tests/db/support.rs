//! What most tests here start with.

use std::time::Duration;

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use zettel_api::{
    ApiErrorCode, ApiTokenSecret, DuplicatedPage, PageId, SubpageCopy, TokenScope, WorkspaceId,
};
use zettel_db::tree::CopiedText;
use zettel_db::{
    Channel, ClientInfo, Db, DbError, Principal, Refusal, Scope, SecretHash, SessionPrincipal,
    SessionSecret,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture, World};

/// Two workspaces, and the handle under test.
pub(crate) async fn world() -> Result<(TestDb, World, Db)> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let db = handle(&test_db);
    Ok((test_db, world, db))
}

pub(crate) fn handle(db: &TestDb) -> Db {
    Db::from_pool(db.pool().clone())
}

pub(crate) fn session_hash(actor: &Actor) -> Result<SecretHash<SessionSecret>> {
    let secret = SessionSecret::parse(&actor.session_token).context("not a session secret")?;
    Ok(SecretHash::of(&secret))
}

/// The actor at a browser, or `None` if their session is not valid.
pub(crate) async fn session(db: &Db, actor: &Actor) -> Result<Option<SessionPrincipal>> {
    let secret = session_hash(actor)?;
    Ok(db
        .principal_by_session(&secret, ClientInfo::default())
        .await?)
}

pub(crate) async fn principal(db: &Db, actor: &Actor) -> Result<Principal> {
    Ok(session(db, actor).await?.context("not signed in")?.into())
}

/// The actor at a browser, in a workspace they are a member of.
pub(crate) async fn scope(db: &Db, actor: &Actor, workspace: WorkspaceId) -> Result<Scope> {
    Ok(db.enter(&principal(db, actor).await?, workspace).await?)
}

/// Why something was refused; `None` if it was not, or failed in another way.
pub(crate) fn refused_as<T>(result: Result<T, DbError>) -> Option<ApiErrorCode> {
    match result {
        Err(DbError::Refused(refusal)) => Some(refusal.code),
        Ok(_)
        | Err(
            DbError::Constraint { .. }
            | DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Internal(_),
        ) => None,
    }
}

/// Waits until `done` says yes, for what is written after an answer.
pub(crate) async fn eventually(done: impl AsyncFn() -> Result<bool>) -> Result<()> {
    for _ in 0..200 {
        if done().await? {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    anyhow::bail!("it did not happen within 5 seconds")
}

/// Runs a statement about one person, which has to change one row.
pub(crate) async fn run(pool: &PgPool, sql: &'static str, actor: &Actor) -> Result<()> {
    let done = sqlx::query(sql).bind(actor.id.0).execute(pool).await?;
    assert_eq!(done.rows_affected(), 1, "{sql}");
    Ok(())
}

/// How something was refused. Fails if it was not.
pub(crate) fn refusal<T: std::fmt::Debug>(result: Result<T, DbError>) -> Result<Refusal> {
    match result {
        Err(DbError::Refused(refusal)) => Ok(refusal),
        other => anyhow::bail!("not refused: {other:?}"),
    }
}

/// Whoever holds the API token with this secret.
pub(crate) async fn token_holder(db: &Db, secret: String) -> Result<Principal> {
    let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
    let token = db.principal_by_token(&secret, Channel::Rest).await?;
    token.context("not a valid token")
}

/// The same in a workspace.
pub(crate) async fn program(db: &Db, workspace: &Fixture, secret: String) -> Result<Scope> {
    let token = token_holder(db, secret).await?;
    Ok(db.enter(&token, workspace.id).await?)
}

/// `actor` through an API token.
pub(crate) async fn token_scope(
    test_db: &TestDb,
    db: &Db,
    fixture: &Fixture,
    actor: &Actor,
    scope: TokenScope,
) -> Result<Scope> {
    let secret = fixture.api_token(test_db, actor, scope).await?;
    program(db, fixture, secret).await
}

/// Copies pages as the server does, but for what is on them: nothing may be.
pub(crate) async fn copy_pages(
    db: &Db,
    scope: &Scope,
    page: PageId,
    subpages: SubpageCopy,
) -> Result<DuplicatedPage, DbError> {
    let plan = db.plan_copy(scope, page, subpages).await?;
    let nothing = CopiedText::default();
    let copied = db.duplicate_page(scope, &plan, None, &nothing);
    copied.await?.ok_or(Refusal::SOURCES_CHANGE.into())
}
