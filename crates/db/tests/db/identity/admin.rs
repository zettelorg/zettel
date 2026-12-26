//! What admins of the server do to accounts.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccountRole, AccountStatus, AdminUser, ApiErrorCode, InstanceRole, PasswordSignIn, UserChange,
};
use zettel_db::{AccountSignal, Committed, Db, DbError, InstanceAdmin};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER};

use super::{own_reset, still_waits};
use crate::support::{handle, refused_as, session};

const GROUP: Option<&str> = Some("admins");

/// Two admins and somebody else.
struct People {
    db: TestDb,
    root: Actor,
    ben: Actor,
    ana: Actor,
}

impl People {
    async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let pool = db.pool();
        Ok(Self {
            root: Actor::create(pool, "Root", InstanceRole::Admin).await?,
            ben: Actor::create(pool, "Ben", InstanceRole::Admin).await?,
            ana: Actor::create(pool, "Ana", InstanceRole::User).await?,
            db,
        })
    }

    async fn log(&self) -> Result<Vec<String>> {
        let sql = "SELECT action || ' ' || s.display_name || ' by ' || a.display_name
                     FROM instance_audit_log l JOIN users s ON s.id = l.subject_id
                     JOIN users a ON a.id = l.actor_id ORDER BY l.id";
        Ok(self
            .db
            .texts(sql, &[])
            .await?
            .into_iter()
            .flatten()
            .collect())
    }

    /// The names in the rows that `sql` finds.
    async fn names(&self, sql: &'static str) -> Result<Vec<String>> {
        Ok(self
            .db
            .texts(sql, &[])
            .await?
            .into_iter()
            .flatten()
            .collect())
    }
}

async fn admin(db: &Db, actor: &Actor) -> Result<InstanceAdmin> {
    let session = session(db, actor).await?.context("not signed in")?;
    session.instance_admin().context("not an admin")
}

async fn change(
    db: &Db,
    by: &InstanceAdmin,
    who: &Actor,
    change: UserChange,
) -> Result<AdminUser, DbError> {
    db.change_user(by, who.id, change, PasswordSignIn::Everyone)
        .await
}

const SESSIONS: &str =
    "SELECT u.display_name FROM sessions s JOIN users u ON u.id = s.user_id ORDER BY 1";
const ATTEMPTS: &str = "SELECT u.display_name FROM users u
      WHERE EXISTS (SELECT 1 FROM sso_attempts a WHERE a.user_id = u.id)
         OR EXISTS (SELECT 1 FROM sso_pending_links p WHERE p.user_id = u.id)
         OR EXISTS (SELECT 1 FROM password_resets r WHERE r.user_id = u.id) ORDER BY 1";

#[tokio::test]
async fn disabling_an_account_ends_everything_that_is_under_way() -> Result<()> {
    let people = People::new().await?;
    let db = handle(&people.db);
    let root = admin(&db, &people.root).await?;
    for actor in [&people.ana, &people.ben] {
        actor.connect(people.db.pool(), ISSUER, None).await?;
        actor.is_connecting(people.db.pool(), ISSUER).await?;
        let reset = "INSERT INTO password_resets (token_sha256, user_id, expires_at)
                     VALUES (sha256($1::bytea), $1::uuid, now() + interval '1 day')";
        people.db.run(reset, &[&actor.id.0.to_string()]).await?;
    }
    let mut signals = db.signals();

    let ana = change(&db, &root, &people.ana, UserChange::Disable).await?;
    assert!(matches!(ana.account, AccountStatus::Disabled { .. }));
    assert_eq!((ana.id, ana.last_seen_at), (people.ana.id, None));
    let ended = AccountSignal::UserDisabled(people.ana.id);
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
    assert_eq!(people.names(SESSIONS).await?, ["Ben", "Root"]);
    assert_eq!(people.names(ATTEMPTS).await?, ["Ben"]);
    // The connection stays, so nobody comes back as somebody new.
    let connected = "SELECT count(*)::text FROM identities";
    assert_eq!(people.names(connected).await?, ["2"]);

    let again = change(&db, &root, &people.ana, UserChange::Disable).await?;
    assert_eq!(again, ana);
    assert!(signals.try_recv().is_err(), "it was announced again");
    let ana = change(&db, &root, &people.ana, UserChange::Enable).await?;
    assert_eq!(ana.account, AccountStatus::Enabled);
    change(&db, &root, &people.ana, UserChange::Enable).await?;
    let log = people.log().await?;
    assert_eq!(
        log,
        ["user_disabled Ana by Root", "user_enabled Ana by Root"]
    );
    people.db.close().await
}

