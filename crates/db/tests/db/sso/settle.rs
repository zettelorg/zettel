//! What a restart with other settings changes.

use std::collections::BTreeSet;

use anyhow::Result;
use zettel_api::{InstanceRole, PasswordSignIn};
use zettel_db::sso::Provider;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER};

use crate::support::{handle, session};

const GROUP: &str = "zettel admins";
const OLD_ISSUER: &str = "https://old.example.org/";

/// People who are signed in in different ways.
struct People {
    db: TestDb,
    everyone: Vec<(&'static str, Actor)>,
}

impl People {
    async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let pool = db.pool();
        let mut everyone = Vec::new();
        for (name, role, connected, group, began) in [
            ("root", InstanceRole::Admin, None, None, false),
            ("password", InstanceRole::User, None, None, false),
            ("connected", InstanceRole::User, Some(ISSUER), None, false),
            ("provider", InstanceRole::User, Some(ISSUER), None, true),
            ("group", InstanceRole::User, Some(ISSUER), Some(GROUP), true),
            (
                "old",
                InstanceRole::User,
                Some(OLD_ISSUER),
                Some(GROUP),
                true,
            ),
            ("both", InstanceRole::Admin, Some(ISSUER), Some(GROUP), true),
        ] {
            let actor = Actor::create(pool, name, role).await?;
            if let Some(issuer) = connected {
                actor.connect(pool, issuer, group).await?;
                if began {
                    actor.began_at(pool, issuer).await?;
                }
            }
            everyone.push((name, actor));
        }
        let gone = Actor::create(pool, "gone", InstanceRole::User).await?;
        let disable = "UPDATE users SET disabled_at = now() WHERE id = $1::uuid";
        db.run(disable, &[&gone.id.0.to_string()]).await?;
        Ok(Self { db, everyone })
    }

    /// Whose session is valid, and who is an admin in it.
    async fn signed_in(&self) -> Result<(BTreeSet<&'static str>, BTreeSet<&'static str>)> {
        let db = handle(&self.db);
        let (mut signed_in, mut admins) = (BTreeSet::new(), BTreeSet::new());
        for (name, actor) in &self.everyone {
            if let Some(session) = session(&db, actor).await? {
                signed_in.insert(*name);
                if session.instance_admin().is_some() {
                    admins.insert(*name);
                }
            }
        }
        Ok((signed_in, admins))
    }

    async fn granted(&self) -> Result<Vec<Option<String>>> {
        let sql = "SELECT u.display_name FROM identities i JOIN users u ON u.id = i.user_id
                    WHERE i.admin_group IS NOT NULL ORDER BY 1";
        self.db.texts(sql, &[]).await
    }

    /// `action name`, and `by somebody` if it was not the command line.
    async fn log(&self) -> Result<Vec<Option<String>>> {
        let sql = "SELECT action || ' ' || u.display_name
                          || CASE WHEN l.actor_id IS NULL THEN '' ELSE ' by somebody' END
                     FROM instance_audit_log l JOIN users u ON u.id = l.subject_id ORDER BY 1";
        self.db.texts(sql, &[]).await
    }
}

fn texts(all: &[&str]) -> Vec<Option<String>> {
    all.iter().map(|text| Some((*text).to_owned())).collect()
}

/// One set of settings, and what is left with them.
struct Case {
    issuer: Option<&'static str>,
    group: Option<&'static str>,
    policy: PasswordSignIn,
    signed_in: &'static [&'static str],
    admins: &'static [&'static str],
    /// Whose grant is left.
    granted: &'static [&'static str],
    stranded: &'static [&'static str],
}

#[tokio::test]
async fn a_restart_takes_back_what_the_settings_no_longer_give() -> Result<()> {
    use PasswordSignIn::{Admins, Everyone};
    for case in [
        Case {
            issuer: Some(ISSUER),
            group: Some(GROUP),
            policy: Everyone,
            signed_in: &["both", "connected", "group", "password", "provider", "root"],
            admins: &["both", "group", "root"],
            granted: &["both", "group"],
            stranded: &[],
        },
        // Another group, and none.
        Case {
            issuer: Some(ISSUER),
            group: Some("others"),
            policy: Everyone,
            signed_in: &["both", "connected", "group", "password", "provider", "root"],
            admins: &["both", "root"],
            granted: &[],
            stranded: &[],
        },
        Case {
            issuer: Some(ISSUER),
            group: None,
            policy: Everyone,
            signed_in: &["both", "connected", "group", "password", "provider", "root"],
            admins: &["both", "root"],
            granted: &[],
            stranded: &[],
        },
        // Another provider, with the same name for its group.
        Case {
            issuer: Some(OLD_ISSUER),
            group: Some(GROUP),
            policy: Everyone,
            signed_in: &["connected", "old", "password", "root"],
            admins: &["old", "root"],
            granted: &["old"],
            stranded: &[],
        },
        Case {
            issuer: None,
            group: None,
            policy: Everyone,
            signed_in: &["connected", "password", "root"],
            admins: &["root"],
            granted: &[],
            stranded: &[],
        },
        Case {
            issuer: Some(ISSUER),
            group: Some(GROUP),
            policy: Admins,
            signed_in: &["both", "group", "provider", "root"],
            admins: &["both", "group", "root"],
            granted: &["both", "group"],
            stranded: &["old", "password"],
        },
    ] {
        check(&case).await?;
    }
    Ok(())
}

async fn check(case: &Case) -> Result<()> {
    let people = People::new().await?;
    let db = handle(&people.db);
    let what = format!("{:?} {:?} {:?}", case.issuer, case.group, case.policy);
    let mut revoked = vec!["both", "group", "old"];
    revoked.retain(|name| !case.granted.contains(name));
    let revoked: Vec<_> = revoked
        .into_iter()
        .map(|name| Some(format!("sso_admin_revoked {name}")))
        .collect();
    // The second run finds nothing to do, and says the same.
    for _ in 0..2 {
        let provider = case.issuer.map(|issuer| Provider {
            issuer,
            admin_group: case.group,
            fills: &[],
            is_asked_again: false,
        });
        let stranded = db.settle_sso(provider, case.policy).await?;
        let stranded: Vec<&str> = stranded.iter().map(|it| it.display_name.as_str()).collect();
        assert_eq!(stranded, case.stranded, "{what}");
        let (signed_in, admins) = people.signed_in().await?;
        assert_eq!(
            signed_in,
            BTreeSet::from_iter(case.signed_in.iter().copied()),
            "{what}"
        );
        assert_eq!(
            admins,
            BTreeSet::from_iter(case.admins.iter().copied()),
            "{what}"
        );
        assert_eq!(people.granted().await?, texts(case.granted), "{what}");
        assert_eq!(people.log().await?, revoked, "{what}");
    }
    people.db.close().await
}
