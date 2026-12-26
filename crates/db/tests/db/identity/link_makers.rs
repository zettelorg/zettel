//! A reset link counts only while whoever made it could still make it. Otherwise an admin who is
//! removed, or somebody who held an admin's session for a moment, keeps a way back in.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, EmailAddress, InstanceRole, NewPassword, PasswordSignIn, UserChange,
};
use zettel_api::{ResetToken, UserId};
use zettel_db::{Db, DbError, InstanceAdmin, PasswordHash, ResetIssuer, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER, World};

use super::still_waits;
use crate::support::{refused_as, run, session, world};

fn token(byte: u8) -> SecretHash<ResetToken> {
    SecretHash::of(&ResetToken::from_bytes(&[byte; 32]))
}

fn new_hash() -> Result<PasswordHash> {
    let new = NewPassword::try_from("battery staple".to_owned())?;
    Ok(PasswordHash::of(&new))
}

async fn admin(db: &Db, actor: &Actor) -> Result<InstanceAdmin> {
    let session = session(db, actor).await?.context("not signed in")?;
    session.instance_admin().context("not an admin")
}

/// Root is an admin, and so is Eve, by hand or through the provider's group. Eve has made the link
/// `token(1)` for Root.
struct Plot {
    test_db: TestDb,
    db: Db,
    world: World,
    eve: Actor,
    root: InstanceAdmin,
}

impl Plot {
    async fn new(by_group: bool) -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let pool = test_db.pool();
        let role = if by_group {
            InstanceRole::User
        } else {
            InstanceRole::Admin
        };
        let eve = Actor::create(pool, "Eve", role).await?;
        if by_group {
            eve.connect(pool, ISSUER, Some("admins")).await?;
            eve.began_at(pool, ISSUER).await?;
        }
        let root = admin(&db, &world.instance_admin).await?;
        let plot = Self {
            root,
            eve,
            world,
            db,
            test_db,
        };
        plot.make_link().await?;
        Ok(plot)
    }

    async fn make_link(&self) -> Result<()> {
        let by = admin(&self.db, &self.eve).await?;
        let by = ResetIssuer::Admin(&by, self.world.instance_admin.id);
        self.db.create_reset(by, &token(1)).await?;
        Ok(())
    }

    async fn change(&self, what: UserChange) -> Result<()> {
        let policy = PasswordSignIn::Everyone;
        let changed = self.db.change_user(&self.root, self.eve.id, what, policy);
        changed.await?;
        Ok(())
    }

    /// Asks both before and after the hash, and expects the same.
    async fn works(&self) -> Result<bool> {
        let works = self.db.reset_link_valid(&token(1)).await?;
        let reset = self.db.reset_password(&token(1), &new_hash()?, None).await;
        match reset {
            Ok(_) => assert!(works, "refused before the hash, and used after it"),
            refused => {
                assert_eq!(refused_as(refused), Some(ApiErrorCode::LinkInvalid));
                assert!(!works, "let through before the hash");
            }
        }
        Ok(works)
    }
}

