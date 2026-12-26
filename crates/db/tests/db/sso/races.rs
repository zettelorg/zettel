//! A password reset, or a disabling, while an account is being connected. In whichever order the two
//! come, no connection, no question and no session is left.

use std::time::SystemTime;

use anyhow::{Context as _, Result};
use sqlx::{Postgres, Transaction};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, NewPassword, PasswordSignIn, ResetToken, SsoFailure, UserChange};
use zettel_db::sso::{ConfirmedBy, Connecting, NewPurpose};
use zettel_db::{PasswordHash, SecretHash};
use zettel_test_support::fixtures::ISSUER;

use super::support::{Server, by_secret, pending, rules, secret, session, user, why};
use crate::identity::sessions::verified;
use crate::identity::still_waits;
use crate::support::refused_as;

/// What takes the account back.
#[derive(Debug, Clone, Copy)]
enum End {
    Reset,
    Disable,
}

/// Ana typed her password, went to the provider, and her attempt has come back.
struct Race {
    server: Server,
    connecting: Connecting,
    end: End,
    tasks: JoinSet<Result<()>>,
}

impl Race {
    async fn new(end: End) -> Result<Self> {
        let server = Server::new().await?;
        let link = "INSERT INTO password_resets (token_sha256, user_id, expires_at)
                    VALUES (sha256(convert_to($2, 'UTF8')), $1::uuid, now() + interval '1 day')";
        let ana = server.ana.id.0.to_string();
        server.test.run(link, &[&ana, &"ab".repeat(32)]).await?;
        let password = verified(server.test.pool(), &server.ana).await?;
        let purpose = NewPurpose::PasswordLink(server.ana.id, &password);
        Ok(Self {
            connecting: server.connecting(purpose).await?,
            server,
            end,
            tasks: JoinSet::new(),
        })
    }

    /// Takes the account back in another task.
    async fn begin_end(&mut self) -> Result<()> {
        let (db, ana, end) = (self.server.db.clone(), self.server.ana.id, self.end);
        let root = self.server.principal(&self.server.root).await?;
        let root = root.instance_admin().context("an admin")?;
        let new = PasswordHash::of(&NewPassword::try_from("battery staple".to_owned())?);
        self.tasks.spawn(async move {
            match end {
                End::Reset => {
                    let link = ResetToken::try_from("ab".repeat(32))?;
                    db.reset_password(&SecretHash::of(&link), &new, None)
                        .await?;
                }
                End::Disable => {
                    let policy = PasswordSignIn::Everyone;
                    db.change_user(&root, ana, UserChange::Disable, policy)
                        .await?;
                }
            }
            Ok(())
        });
        Ok(())
    }

    fn begin_hold(&mut self) -> Result<()> {
        let (db, connecting) = (self.server.db.clone(), self.connecting);
        let claims = self.server.claims()?;
        self.tasks.spawn(async move {
            let (secret, now) = (pending(1), SystemTime::now());
            db.hold_connection(&secret, &connecting, &claims.person(), now)
                .await?;
            Ok(())
        });
        Ok(())
    }

    async fn begin_confirm(&mut self) -> Result<()> {
        let (db, question) = (self.server.db.clone(), self.server.question().await?);
        self.tasks.spawn(async move {
            let (token, rules) = (secret(1), rules());
            let by = ConfirmedBy::Password {
                rules: &rules,
                session: session(&token),
            };
            db.confirm_connection(&pending(1), ISSUER, question, by)
                .await?;
            Ok(())
        });
        Ok(())
    }

    /// Keeps everybody from writing to a table, so that a task that gets there stops with the locks
    /// it has.
    async fn stop_at(&self, lock: &'static str) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.server.test.pool().begin().await?;
        sqlx::query(lock).execute(&mut *tx).await?;
        Ok(tx)
    }

    /// Returns once this many of the tasks wait for a lock.
    async fn wait_until_stopped(&mut self, count: usize) -> Result<()> {
        still_waits(&self.server.test, &mut self.tasks, count).await
    }

