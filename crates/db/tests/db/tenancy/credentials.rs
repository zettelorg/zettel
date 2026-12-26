//! A write counts only while what it was asked with is valid. A request may wait half a minute for its
//! body and seconds for the lock, and meanwhile somebody signs out, gets disabled or resets their
//! password. Whichever comes first, the other waits for it and sees what it did.

use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, ApiTokenSecret, NewApiToken, TokenLifetime, TokenName, TokenScope, WorkspaceName,
};
use zettel_db::{Db, DbError, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

use super::{code, token_scope};
use crate::support::{handle, scope, world};

/// Long enough for a statement to reach a lock and wait for it.
const A_MOMENT: Duration = Duration::from_millis(150);
const PATIENCE: Duration = Duration::from_secs(4);

/// Statements about the account `$1`, in the order in which the server runs them.
type Ending = &'static [&'static str];

const SIGN_OUT: Ending = &["DELETE FROM sessions WHERE user_id = $1"];
const DISABLE: Ending = &[
    "UPDATE users SET disabled_at = now() WHERE id = $1",
    "DELETE FROM sessions WHERE user_id = $1",
];
const RESET: Ending = &[
    "UPDATE users SET password_hash = NULL WHERE id = $1",
    "DELETE FROM sessions WHERE user_id = $1",
    "DELETE FROM api_tokens WHERE user_id = $1",
];
/// With the lock that every write in a workspace takes, and revoking a token is one.
const REVOKE: Ending = &[
    "SELECT 1 FROM workspaces w JOIN memberships m ON m.workspace_id = w.id WHERE m.user_id = $1
        FOR NO KEY UPDATE OF w",
    "DELETE FROM api_tokens WHERE user_id = $1",
];

/// Ways to write in a workspace.
#[derive(Debug, Clone, Copy)]
enum Write {
    Rename,
    MakeToken,
}

impl Write {
    /// Returns why it was refused, and `None` if it was not. Any other failure is an error.
    async fn run(self, db: &Db, scope: &Scope) -> Result<Option<ApiErrorCode>> {
        let done = match self {
            Self::Rename => {
                let name = WorkspaceName::try_from("Renamed".to_owned())?;
                db.rename_workspace(scope, &name).await.map(drop)
            }
            Self::MakeToken => {
                let new = NewApiToken {
                    name: TokenName::try_from("Left behind".to_owned())?,
                    scope: TokenScope::Read,
                    lifetime: TokenLifetime::Year,
                };
                let secret = ApiTokenSecret::from_bytes(&[5; 32]);
                db.create_api_token(scope, &new, &secret).await.map(drop)
            }
        };
        match done {
            Err(broken @ (DbError::Unavailable(_) | DbError::Internal(_))) => Err(broken.into()),
            done => Ok(code(done)),
        }
    }
}

/// What the writes above leave behind.
async fn traces(db: &TestDb) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM workspaces WHERE name = 'Renamed')
              + (SELECT count(*) FROM api_tokens WHERE name = 'Left behind')
              + (SELECT count(*) FROM audit_log)",
    )
    .fetch_one(db.pool())
    .await?)
}

/// The owner of A at a browser, or through a token with every scope.
async fn owner(test_db: &TestDb, world: &World, by: By) -> Result<Scope> {
    let db = handle(test_db);
    match by {
        By::Browser => scope(&db, &world.a.owner, world.a.id).await,
        By::Token => token_scope(test_db, &db, &world.a, &world.a.owner, TokenScope::Admin).await,
    }
}

#[derive(Debug, Clone, Copy)]
enum By {
    Browser,
    Token,
}

const EVERY_ORDER: [(&str, Ending, By, Write); 7] = [
    ("sign out", SIGN_OUT, By::Browser, Write::Rename),
    ("disable", DISABLE, By::Browser, Write::Rename),
    ("disable", DISABLE, By::Browser, Write::MakeToken),
    ("reset", RESET, By::Browser, Write::MakeToken),
    ("disable", DISABLE, By::Token, Write::Rename),
    ("reset", RESET, By::Token, Write::Rename),
    ("revoke", REVOKE, By::Token, Write::Rename),
];

