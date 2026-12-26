//! A server that is set up with a provider, before anybody uses it.

use anyhow::{Context as _, Result};
use zettel_api::PasswordSignIn;
use zettel_db::{Db, Refusal};
use zettel_oidc_mock::{Counts, MockProvider};
use zettel_server::sso::policy;
use zettel_server::{AppState, Config, router};
use zettel_test_support::TestDb;

use super::rig::config;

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