/// The role that is given by hand and the one of the group, before and after.
#[tokio::test]
async fn a_change_of_role_also_takes_back_what_the_group_gave() -> Result<()> {
    use UserChange::{MakeAdmin, RemoveAdmin};
    for (by_hand, group, what, expected, line) in [
        (
            InstanceRole::User,
            None,
            MakeAdmin,
            AccountRole::Admin,
            "user_made_admin",
        ),
        (
            InstanceRole::User,
            GROUP,
            MakeAdmin,
            AccountRole::Admin,
            "user_made_admin",
        ),
        (InstanceRole::Admin, None, MakeAdmin, AccountRole::Admin, ""),
        (
            InstanceRole::Admin,
            GROUP,
            MakeAdmin,
            AccountRole::Admin,
            "",
        ),
        (InstanceRole::User, None, RemoveAdmin, AccountRole::User, ""),
        (
            InstanceRole::User,
            GROUP,
            RemoveAdmin,
            AccountRole::User,
            "user_admin_removed",
        ),
        (
            InstanceRole::Admin,
            None,
            RemoveAdmin,
            AccountRole::User,
            "user_admin_removed",
        ),
        (
            InstanceRole::Admin,
            GROUP,
            RemoveAdmin,
            AccountRole::User,
            "user_admin_removed",
        ),
    ] {
        let people = People::new().await?;
        let db = handle(&people.db);
        let root = admin(&db, &people.root).await?;
        let cy = Actor::create(people.db.pool(), "Cy", by_hand).await?;
        cy.connect(people.db.pool(), ISSUER, group).await?;
        cy.began_at(people.db.pool(), ISSUER).await?;

        // Enabling somebody who is enabled changes nothing, and shows the account.
        let before = change(&db, &root, &cy, UserChange::Enable).await?;
        let shown = match (by_hand, group) {
            (InstanceRole::Admin, _) => AccountRole::Admin,
            (InstanceRole::User, Some(_)) => AccountRole::AdminByProvider,
            (InstanceRole::User, None) => AccountRole::User,
        };
        assert_eq!(before.instance_role, shown);

        let after = change(&db, &root, &cy, what).await?;
        let case = format!("{by_hand:?} {group:?} {what:?}");
        assert_eq!(after.instance_role, expected, "{case}");
        let granted = "SELECT admin_group FROM identities WHERE admin_group IS NOT NULL";
        assert_eq!(people.names(granted).await?, [""; 0], "{case}");
        let now = session(&db, &cy).await?.context("still signed in")?;
        assert_eq!(
            now.instance_admin().is_some(),
            expected == AccountRole::Admin,
            "{case}"
        );
        let expected: Vec<String> = (!line.is_empty())
            .then(|| format!("{line} Cy by Root"))
            .into_iter()
            .collect();
        assert_eq!(people.log().await?, expected, "{case}");
        people.db.close().await?;
    }
    Ok(())
}

