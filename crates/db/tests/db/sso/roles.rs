//! Who is an admin of the server, and in which sessions.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, InstanceRole, PasswordSignIn};
use zettel_db::{Credential, Principal, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER};

use crate::identity::sessions::{new_secret, new_session, verified};
use crate::support::{handle, refused_as, session};

const ELSEWHERE: &str = "https://elsewhere.example.org/";

/// How the browser got its session.
#[derive(Debug, Clone, Copy)]
enum Began {
    WithPassword,
    AtProvider,
    /// At a provider that says nothing about groups. Another one may.
    AtProviderWithoutGrant,
    /// At the provider, from which the account was disconnected since.
    BeforeDisconnecting,
}

impl Began {
    const ALL: [Self; 4] = [
        Self::WithPassword,
        Self::AtProvider,
        Self::AtProviderWithoutGrant,
        Self::BeforeDisconnecting,
    ];

    async fn apply(self, db: &TestDb, actor: &Actor) -> Result<()> {
        let pool = db.pool();
        match self {
            Self::WithPassword => Ok(()),
            Self::AtProvider => actor.began_at(pool, ISSUER).await,
            Self::AtProviderWithoutGrant => {
                actor.connect(pool, ELSEWHERE, None).await?;
                actor.began_at(pool, ELSEWHERE).await
            }
            Self::BeforeDisconnecting => {
                actor.began_at(pool, ISSUER).await?;
                let disconnect = "DELETE FROM identities WHERE user_id = $1::uuid";
                db.run(disconnect, &[&actor.id.0.to_string()]).await?;
                Ok(())
            }
        }
    }
}

/// Every way to be an admin, in every kind of session, wherever the role is read.
#[tokio::test]
async fn a_group_makes_admins_only_in_sessions_that_began_at_the_provider() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = handle(&test_db);
    let mut wrong = Vec::new();
    for by_hand in [InstanceRole::User, InstanceRole::Admin] {
        for group in [None, Some("admins")] {
            for began in Began::ALL {
                let case = format!("{by_hand:?}, group {group:?}, {began:?}");
                let name = format!("{}-{}-{began:?}", by_hand.as_str(), group.is_some());
                let actor = Actor::create(test_db.pool(), &name, by_hand).await?;
                actor.connect(test_db.pool(), ISSUER, group).await?;
                began.apply(&test_db, &actor).await?;

                let by_group = group.is_some() && matches!(began, Began::AtProvider);
                let expected = if by_group {
                    InstanceRole::Admin
                } else {
                    by_hand
                };
                let found = session(&db, &actor).await?.context("signed in")?;
                let open = Principal::from(found.clone());
                let again = db.revalidate(&open).await?.context("still signed in")?;
                let Credential::Session { instance_role, .. } = again.credential() else {
                    anyhow::bail!("not a session: {again:?}");
                };
                let is_admin = found.instance_admin().is_some();
                let seen = [
                    found.instance_role(),
                    *instance_role,
                    db.me(&found).await?.instance_role,
                ];
                if seen != [expected; 3] || is_admin != (expected == InstanceRole::Admin) {
                    wrong.push(format!("{case}: {seen:?}, admin {is_admin}"));
                }

                let password = verified(test_db.pool(), &actor).await?;
                for (policy, may) in [
                    (PasswordSignIn::Everyone, true),
                    (PasswordSignIn::Admins, by_hand == InstanceRole::Admin),
                ] {
                    let secret = SecretHash::of(&new_secret());
                    let new = new_session(&secret);
                    let signed_in = db
                        .start_session(actor.id, &password, new, policy, None)
                        .await;
                    let role = signed_in.as_ref().ok().map(|me| me.instance_role);
                    assert_eq!(role, may.then_some(by_hand), "{case}, {policy:?}");
                    let off = (!may).then_some(ApiErrorCode::PasswordSignInOff);
                    assert_eq!(refused_as(signed_in), off, "{case}, {policy:?}");
                    db.end_session(&secret).await?;
                }
            }
        }
    }
    assert_eq!(wrong, [""; 0]);
    test_db.close().await
}
