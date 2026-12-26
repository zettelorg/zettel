//! The ways into one's own account, and what admins see of the settings.

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{
    AccountSignIn, ApiErrorCode, ChangeKey, LinkState, PasswordState, PendingConnection,
    SsoOverview,
};
use zettel_oidc_mock::Misbehaviour;

use super::rig::{Browser, CONNECT, GROUP, Rig, again, link, sign_in, yes};
use crate::support::App;

const SIGN_IN: &str = "/api/me/sign-in";

#[tokio::test]
async fn the_security_page_shows_the_connection_and_can_end_it() -> Result<()> {
    let rig = Rig::new().await?;
    let mut ana = Browser::of(&rig.ana);
    let shown: AccountSignIn = ana.get(&rig.app, SIGN_IN).await?.json()?;
    assert_eq!(shown.password, PasswordState::Set);
    assert_eq!(shown.providers[0].link, LinkState::NotLinked);
    let answer = ana.delete(&rig.app, "/api/me/sign-in/oidc").await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));

    rig.connect(&rig.ana, &rig.who).await?;
    let mut at_provider = Browser::default();
    rig.go(&mut at_provider, sign_in("/"), &rig.who).await?;
    let shown: Value = ana.get(&rig.app, SIGN_IN).await?.json()?;
    let link = &shown["providers"][0];
    assert_eq!(
        (&link["provider"], &link["name"]),
        (&json!("oidc"), &json!("authentik"))
    );
    assert_eq!(link["link"]["email"], "ana@example.test");
    assert_eq!(link["link"]["disconnect"], "allowed");
    assert!(link["link"]["last_used_at"].is_string());

    let answer = ana.delete(&rig.app, "/api/me/sign-in/other").await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    let answer = ana.delete(&rig.app, "/api/me/sign-in/oidc").await?;
    assert_eq!(answer.status.as_u16(), 204);
    assert!(rig.me(&mut at_provider).await?.is_none());
    assert!(rig.me(&mut ana).await?.is_some());

    let without = App::new(&rig.db);
    let shown: AccountSignIn = ana.get(&without, SIGN_IN).await?.json()?;
    assert_eq!(
        (shown.password, shown.providers),
        (PasswordState::Set, vec![])
    );
    rig.db.close().await
}

/// The world of the sweep has no provider, so these two are not in `sweep/once.rs`.
#[tokio::test]
async fn a_connection_is_made_and_ended_once_however_often_the_request_comes() -> Result<()> {
    let rig = Rig::new().await?;
    let mut ana = Browser::of(&rig.ana);
    rig.go(&mut ana, link(), &rig.who).await?;
    let question: PendingConnection = ana.get(&rig.app, CONNECT).await?.json()?;
    // What the browser sends again has the cookies of the first request.
    ana.key = Some(ChangeKey::generate());
    let mut again = ana.clone();
    let answer = ana.post(&rig.app, CONNECT, yes(question.id)).await?;
    assert_eq!(answer.status.as_u16(), 204);
    let answer = again.post(&rig.app, CONNECT, yes(question.id)).await?;
    assert_eq!(answer.refused_as()?, (409, ApiErrorCode::AlreadyDone));

    ana.key = Some(ChangeKey::generate());
    let answer = ana.delete(&rig.app, "/api/me/sign-in/oidc").await?;
    assert_eq!(answer.status.as_u16(), 204);
    // Connected again meanwhile, which a second one must not end.
    rig.connect(&rig.ana, &rig.who).await?;
    let answer = ana.delete(&rig.app, "/api/me/sign-in/oidc").await?;
    assert_eq!(answer.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    assert_eq!(rig.count("SELECT subject FROM identities").await?, 1);
    rig.db.close().await
}

#[tokio::test]
async fn the_only_way_in_cannot_be_ended() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    rig.db
        .run("UPDATE users SET password_hash = NULL", &[])
        .await?;
    let mut ana = Browser::default();
    rig.go(&mut ana, again(), &rig.who).await?;
    let answer = ana.delete(&rig.app, "/api/me/sign-in/oidc").await?;
    assert_eq!(answer.refused_as()?, (409, ApiErrorCode::Conflict));
    rig.db.close().await
}

#[tokio::test]
async fn admins_see_whether_it_works_and_never_the_secret() -> Result<()> {
    let rig = Rig::new().await?;
    let mut root = Browser::of(&rig.root);
    let answer = root.get(&rig.app, "/api/admin/sso").await?;
    let text = String::from_utf8_lossy(&answer.body).into_owned();
    assert!(!text.contains(rig.provider.client_secret()), "{text}");
    let shown: Value = answer.json()?;
    let provider = &shown["providers"][0];
    assert_eq!(provider["check"], json!({ "state": "working" }));
    assert_eq!(provider["issuer"], rig.provider.issuer());
    assert_eq!(provider["admin_group"], GROUP);
    assert_eq!(
        (&provider["redirect_uri"], &provider["logout_uri"]),
        (
            &json!("http://localhost:8080/api/auth/sso/oidc/callback"),
            &json!("http://localhost:8080/api/auth/sso/oidc/logout"),
        )
    );
    assert_eq!(shown["unlinked"][0]["email"], "ana@example.org");
    assert_eq!(shown["unlinked"].as_array().map(Vec::len), Some(1));

    // The likeliest mistake: no signing key is chosen at the provider.
    let no_keys = Misbehaviour::KeySet(json!({}));
    let broken = Rig::new().await?;
    broken.provider.misbehave(no_keys);
    let answer = Browser::of(&broken.root)
        .get(&broken.app, "/api/admin/sso")
        .await?;
    let shown: Value = answer.json()?;
    let reason = shown["providers"][0]["check"]["reason"].to_string();
    assert!(reason.contains("signing key"), "{reason}");
    broken.db.close().await?;

    let without = App::new(&rig.db);
    let shown: SsoOverview = root.get(&without, "/api/admin/sso").await?.json()?;
    assert_eq!((shown.providers, shown.unlinked), (vec![], vec![]));
    rig.db.close().await
}