/// Otherwise somebody would stay an admin after leaving the group.
#[tokio::test]
async fn nobody_makes_themselves_an_admin_or_disables_themselves() -> Result<()> {
    let people = People::new().await?;
    let (db, pool) = (handle(&people.db), people.db.pool());
    people.ana.connect(pool, ISSUER, GROUP).await?;
    people.ana.began_at(pool, ISSUER).await?;
    let ana = admin(&db, &people.ana).await?;
    for what in [UserChange::MakeAdmin, UserChange::Disable] {
        let refused = change(&db, &ana, &people.ana, what).await;
        assert_eq!(
            refused_as(refused),
            Some(ApiErrorCode::Conflict),
            "{what:?}"
        );
    }
    let shown = change(&db, &ana, &people.ana, UserChange::Enable).await?;
    assert_eq!(shown.instance_role, AccountRole::AdminByProvider);
    assert_eq!(people.log().await?, [""; 0]);

    // Somebody else, they can.
    let cy = Actor::create(pool, "Cy", InstanceRole::User).await?;
    let cy = change(&db, &ana, &cy, UserChange::MakeAdmin).await?;
    assert_eq!(cy.instance_role, AccountRole::Admin);
    let unknown = db
        .change_user(
            &ana,
            zettel_api::UserId::generate(),
            UserChange::Disable,
            PasswordSignIn::Everyone,
        )
        .await;
    assert_eq!(refused_as(unknown), Some(ApiErrorCode::NotFound));
    people.db.close().await
}

/// An admin through the group and a disabled one do not count: neither can be relied on to get in.
#[tokio::test]
async fn the_last_admin_stays() -> Result<()> {
    let people = People::new().await?;
    let (db, pool) = (handle(&people.db), people.db.pool());
    people.ana.connect(pool, ISSUER, GROUP).await?;
    people.ana.began_at(pool, ISSUER).await?;
    let ana = admin(&db, &people.ana).await?;
    change(&db, &ana, &people.ben, UserChange::Disable).await?;
    for what in [UserChange::RemoveAdmin, UserChange::Disable] {
        let refused = change(&db, &ana, &people.root, what).await;
        assert_eq!(
            refused_as(refused),
            Some(ApiErrorCode::LastAdmin),
            "{what:?}"
        );
    }
    assert!(admin(&db, &people.root).await.is_ok());
    // The disabled one is not needed.
    let ben = change(&db, &ana, &people.ben, UserChange::RemoveAdmin).await?;
    assert_eq!(ben.instance_role, AccountRole::User);
    people.db.close().await
}

#[tokio::test]
async fn two_admins_who_remove_each_other_at_once_leave_one() -> Result<()> {
    for what in [UserChange::RemoveAdmin, UserChange::Disable] {
        let people = People::new().await?;
        let db = handle(&people.db);
        for _ in 0..3 {
            let again = "UPDATE users SET instance_role = 'admin', disabled_at = NULL
                          WHERE display_name <> 'Ana'";
            people.db.run(again, &[]).await?;
            let (root, ben) = (people.root.elsewhere(people.db.pool()).await?, &people.ben);
            let ben = ben.elsewhere(people.db.pool()).await?;
            // Both requests are let in, and then both changes come to the same lock.
            let mut lock = people.db.pool().begin().await?;
            sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
                .execute(&mut *lock)
                .await?;
            let changes = [
                (admin(&db, &root).await?, ben.id),
                (admin(&db, &ben).await?, root.id),
            ];
            let mut both = JoinSet::new();
            for (by, whom) in changes {
                let db = db.clone();
                both.spawn(async move {
                    let done = db.change_user(&by, whom, what, PasswordSignIn::Everyone);
                    done.await.map(drop)
                });
            }
            still_waits(&people.db, &mut both, 2).await?;
            lock.commit().await?;
            let mut refused = Vec::new();
            while let Some(done) = both.join_next().await {
                refused.extend(refused_as(done?));
            }
            assert_eq!(refused, [ApiErrorCode::Forbidden], "{what:?}");
        }
        people.db.close().await?;
    }
    Ok(())
}

