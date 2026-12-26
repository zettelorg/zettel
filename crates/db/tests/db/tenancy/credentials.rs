//! A write counts only while what it was asked with is valid. A request may wait half a minute for its
//! body and seconds for the lock, and meanwhile somebody signs out, gets disabled or resets their
//! password. Whichever comes first, the other waits for it and sees what it did.

use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, ApiTokenId, ApiTokenSecret, NewApiToken, NewPassword, PasswordSignIn, ResetToken,
    TokenLifetime, TokenName, TokenScope, UserChange, WorkspaceName,
};
use zettel_db::{Db, DbError, InstanceAdmin, PasswordHash, Scope, SecretHash, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use super::{EVERYWHERE, code, token_scope, until_waiting};
use crate::support::{eventually, handle, run, scope, session, session_hash, world};

const PATIENCE: Duration = Duration::from_secs(4);

/// What ends a session or a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    SignOut,
    Disable,
    Reset,
    Revoke,
}

impl Ending {
    /// A trigger that makes it wait, when everything else is done, until the test lets it commit.
    fn stop(self) -> &'static str {
        match self {
            // It has no statement after the one that deletes the session.
            Self::SignOut => {
                "CREATE TRIGGER stop AFTER DELETE ON sessions
                 FOR EACH STATEMENT EXECUTE FUNCTION wait_for_the_test()"
            }
            // Both write their line in the log at the end.
            Self::Disable | Self::Reset => {
                "CREATE TRIGGER stop BEFORE INSERT ON instance_audit_log
                 FOR EACH STATEMENT EXECUTE FUNCTION wait_for_the_test()"
            }
            Self::Revoke => {
                "CREATE TRIGGER stop BEFORE INSERT ON audit_log
                 FOR EACH STATEMENT EXECUTE FUNCTION wait_for_the_test()"
            }
        }
    }
}

/// Everything that is needed to end the credentials of A's owner, looked up beforehand.
struct Ender {
    db: Db,
    admin: InstanceAdmin,
    owner: Scope,
    session: SecretHash<SessionSecret>,
    reset_link: SecretHash<ResetToken>,
    token: Option<ApiTokenId>,
}

impl Ender {
    /// With a handle of its own, like another server: with the same one, two writes in a workspace
    /// would queue before they reach Postgres.
    async fn new(test_db: &TestDb, world: &World) -> Result<Self> {
        let db = handle(test_db);
        let link = "UPDATE password_resets SET user_id = $1";
        run(test_db.pool(), link, &world.a.owner).await?;
        let root = session(&db, &world.instance_admin).await?;
        let root = root.context("signed in")?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        let tokens = db.api_tokens(&owner).await?;
        Ok(Self {
            admin: root.instance_admin().context("an admin")?,
            session: session_hash(&world.a.owner)?,
            reset_link: SecretHash::of(&ResetToken::try_from(world.reset_token.clone())?),
            token: tokens.first().map(|token| token.id),
            owner,
            db,
        })
    }

    async fn run(&self, ending: Ending) -> Result<()> {
        let user = self.owner.user_id();
        match ending {
            Ending::SignOut => self.db.end_session(&self.session).await?,
            Ending::Disable => {
                let (disable, policy) = (UserChange::Disable, PasswordSignIn::Everyone);
                self.db
                    .change_user(&self.admin, user, disable, policy)
                    .await?;
            }
            Ending::Reset => {
                let password = NewPassword::try_from("a new password".to_owned())?;
                let password = PasswordHash::of(&password);
                self.db
                    .reset_password(&self.reset_link, &password, None)
                    .await?;
            }
            Ending::Revoke => {
                let token = self.token.context("no token")?;
                self.db.revoke_api_token(&self.owner, token).await?;
            }
        }
        Ok(())
    }
}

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
                    reach: EVERYWHERE,
                    lifetime: TokenLifetime::Year,
                };
                let secret = ApiTokenSecret::from_bytes(&[5; 32]);
                db.create_api_token(scope, &new, &secret).await.map(drop)
            }
        };
        match done {
            Err(
                broken @ (DbError::Unavailable(_)
                | DbError::OutcomeUnknown(_)
                | DbError::Internal(_)),
            ) => Err(broken.into()),
            done => Ok(code(done)),
        }
    }
}

/// What the writes above leave behind.
async fn traces(db: &TestDb) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM workspaces WHERE name = 'Renamed')
              + (SELECT count(*) FROM api_tokens WHERE name = 'Left behind')
              + (SELECT count(*) FROM audit_log WHERE action <> 'token_revoked')",
    )
    .fetch_one(db.pool())
    .await?)
}

