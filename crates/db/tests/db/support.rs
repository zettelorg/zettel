//! What most tests here start with.

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use zettel_api::{
    ApiErrorCode, ApiTokenSecret, DuplicatedPage, GroupEffect, GroupRule, InviteRole, PageId,
    SubpageCopy, TokenActivityId, TokenScope, UserId, WorkspaceId, WorkspaceSlug,
};
use zettel_db::sso::GroupRules;
use zettel_db::tree::CopiedText;
use zettel_db::{
    Channel, ClientInfo, Db, DbError, Principal, Refusal, Scope, SecretHash, SessionPrincipal,
    SessionSecret,
};
use zettel_test_support::fixtures::{Actor, Fixture, ISSUER, World};
use zettel_test_support::{TestDb, until};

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
        Err(DbError::Unmatched(unmatched)) => Some(unmatched.code),
        Ok(_)
        | Err(
            DbError::Constraint { .. }
            | DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Internal(_),
        ) => None,
    }
}

/// Rules for groups of the provider, written as in the settings: `family=a:member:follow *=b:guest`.
pub(crate) fn group_rules(list: &str) -> Result<Vec<GroupRule>> {
    let rule = |text: &str| {
        let (group, place) = text.split_once('=').context("no group")?;
        let mut words = place.split(':');
        let mut word = || words.next().context("a word is missing");
        anyhow::Ok(GroupRule {
            group: group.to_owned(),
            workspace: word()?.to_owned().try_into()?,
            role: InviteRole::try_from(word()?)?,
            effect: word().map_or(Ok(GroupEffect::Add), GroupEffect::try_from)?,
        })
    };
    list.split_whitespace().map(rule).collect()
}

/// Somebody signs in at the provider, and a rule for everyone lets them in: `a:member`. Returns the addresses that no
/// workspace has.
pub(crate) async fn by_a_rule(
    (test_db, db): (&TestDb, &Db),
    user: UserId,
    place: &str,
) -> Result<Vec<WorkspaceSlug>> {
    connect_everybody(test_db).await?;
    let rules = group_rules(&format!("*={place}"))?;
    Ok(db
        .follow_groups(user, joins(&rules), None)
        .await?
        .workspaces)
}

/// Connects every account that is there to somebody at the provider. Nobody else gets anything by a rule.
pub(crate) async fn connect_everybody(test_db: &TestDb) -> Result<()> {
    let sql = "INSERT INTO identities (issuer, subject, user_id)
               SELECT $1, 'subject-of-' || email, id FROM users ON CONFLICT DO NOTHING";
    test_db.run(sql, &[ISSUER]).await?;
    Ok(())
}

/// Without any that fill a group.
pub(crate) fn joins(rules: &[GroupRule]) -> GroupRules<'_> {
    GroupRules {
        issuer: ISSUER,
        workspaces: rules,
        groups: &[],
    }
}

/// Waits until `done` says yes, for what is written after an answer.
pub(crate) async fn eventually(done: impl AsyncFn() -> Result<bool>) -> Result<()> {
    until("what is written after an answer is there", done).await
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

/// A program of `actor` that writes, and that has begun this operation: there is one line about it, and no other.
pub(crate) async fn begun(
    test_db: &TestDb,
    db: &Db,
    (fixture, actor): (&Fixture, &Actor),
    operation: &str,
) -> Result<Scope> {
    let program = token_scope(test_db, db, fixture, actor, TokenScope::Write).await?;
    test_db.run("DELETE FROM token_activity", &[]).await?;
    let program = db.begin_activity(program, TokenActivityId::generate(), operation, None);
    Ok(program.await?)
}

/// What the one line says about what became of the operation of [`begun`].
pub(crate) async fn became(test_db: &TestDb) -> Result<String> {
    let line = "SELECT coalesce(outcome, 'open') FROM token_activity";
    let lines = test_db.texts(line, &[]).await?;
    let [Some(line)] = lines.as_slice() else {
        anyhow::bail!("not one line: {lines:?}");
    };
    Ok(line.clone())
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