/// The request was let in while its sender was an admin, and its body took a while. Each change waits
/// for the one that ends that, in another transaction.
#[tokio::test]
async fn somebody_who_stopped_being_an_admin_changes_nothing_more() -> Result<()> {
    for (end, group) in [
        (
            "UPDATE users SET instance_role = 'user' WHERE id = $1",
            None,
        ),
        ("UPDATE users SET disabled_at = now() WHERE id = $1", None),
        ("DELETE FROM sessions WHERE user_id = $1", None),
        (
            "UPDATE sessions SET expires_at = now() WHERE user_id = $1",
            None,
        ),
        // The role was the one of the group.
        (
            "UPDATE identities SET admin_group = NULL WHERE user_id = $1",
            GROUP,
        ),
    ] {
        let people = People::new().await?;
        let (db, pool) = (handle(&people.db), people.db.pool());
        if group.is_some() {
            let demote = "UPDATE users SET instance_role = 'user' WHERE id = $1::uuid";
            people
                .db
                .run(demote, &[&people.ben.id.0.to_string()])
                .await?;
            people.ben.connect(pool, ISSUER, group).await?;
            people.ben.began_at(pool, ISSUER).await?;
        }
        let ben = admin(&db, &people.ben).await?;

        let mut other = pool.begin().await?;
        sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
            .execute(&mut *other)
            .await?;
        sqlx::query(end)
            .bind(people.ben.id.0)
            .execute(&mut *other)
            .await?;
        let mut changing = JoinSet::new();
        changing.spawn({
            let (db, ana) = (db.clone(), people.ana.id);
            let policy = PasswordSignIn::Everyone;
            async move {
                db.change_user(&ben, ana, UserChange::MakeAdmin, policy)
                    .await
            }
        });
        still_waits(&people.db, &mut changing, 1).await?;
        other.commit().await?;
        let refused = changing.join_next().await.context("no task")??;
        assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden), "{end}");
        let ana = session(&db, &people.ana).await?.context("signed in")?;
        assert!(ana.instance_admin().is_none(), "{end}");
        people.db.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn removing_an_admin_ends_the_sessions_that_their_password_no_longer_opens() -> Result<()> {
    for (policy, ended) in [
        (PasswordSignIn::Everyone, false),
        (PasswordSignIn::Admins, true),
    ] {
        let people = People::new().await?;
        let (db, pool) = (handle(&people.db), people.db.pool());
        let root = admin(&db, &people.root).await?;
        let at_provider = people.ben.elsewhere(pool).await?;
        at_provider.connect(pool, ISSUER, None).await?;
        at_provider.began_at(pool, ISSUER).await?;
        let second = people.ben.elsewhere(pool).await?;
        let mut signals = db.signals();

        let remove = UserChange::RemoveAdmin;
        db.change_user(&root, people.ben.id, remove, policy).await?;
        for actor in [&people.ben, &second] {
            assert_eq!(session(&db, actor).await?.is_none(), ended, "{policy:?}");
        }
        let kept = session(&db, &at_provider).await?.context("kept")?;
        assert!(kept.instance_admin().is_none());
        assert!(session(&db, &people.ana).await?.is_some());
        if ended {
            let Committed::Account(mut told) = (*signals.try_recv()?).clone() else {
                anyhow::bail!("not about an account");
            };
            told.sort_by_key(|signal| format!("{signal:?}"));
            let ended = [people.ben.session, second.session].map(AccountSignal::SessionEnded);
            assert_eq!(told, ended);
        }
        assert!(signals.try_recv().is_err(), "{policy:?}");
        people.db.close().await?;
    }
    Ok(())
}

/// Otherwise an intruder with the admin's session acts once more after they are locked out.
#[tokio::test]
async fn an_admin_whose_own_password_is_being_reset_changes_nothing() -> Result<()> {
    let people = People::new().await?;
    let db = handle(&people.db);
    let intruder = admin(&db, &people.root).await?;
    let resetting = own_reset(&people.db, &people.root).await?;
    let mut changing = JoinSet::new();
    let (other, user) = (db.clone(), people.root.id);
    changing.spawn(async move {
        let what = UserChange::RemoveAdmin;
        let done = other.change_user(&intruder, user, what, PasswordSignIn::Everyone);
        done.await.map(drop)
    });
    still_waits(&people.db, &mut changing, 1).await?;
    resetting.commit().await?;
    let refused = changing.join_next().await.context("no task")??;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    assert_eq!(people.log().await?, [""; 0]);
    people.db.close().await
}