/// The owner of A at a browser, or through a token with every scope.
async fn owner(test_db: &TestDb, world: &World, by: By) -> Result<Scope> {
    let db = handle(test_db);
    match by {
        By::Browser => scope(&db, &world.a.owner, world.a.id).await,
        By::Token => {
            let scope = TokenScope::Admin;
            let scope = token_scope(test_db, &db, &world.a, &world.a.owner, scope).await?;
            // The use of the token is written down after the answer. Here it would look like a
            // statement of the test that waits.
            eventually(async || {
                let noted = "SELECT count(*) FROM api_tokens
                              WHERE user_id = $1 AND last_used_at IS NOT NULL";
                let noted: i64 = sqlx::query_scalar(noted)
                    .bind(world.a.owner.id.0)
                    .fetch_one(test_db.pool())
                    .await?;
                Ok(noted == 1)
            })
            .await?;
            Ok(scope)
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum By {
    Browser,
    Token,
}

const EVERY_ORDER: [(Ending, By, Write); 7] = [
    (Ending::SignOut, By::Browser, Write::Rename),
    (Ending::Disable, By::Browser, Write::Rename),
    (Ending::Disable, By::Browser, Write::MakeToken),
    (Ending::Reset, By::Browser, Write::MakeToken),
    (Ending::Disable, By::Token, Write::Rename),
    (Ending::Reset, By::Token, Write::Rename),
    (Ending::Revoke, By::Token, Write::Rename),
];

#[tokio::test]
async fn a_write_that_comes_after_the_end_of_its_credential_is_refused() -> Result<()> {
    for (ending, by, write) in EVERY_ORDER {
        let what = format!("{ending:?} {by:?} {write:?}");
        let (test_db, world, db) = world().await?;
        let scope = owner(&test_db, &world, by).await?;
        let ender = Ender::new(&test_db, &world).await?;
        let function = "CREATE FUNCTION wait_for_the_test() RETURNS trigger LANGUAGE plpgsql AS
                        $$ BEGIN PERFORM pg_advisory_xact_lock(1); RETURN NULL; END $$";
        for sql in [function, ending.stop()] {
            sqlx::query(sql).execute(test_db.pool()).await?;
        }
        let mut hold = test_db.pool().begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(1)")
            .execute(&mut *hold)
            .await?;
        let mut ending_it = JoinSet::new();
        ending_it.spawn(async move { ender.run(ending).await });
        until_waiting(&test_db, 1).await?;
        // Not committed yet, so the write cannot know how it ends.
        let mut writing = JoinSet::new();
        writing.spawn(async move { write.run(&db, &scope).await });
        let waits = until_waiting(&test_db, 2).await;
        waits.with_context(|| what.clone())?;
        hold.commit().await?;
        ending_it.join_next().await.context("no task")???;
        let refused = writing.join_next().await.context("no task")???;
        assert_eq!(refused, Some(ApiErrorCode::Unauthenticated), "{what}");
        assert_eq!(traces(&test_db).await?, 0, "{what}");
        test_db.close().await?;
    }
    Ok(())
}

/// The write has done everything but its line in the log when the other one starts.
#[tokio::test]
async fn whatever_ends_a_credential_waits_for_its_write_and_sees_what_it_made() -> Result<()> {
    for (ending, by, write) in EVERY_ORDER {
        let what = format!("{ending:?} {by:?} {write:?}");
        let (test_db, world, db) = world().await?;
        let scope = owner(&test_db, &world, by).await?;
        let ender = Ender::new(&test_db, &world).await?;
        let mut hold = test_db.pool().begin().await?;
        sqlx::query("LOCK TABLE audit_log IN SHARE MODE")
            .execute(&mut *hold)
            .await?;
        let mut writing = JoinSet::new();
        writing.spawn(async move { write.run(&db, &scope).await });
        until_waiting(&test_db, 1).await?;
        let mut ending_it = JoinSet::new();
        ending_it.spawn(async move { ender.run(ending).await });
        let waits = until_waiting(&test_db, 2).await;
        waits.with_context(|| what.clone())?;
        hold.commit().await?;
        let both = async {
            let refused = writing.join_next().await.context("no task")???;
            assert_eq!(refused, None, "{what}");
            ending_it.join_next().await.context("no task")??
        };
        tokio::time::timeout(PATIENCE, both).await??;
        if ending == Ending::Reset {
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
        run(test_db.pool(), sql, &world.a.owner).await?;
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
