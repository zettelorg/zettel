//! Somebody has an account here under another address, has not connected it, and gets a second one from the list.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::PasswordSignIn;
use zettel_test_support::fixtures::PASSWORD;

use super::super::rig::{Browser, landed, link, sign_in};
use super::{Listed, setup};

const SECOND: &str = "SELECT id::text FROM users WHERE display_name = 'ana Example'";

pub(super) fn with_password() -> Value {
    json!({ "purpose": "password_link", "email": "ana@example.org", "password": PASSWORD })
}

impl Listed {
    /// What the guide has an admin do for somebody who has signed in to the second account: a reset link for that one,
    /// which they use. After that, nobody is connected to them at the provider.
    pub(super) async fn frees_the_connection(&mut self) -> Result<()> {
        let second = self.rig.db.texts(SECOND, &[]).await?.pop().flatten();
        let second = second.context("there is no second account")?;
        let made = format!("/api/admin/users/{second}/reset-link");
        let made: Value = self
            .root
            .post(&self.rig.app, &made, Value::Null)
            .await?
            .json()?;
        let url = made["url"].as_str().context("no link")?;
        let (_, token) = url.split_once('#').context("no token")?;
        let used = json!({ "token": token, "password": "battery staple" });
        let mut hers = Browser::default();
        let answer = hers.post(&self.rig.app, "/api/auth/password-reset", used);
        ensure!(answer.await?.status.is_success());
        Ok(())
    }

    /// The last step of it.
    pub(super) async fn disables_the_second(&mut self) -> Result<()> {
        let second = self.rig.db.texts(SECOND, &[]).await?.pop().flatten();
        let path = format!("/api/admin/users/{}", second.context("no second account")?);
        let answer = self
            .root
            .patch(&self.rig.app, &path, json!({ "change": "disable" }));
        ensure!(answer.await?.status.is_success());
        Ok(())
    }
}

/// She has continued with the provider, and landed in the empty account. From then on it is hers, and her own cannot be
/// connected. What `docs/authentik.md` says brings her back into her own account, also where a password lets only admins in.
#[tokio::test]
async fn whoever_landed_in_the_second_account_gets_back_into_the_first() -> Result<()> {
    for policy in [PasswordSignIn::Everyone, PasswordSignIn::Admins] {
        let mut it = Listed::with(|config| {
            setup(config);
            config.password_sign_in = policy;
        })
        .await?;
        let who = it.at_provider("ana", &["family"]);
        it.sync_and_follow().await?;
        let mut lost = Browser::default();
        it.rig.go(&mut lost, sign_in("/"), &who).await?;
        let me = it.rig.me(&mut lost).await?.context("signed in")?;
        assert_ne!(me.user_id, it.rig.ana.id, "the empty one");
        // With her password, or signed in with it, as the server wants it.
        let own = match policy {
            PasswordSignIn::Everyone => (Browser::of(&it.rig.ana), link()),
            PasswordSignIn::Admins => (Browser::default(), with_password()),
        };
        let (mut browser, purpose) = own.clone();
        let refused = it.rig.go(&mut browser, purpose, &who).await?;
        assert!(landed(&refused)?.contains("already_linked"), "{refused:?}");

        it.frees_the_connection().await?;
        it.sync_and_follow().await?;
        let (mut hers, purpose) = own;
        let answer = it.rig.go(&mut hers, purpose, &who).await?;
        assert_eq!(landed(&answer)?, "/connect", "{policy:?}");
        assert_eq!(it.rig.say_yes(&mut hers).await?.status.as_u16(), 204);
        it.disables_the_second().await?;
        it.sync_and_follow().await?;
        for mut browser in [hers, Browser::default()] {
            it.rig.go(&mut browser, sign_in("/"), &who).await?;
            let me = it.rig.me(&mut browser).await?.context("signed in")?;
            assert_eq!(me.user_id, it.rig.ana.id);
            assert_eq!(me.workspaces.len(), 1, "what her groups give");
        }
        let open = "SELECT 'x' FROM users WHERE display_name IN ('ana Example', 'Ana') AND disabled_at IS NULL";
        assert_eq!(it.rig.count(open).await?, 1);
        it.close().await?;
    }
    Ok(())
}

/// Nobody has signed in to it yet. She connects her own as ever, and the other one is over.
#[tokio::test]
async fn an_unused_second_account_is_in_nobodys_way() -> Result<()> {
    let mut it = Listed::new().await?;
    let who = it.at_provider("ana", &["family"]);
    it.sync_and_follow().await?;
    let mut browser = Browser::of(&it.rig.ana);
    let answer = it.rig.go(&mut browser, link(), &who).await?;
    assert_eq!(landed(&answer)?, "/connect");
    let question: Value = browser
        .get(&it.rig.app, super::super::rig::CONNECT)
        .await?
        .json()?;
    assert_eq!(question["replaces_unused"], true);
    assert_eq!(it.rig.say_yes(&mut browser).await?.status.as_u16(), 204);
    it.follow().await?;
    let me = it.rig.me(&mut browser).await?.context("signed in")?;
    assert_eq!(me.workspaces.len(), 1);
    it.close().await
}