async fn end(tx: &mut sqlx::PgConnection, ending: Ending, actor: &Actor) -> Result<()> {
    for sql in ending {
        sqlx::query(*sql).bind(actor.id.0).execute(&mut *tx).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_write_that_comes_after_the_end_of_its_credential_is_refused() -> Result<()> {
    for (what, ending, by, write) in EVERY_ORDER {
        let (test_db, world, db) = world().await?;
        let scope = owner(&test_db, &world, by).await?;
        // Not committed yet, so the write cannot know how it ends.
        let mut tx = test_db.pool().begin().await?;
        end(&mut tx, ending, &world.a.owner).await?;
        let mut writing = JoinSet::new();
        writing.spawn(async move { write.run(&db, &scope).await });
        tokio::time::sleep(A_MOMENT).await;
        let early = writing.try_join_next();
        assert!(early.is_none(), "{what} {by:?}: it did not wait: {early:?}");
        tx.commit().await?;
        let refused = writing.join_next().await.context("no task")???;
        let signed_out = Some(ApiErrorCode::Unauthenticated);
        assert_eq!(refused, signed_out, "{what} {by:?} {write:?}");
        assert_eq!(traces(&test_db).await?, 0, "{what} {by:?} {write:?}");
        test_db.close().await?;
    }
    Ok(())
}

/// The write has done everything but its line in the log when the other one starts.
#[tokio::test]
async fn whatever_ends_a_credential_waits_for_its_write_and_sees_what_it_made() -> Result<()> {
    for (what, ending, by, write) in EVERY_ORDER {
        let (test_db, world, db) = world().await?;
        let scope = owner(&test_db, &world, by).await?;
        let mut block = test_db.pool().begin().await?;
        sqlx::query("LOCK TABLE audit_log IN SHARE MODE")
            .execute(&mut *block)
            .await?;
        let mut writing = JoinSet::new();
        writing.spawn(async move { write.run(&db, &scope).await });
        tokio::time::sleep(A_MOMENT).await;
        let mut ending_it = JoinSet::new();
        let (pool, actor) = (test_db.pool().clone(), world.a.owner.clone());
        ending_it.spawn(async move {
            let mut tx = pool.begin().await?;
            end(&mut tx, ending, &actor).await?;
            anyhow::Ok(tx.commit().await?)
        });
        tokio::time::sleep(A_MOMENT).await;
        assert!(writing.try_join_next().is_none(), "{what}: not held up");
        let early = ending_it.try_join_next();
        assert!(early.is_none(), "{what} {by:?}: it did not wait: {early:?}");
        block.commit().await?;
        let both = async {
            let refused = writing.join_next().await.context("no task")???;
            assert_eq!(refused, None, "{what} {by:?}");
            ending_it.join_next().await.context("no task")??
        };
        tokio::time::timeout(PATIENCE, both).await??;
        if ending == RESET {
            let left: i64 =
                sqlx::query_scalar("SELECT count(*) FROM api_tokens WHERE user_id = $1")
                    .bind(world.a.owner.id.0)
                    .fetch_one(test_db.pool())
                    .await?;
            assert_eq!(left, 0, "a token survived the reset");
        }
        test_db.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn an_expired_credential_and_a_disabled_account_write_nothing() -> Result<()> {
    for (by, sql) in [
        (
            By::Browser,
            "UPDATE sessions SET expires_at = now() WHERE user_id = $1",
        ),
        (
            By::Token,
            "UPDATE api_tokens SET expires_at = now() WHERE user_id = $1",
        ),
        (
            By::Browser,
            "UPDATE users SET disabled_at = now() WHERE id = $1",
        ),
        (
            By::Token,
            "UPDATE users SET disabled_at = now() WHERE id = $1",
        ),
    ] {
        let (test_db, world, db) = world().await?;
        let scope = owner(&test_db, &world, by).await?;
        crate::support::run(test_db.pool(), sql, &world.a.owner).await?;
        let refused = Write::Rename.run(&db, &scope).await?;
        assert_eq!(refused, Some(ApiErrorCode::Unauthenticated), "{sql}");
        assert_eq!(traces(&test_db).await?, 0);
        test_db.close().await?;
    }
    Ok(())
}

/// Noting when a session was last used is no change to wait for.
#[tokio::test]
async fn a_note_of_the_last_use_holds_no_write_up() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let scope = owner(&test_db, &world, By::Browser).await?;
    let mut note = test_db.pool().begin().await?;
    sqlx::query("UPDATE sessions SET last_seen_at = now() WHERE user_id = $1")
        .bind(world.a.owner.id.0)
        .execute(&mut *note)
        .await?;
    let written = tokio::time::timeout(PATIENCE, Write::Rename.run(&db, &scope)).await??;
    assert_eq!(written, None);
    note.commit().await?;
    test_db.close().await
}

/// It would get past a reset, which deletes tokens in one statement.
#[tokio::test]
async fn a_token_makes_no_token() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let program = owner(&test_db, &world, By::Token).await?;
    let refused = Write::MakeToken.run(&db, &program).await?;
    assert_eq!(refused, Some(ApiErrorCode::Forbidden));
    assert_eq!(traces(&test_db).await?, 0);
    test_db.close().await
}