    async fn finish(&mut self) -> Result<()> {
        while let Some(done) = self.tasks.join_next().await {
            done??;
        }
        Ok(())
    }

    async fn nothing_is_left(self, order: &str) -> Result<()> {
        for table in [
            "SELECT 'identity' FROM identities",
            "SELECT 'question' FROM sso_pending_links",
            "SELECT 'attempt' FROM sso_attempts",
        ] {
            let left = self.server.test.texts(table, &[]).await?;
            assert_eq!(left, [], "{:?} {order}", self.end);
        }
        let session = by_secret(&self.server.db, &secret(1)).await?;
        assert!(session.is_none(), "{:?} {order}", self.end);
        self.server.test.close().await
    }
}

const BOTH: [End; 2] = [End::Reset, End::Disable];

/// Takes the account back entirely, then lets the callback go on. The attempt was taken already, so
/// there was nothing left to delete.
#[tokio::test]
async fn while_the_callback_is_at_the_provider() -> Result<()> {
    for end in BOTH {
        let mut race = Race::new(end).await?;
        race.begin_end().await?;
        race.finish().await?;
        let claims = race.server.claims()?;
        let refused = race.server.hold(&race.connecting, &claims).await?;
        assert_eq!(why(refused), Some(SsoFailure::Expired), "{end:?}");
        race.nothing_is_left("before the question").await?;
    }
    Ok(())
}

#[tokio::test]
async fn while_the_question_is_being_stored() -> Result<()> {
    for end in BOTH {
        let mut race = Race::new(end).await?;
        let stop = race
            .stop_at("LOCK TABLE sso_pending_links IN SHARE MODE")
            .await?;
        race.begin_hold()?;
        race.wait_until_stopped(1).await?;
        race.begin_end().await?;
        race.wait_until_stopped(2).await?;
        stop.rollback().await?;
        race.finish().await?;
        race.nothing_is_left("during the question").await?;
    }
    Ok(())
}

/// The yes comes while the account is being taken back.
#[tokio::test]
async fn before_the_yes() -> Result<()> {
    for end in BOTH {
        let mut race = Race::new(end).await?;
        let claims = race.server.claims()?;
        user(race.server.hold(&race.connecting, &claims).await?)?;
        let stop = race
            .stop_at("LOCK TABLE password_resets IN SHARE MODE")
            .await?;
        race.begin_end().await?;
        race.wait_until_stopped(1).await?;
        race.begin_confirm().await?;
        race.wait_until_stopped(2).await?;
        stop.rollback().await?;
        let mut refused = Vec::new();
        while let Some(done) = race.tasks.join_next().await {
            if let Err(error) = done? {
                refused.extend(refused_as::<()>(Err(error.downcast()?)));
            }
        }
        assert_eq!(refused, [ApiErrorCode::NotFound], "{end:?}");
        race.nothing_is_left("before the yes").await?;
    }
    Ok(())
}

/// The yes came first, and connected the account. Taking it back undoes that. A disabled account
/// stays connected, so that nobody comes back as somebody new, but nobody is signed in.
#[tokio::test]
async fn after_the_yes() -> Result<()> {
    for end in BOTH {
        let mut race = Race::new(end).await?;
        let claims = race.server.claims()?;
        user(race.server.hold(&race.connecting, &claims).await?)?;
        let stop = race.stop_at("LOCK TABLE identities IN SHARE MODE").await?;
        race.begin_confirm().await?;
        race.wait_until_stopped(1).await?;
        race.begin_end().await?;
        race.wait_until_stopped(2).await?;
        stop.rollback().await?;
        race.finish().await?;
        if matches!(end, End::Disable) {
            let connected = race.server.count("SELECT 1::text FROM identities").await?;
            assert_eq!(connected, 1);
            race.server.test.run("DELETE FROM identities", &[]).await?;
        }
        race.nothing_is_left("after the yes").await?;
    }
    Ok(())
}
