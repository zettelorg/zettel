//! A server that is set up with a provider, before anybody uses it.

use anyhow::{Context as _, Result};
use zettel_api::{NewAccounts, PasswordSignIn, ProviderName};
use zettel_db::{Db, Refusal};
use zettel_oidc::{Registration, Settings};
use zettel_oidc_mock::{CLIENT_ID, Counts, MockProvider};
use zettel_server::sso::{AutoRedirect, SsoConfig, policy};
use zettel_server::{AppState, Config, router};
use zettel_test_support::TestDb;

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
async fn somebody_new_gets_no_password_that_would_not_sign_them_in() -> Result<()> {
    let db = TestDb::new().await?;
    for (password_sign_in, refused) in [
        (PasswordSignIn::Everyone, None),
        (PasswordSignIn::Admins, Some(Refusal::PASSWORD_SIGN_IN_OFF)),
    ] {
        let config = Config {
            password_sign_in,
            ..Config::for_tests()
        };
        let state = AppState::new(Db::from_pool(db.pool().clone()), config);
        assert_eq!(policy::new_password_account_allowed(&state).err(), refused);
    }
    db.close().await
}
