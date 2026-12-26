//! A server that is set up with a provider, before anybody uses it.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, NewAccounts, PasswordSignIn, ProviderName};
use zettel_db::{Db, DbError};
use zettel_oidc::{Registration, Settings};
use zettel_oidc_mock::{CLIENT_ID, Counts, MockProvider};
use zettel_server::sso::{AutoRedirect, SsoConfig, policy};
use zettel_server::{AppState, Config, router};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{ISSUER, World};

fn config(provider: &MockProvider) -> Result<Config> {
    let config = Config::for_tests();
    let settings = Settings::new(Registration {
        issuer: provider.issuer(),
        client_id: CLIENT_ID,
        client_secret: provider.client_secret(),
        scopes: "openid profile email",
        redirect_uri: &config.public_url.link("/api/auth/sso/oidc/callback"),
        other_audiences: &[],
    })?;
    let sso = SsoConfig {
        issuer: provider.issuer().to_owned(),
        client_id: CLIENT_ID.to_owned(),
        settings,
        name: ProviderName::try_from("authentik".to_owned())?,
        new_accounts: NewAccounts::Invited,
        admin_group: None,
        workspaces: Vec::new(),
        session_days: 7,
        auto_redirect: AutoRedirect::Off,
    };
    Ok(Config {
        sso: Some(sso),
        ..config
    })
}

/// It may be down while this server starts, and people with a password must get in all the same.
#[tokio::test]
async fn the_provider_is_not_asked_before_somebody_needs_it() -> Result<()> {
    let db = TestDb::new().await?;
    let provider = MockProvider::start().await?;
    let state = AppState::new(Db::from_pool(db.pool().clone()), config(&provider)?);
    let _app = router(state.clone());
    let sso = state.sso().context("no provider")?;
    assert_eq!(sso.config().issuer, provider.issuer());
    assert_eq!(provider.requests(), Counts::default());

    sso.client().check().await?;
    assert_ne!(provider.requests(), Counts::default());
    db.close().await
}

#[tokio::test]
async fn under_the_policy_for_admins_only_their_passwords_count() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    // One through the group is none here.
    let by_group = &world.a.owner;
    by_group.connect(db.pool(), ISSUER, Some("admins")).await?;
    by_group.began_at(db.pool(), ISSUER).await?;
    for (password_sign_in, off) in [
        (PasswordSignIn::Everyone, None),
        (
            PasswordSignIn::Admins,
            Some(ApiErrorCode::PasswordSignInOff),
        ),
    ] {
        let config = Config {
            password_sign_in,
            ..Config::for_tests()
        };
        let state = AppState::new(Db::from_pool(db.pool().clone()), config);
        policy::password_allowed(&state, world.instance_admin.id).await?;
        for actor in [by_group, &world.a.member] {
            let refused = match policy::password_allowed(&state, actor.id).await {
                Ok(()) => None,
                Err(DbError::Refused(refusal)) => Some(refusal.code),
                Err(other) => return Err(other.into()),
            };
            assert_eq!(refused, off, "{}", actor.email);
        }
        let new = policy::new_password_account_allowed(&state);
        assert_eq!(new.err().map(|refusal| refusal.code), off);
    }
    db.close().await
}