#[tokio::test]
async fn a_link_works_while_its_maker_is_an_admin() -> Result<()> {
    for by_group in [false, true] {
        let plot = Plot::new(by_group).await?;
        assert!(plot.works().await?, "by group: {by_group}");
        plot.test_db.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_link_ends_with_the_rights_of_its_maker_for_good() -> Result<()> {
    for by_group in [false, true] {
        for (end, back) in [
            (UserChange::RemoveAdmin, UserChange::MakeAdmin),
            (UserChange::Disable, UserChange::Enable),
        ] {
            let plot = Plot::new(by_group).await?;
            plot.change(end).await?;
            assert!(!plot.works().await?, "{end:?}, by group: {by_group}");
            // Nor does it come back with them.
            plot.change(back).await?;
            assert!(!plot.works().await?, "{back:?}, by group: {by_group}");
            plot.test_db.close().await?;
        }
    }
    Ok(())
}

/// Ways to stop being an admin that leave the link where it is.
const DEMOTIONS: [(bool, &str); 4] = [
    // The provider says that Eve has left the group.
    (
        true,
        "UPDATE identities SET admin_group = NULL WHERE user_id = $1",
    ),
    (true, "UPDATE users SET disabled_at = now() WHERE id = $1"),
    (false, "UPDATE users SET disabled_at = now() WHERE id = $1"),
    (
        false,
        "UPDATE users SET instance_role = 'user' WHERE id = $1",
    ),
];

#[tokio::test]
async fn a_link_that_is_still_there_does_not_work_without_the_rights_of_its_maker() -> Result<()> {
    for (by_group, sql) in DEMOTIONS {
        let plot = Plot::new(by_group).await?;
        run(plot.test_db.pool(), sql, &plot.eve).await?;
        assert!(!plot.works().await?, "{sql}, by group: {by_group}");
        plot.test_db.close().await?;
    }
    Ok(())
}

/// The link is used while its maker is losing the role. Whoever changes that has locked the account.
#[tokio::test]
async fn using_a_link_waits_for_a_change_of_its_maker() -> Result<()> {
    for (by_group, sql) in DEMOTIONS {
        let plot = Plot::new(by_group).await?;
        let mut demoting = plot.test_db.pool().begin().await?;
        for sql in ["SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE", sql] {
            let query = sqlx::query(sql).bind(plot.eve.id.0);
            query.execute(&mut *demoting).await?;
        }
        let mut resetting = reset(&plot.db, token(1), new_hash()?);
        still_waits(&plot.test_db, &mut resetting, 1).await?;
        demoting.commit().await?;
        let refused = resetting.join_next().await.context("no task")??;
        let refused = refused_as(refused);
        assert_eq!(refused, Some(ApiErrorCode::LinkInvalid), "{sql}");
        plot.test_db.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_link_from_the_command_line_has_no_maker_to_lose() -> Result<()> {
    let plot = Plot::new(false).await?;
    let email = EmailAddress::try_from(plot.world.instance_admin.email.clone())?;
    let by = ResetIssuer::CommandLine(&email);
    plot.db.create_reset(by, &token(1)).await?;
    plot.change(UserChange::Disable).await?;
    assert!(plot.works().await?);
    plot.test_db.close().await
}

/// Somebody else held Eve's session, and made the link with it.
#[tokio::test]
async fn taking_an_account_back_ends_the_links_that_were_made_with_it() -> Result<()> {
    let plot = Plot::new(false).await?;
    let own = SecretHash::of(&ResetToken::from_bytes(&[2; 32]));
    let by = ResetIssuer::Admin(&plot.root, plot.eve.id);
    plot.db.create_reset(by, &own).await?;
    plot.db.reset_password(&own, &new_hash()?, None).await?;
    // Eve is an admin as before.
    assert!(!plot.works().await?);
    plot.test_db.close().await
}

fn reset(db: &Db, link: SecretHash<ResetToken>, new: PasswordHash) -> JoinSet<Result<(), DbError>> {
    let (db, mut tasks) = (db.clone(), JoinSet::new());
    tasks.spawn(async move { db.reset_password(&link, &new, None).await.map(drop) });
    tasks
}

fn make(db: &Db, by: InstanceAdmin, user: UserId) -> JoinSet<Result<(), DbError>> {
    let (db, mut tasks) = (db.clone(), JoinSet::new());
    tasks.spawn(async move {
        let by = ResetIssuer::Admin(&by, user);
        db.create_reset(by, &token(1)).await.map(drop)
    });
    tasks
}

/// Eve's account is taken back while the intruder makes a link for Root with her session.
#[tokio::test]
async fn a_link_that_is_being_made_does_not_outlive_the_reset_of_its_maker() -> Result<()> {
    for reset_is_first in [true, false] {
        let plot = Plot::new(false).await?;
        let own = SecretHash::of(&ResetToken::from_bytes(&[2; 32]));
        let by = ResetIssuer::Admin(&plot.root, plot.eve.id);
        plot.db.create_reset(by, &own).await?;
        let (intruder, new) = (admin(&plot.db, &plot.eve).await?, new_hash()?);
        let user = plot.world.instance_admin.id;

        // Whoever writes in the server's log has done everything else.
        let mut held = plot.test_db.pool().begin().await?;
        sqlx::query("LOCK TABLE instance_audit_log IN SHARE MODE")
            .execute(&mut *held)
            .await?;
        let (mut resetting, mut making) = if reset_is_first {
            let mut resetting = reset(&plot.db, own, new);
            still_waits(&plot.test_db, &mut resetting, 1).await?;
            let mut making = make(&plot.db, intruder, user);
            still_waits(&plot.test_db, &mut making, 2).await?;
            (resetting, making)
        } else {
            let mut making = make(&plot.db, intruder, user);
            still_waits(&plot.test_db, &mut making, 1).await?;
            let mut resetting = reset(&plot.db, own, new);
            still_waits(&plot.test_db, &mut resetting, 2).await?;
            (resetting, making)
        };
        held.commit().await?;
        resetting.join_next().await.context("no task")???;
        let made = making.join_next().await.context("no task")??;
        let refused = reset_is_first.then_some(ApiErrorCode::Forbidden);
        assert_eq!(refused_as(made), refused, "{reset_is_first}");
        assert!(
            !plot.works().await?,
            "the reset was first: {reset_is_first}"
        );
        plot.test_db.close().await?;
    }
    Ok(())
}
