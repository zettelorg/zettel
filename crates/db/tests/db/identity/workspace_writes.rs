//! Taking an account back, or disabling it, against a write in a workspace that is under way in its
//! name. The writes here are the real ones on both sides, so a change of the order in which either
//! takes its locks shows up.

use std::time::Duration;

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use sqlx::{Postgres, Transaction};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, ApiTokenSecret, NewApiToken, NewPassword, PasswordSignIn, ResetToken,
    TokenLifetime, TokenName, TokenScope, UserChange, UserId,
};
use zettel_db::{Db, DbError, InstanceAdmin, PasswordHash, ResetIssuer, Scope, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use super::still_waits;
use crate::support::{refused_as, scope, session, world};

/// Longer than Postgres takes to find a deadlock.
const PATIENCE: Duration = Duration::from_secs(4);

/// What happens to the owner of A.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Reset,
    Disable,
}

/// The owner's reset link is made already, so only the ending itself is under way.
async fn end(
    db: Db,
    ending: Ending,
    admin: InstanceAdmin,
    owner: UserId,
    new: PasswordHash,
) -> Result<(), DbError> {
    match ending {
        Ending::Reset => db.reset_password(&link(), &new, None).await.map(drop),
        Ending::Disable => {
            let policy = PasswordSignIn::Everyone;
            let done = db.change_user(&admin, owner, UserChange::Disable, policy);
            done.await.map(drop)
        }
    }
}

fn link() -> SecretHash<ResetToken> {
    SecretHash::of(&ResetToken::from_bytes(&[3; 32]))
}

/// Something that outlives the session it was made with.
async fn make_token(db: Db, scope: Scope) -> Result<(), DbError> {
    let name = TokenName::try_from("Left behind".to_owned());
    let new = NewApiToken {
        name: name.map_err(|error| DbError::Internal(error.into()))?,
        scope: TokenScope::Read,
        reach: crate::tenancy::EVERYWHERE,
        lifetime: TokenLifetime::Year,
    };
    let secret = ApiTokenSecret::from_bytes(&[5; 32]);
    db.create_api_token(&scope, &new, &secret).await.map(drop)
}

/// Keeps everybody waiting who writes a line in the log of the server, or of a workspace. That line is
/// the last thing a transaction does before it commits.
async fn hold_log(pool: &PgPool, sql: &'static str) -> Result<Transaction<'static, Postgres>> {
    let mut tx = pool.begin().await?;
    sqlx::query(sql).execute(&mut *tx).await?;
    Ok(tx)
}

struct Case {
    test_db: TestDb,
    world: World,
    db: Db,
    admin: InstanceAdmin,
    owner: Scope,
    /// Made before anything runs: hashing blocks the thread that all of a test runs on.
    new: PasswordHash,
}

impl Case {
    async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let admin = session(&db, &world.instance_admin).await?;
        let admin = admin.context("signed in")?.instance_admin();
        let admin = admin.context("an admin")?;
        let by = ResetIssuer::Admin(&admin, world.a.owner.id);
        db.create_reset(by, &link()).await?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        Ok(Self {
            test_db,
            world,
            db,
            admin,
            owner,
            new: PasswordHash::of(&NewPassword::try_from("battery staple".to_owned())?),
        })
    }

    fn end(&self, ending: Ending) -> impl Future<Output = Result<(), DbError>> + use<> {
        let (admin, new) = (self.admin.clone(), self.new.clone());
        end(self.db.clone(), ending, admin, self.world.a.owner.id, new)
    }

    async fn tokens(&self) -> Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT count(*) FROM api_tokens WHERE user_id = $1")
                .bind(self.world.a.owner.id.0)
                .fetch_one(self.test_db.pool())
                .await?,
        )
    }
}

#[tokio::test]
async fn a_write_that_waits_for_the_end_of_its_session_is_refused() -> Result<()> {
    for ending in [Ending::Reset, Ending::Disable] {
        let case = Case::new().await?;
        let log = "LOCK TABLE instance_audit_log IN SHARE MODE";
        let log = hold_log(case.test_db.pool(), log).await?;
        let mut ends = JoinSet::new();
        ends.spawn(case.end(ending));
        still_waits(&case.test_db, &mut ends, 1).await?;
        let mut writes = JoinSet::new();
        writes.spawn(make_token(case.db.clone(), case.owner.clone()));
        still_waits(&case.test_db, &mut writes, 2).await?;
        log.commit().await?;

        let both = async {
            ends.join_next().await.context("no task")???;
            writes
                .join_next()
                .await
                .context("no task")?
                .map_err(anyhow::Error::from)
        };
        let written = tokio::time::timeout(PATIENCE, both).await??;
        let signed_out = Some(ApiErrorCode::Unauthenticated);
        assert_eq!(refused_as(written), signed_out, "{ending:?}");
        assert_eq!(case.tokens().await?, 0, "{ending:?}");
        case.test_db.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn the_end_of_a_session_waits_for_its_write_and_sees_what_that_made() -> Result<()> {
    for ending in [Ending::Reset, Ending::Disable] {
        let case = Case::new().await?;
        let log = "LOCK TABLE audit_log IN SHARE MODE";
        let log = hold_log(case.test_db.pool(), log).await?;
        let mut writes = JoinSet::new();
        writes.spawn(make_token(case.db.clone(), case.owner.clone()));
        still_waits(&case.test_db, &mut writes, 1).await?;
        let mut ends = JoinSet::new();
        ends.spawn(case.end(ending));
        still_waits(&case.test_db, &mut ends, 2).await?;
        log.commit().await?;

        let both = async {
            writes.join_next().await.context("no task")???;
            ends.join_next().await.context("no task")???;
            anyhow::Ok(())
        };
        tokio::time::timeout(PATIENCE, both).await??;
        assert!(session(&case.db, &case.world.a.owner).await?.is_none());
        // Disabling only stops a token: it works again with the account.
        let left = match ending {
            Ending::Reset => 0,
            Ending::Disable => 1,
        };
        assert_eq!(case.tokens().await?, left, "{ending:?}");
        case.test_db.close().await?;
    }
    Ok(())
}
