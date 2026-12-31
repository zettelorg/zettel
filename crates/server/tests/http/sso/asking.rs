//! The server asks the provider about people again, without them. `crates/db/tests/db/sso/asking` has what an answer
//! means and whose turn it is. Here is what goes to the provider, and what comes of its answers.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use axum::http::{Method, header};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use zettel_api::{
    ApiTokenSecret, GroupEffect, GroupRule, InstanceRole, InviteRole, NewAccounts, ProviderChanges,
    SsoOverview, WorkspaceRole,
};
use zettel_oidc_mock::{Ended, Endpoint, Misbehaviour, Persona, Trouble};
use zettel_server::sso::run_sso_questions;
use zettel_server::{Config, SecretKey, SecretKeys, run_sealing, settle_secret_keys};
use zettel_test_support::until;

use super::join::{roles, workspaces};
use super::logout::send;
use super::rig::{Browser, GROUP, Rig, landed, link, sign_in};

const OFFLINE: &str = "openid profile email offline_access";
const FAMILY: (&str, WorkspaceRole) = ("family", WorkspaceRole::Member);

/// `family=family:member:follow`, and whoever the provider lets in gets an account.
fn setup(config: &mut Config) {
    config.secret_key = SecretKey::parse("ZETTEL_SECRET_KEY", &"5e".repeat(32))
        .ok()
        .map(Into::into);
    let Some(sso) = &mut config.sso else { return };
    sso.new_accounts = NewAccounts::Anyone;
    let family = "family".to_owned().try_into().ok();
    sso.workspaces.extend(family.map(|workspace| GroupRule {
        group: "family".to_owned(),
        workspace,
        role: InviteRole::Member,
        effect: GroupEffect::Follow,
    }));
}

pub(super) struct Asking(pub(super) Rig);

impl Asking {
    pub(super) async fn new() -> Result<Self> {
        let rig = Rig::asking_for(OFFLINE, setup).await?;
        workspaces(&rig).await?;
        Ok(Self(rig))
    }

    /// Somebody signs in at a new browser. They are in these groups from now on.
    pub(super) async fn signs_in(&self, name: &str, groups: &[&str]) -> Result<Browser> {
        let mut who = Persona::new(name);
        who.groups = groups.iter().map(|&group| group.to_owned()).collect();
        self.0.provider.welcome(who.clone());
        let mut browser = Browser::default();
        let answer = self.0.go(&mut browser, sign_in("/"), &who).await?;
        assert_eq!(landed(&answer)?, "/");
        Ok(browser)
    }

    /// Their groups change at the provider, and nobody signs in.
    pub(super) fn regroup(&self, name: &str, groups: &[&str]) {
        let mut who = Persona::new(name);
        who.groups = groups.iter().map(|&group| group.to_owned()).collect();
        self.0.provider.welcome(who);
    }

    /// Six minutes later, and until what is waited for is so, a server asks about whoever has a turn.
    pub(super) async fn asks_until(
        &self,
        what: &str,
        is_so: impl AsyncFnMut() -> Result<bool>,
    ) -> Result<()> {
        self.asks_after("6 minutes", what, is_so).await
    }

    pub(super) async fn asks_after(
        &self,
        time: &str,
        what: &str,
        is_so: impl AsyncFnMut() -> Result<bool>,
    ) -> Result<()> {
        let sql = "UPDATE sso_refresh_tokens
                      SET signed_in_at = signed_in_at - $1::text::interval,
                          began_at = began_at - $1::text::interval,
                          given_at = given_at - $1::text::interval, accepted_at = accepted_at - $1::text::interval,
                          asked_at = asked_at - $1::text::interval, refused_at = refused_at - $1::text::interval,
                          last_refused_at = last_refused_at - $1::text::interval,
                          logged_out_at = logged_out_at - $1::text::interval,
                          doubted_at = doubted_at - $1::text::interval, called_at = called_at - $1::text::interval,
                          next_at = next_at - $1::text::interval";
        self.0.db.run(sql, &[time]).await?;
        let stop = CancellationToken::new();
        let mut server = JoinSet::new();
        server.spawn(run_sso_questions(self.0.state.clone(), stop.clone()));
        let found = until(what, is_so).await;
        stop.cancel();
        while let Some(ended) = server.join_next().await {
            ended?;
        }
        found
    }

    /// Until every token was taken once more, but for those that were refused before.
    pub(super) async fn asks_about_everybody(&self) -> Result<()> {
        let before = self.stored().await?;
        self.asks_until("everybody was asked about", async || {
            let now = self.stored().await?;
            Ok(before.iter().all(|token| !now.contains(token)))
        })
        .await
    }

    pub(super) async fn stored(&self) -> Result<Vec<Option<String>>> {
        let sql =
            "SELECT encode(sealed, 'escape') FROM sso_refresh_tokens WHERE refused_at IS NULL";
        self.0.db.texts(sql, &[]).await
    }

    pub(super) async fn is_signed_in(&self, browser: &mut Browser) -> Result<bool> {
        Ok(self.0.me(browser).await?.is_some())
    }

    pub(super) async fn changes(&self) -> Result<ProviderChanges> {
        let answer = Browser::of(&self.0.root)
            .get(&self.0.app, "/api/admin/sso")
            .await?;
        let mut shown: SsoOverview = answer.json()?;
        Ok(shown.providers.pop().context("no provider")?.changes)
    }

    pub(super) async fn close(self) -> Result<()> {
        self.0.db.close().await
    }
}

/// Nobody signs in again. She joins, becomes an admin of the server, has another name, and loses all but the name.
#[tokio::test]
async fn a_change_at_the_provider_counts_in_sessions_that_are_open() -> Result<()> {
    let it = Asking::new().await?;
    let mut cy = it.signs_in("cy", &["others"]).await?;
    let seen = async |cy: &mut Browser| {
        let me = it.0.me(cy).await?.context("signed out")?;
        let roles: Vec<String> = roles(&me)
            .iter()
            .map(|(slug, _)| (*slug).to_owned())
            .collect();
        anyhow::Ok((me.instance_role, roles, me.display_name.as_str().to_owned()))
    };
    let own = |name: &str| name.to_owned();
    assert_eq!(
        seen(&mut cy).await?,
        (InstanceRole::User, vec![], own("cy Example"))
    );

    let mut who = Persona::new("cy");
    who.groups = vec![own("family"), own(GROUP)];
    who.name = own("Cy Smith");
    it.0.provider.welcome(who.clone());
    let expected = (InstanceRole::Admin, vec![own("family")], own("Cy Smith"));
    let mut looking = cy.clone();
    it.asks_until("she has it", async || {
        Ok(seen(&mut looking).await? == expected)
    })
    .await?;

    who.groups = vec![own("others")];
    it.0.provider.welcome(who);
    let expected = (InstanceRole::User, vec![], own("Cy Smith"));
    it.asks_until("she has lost it", async || {
        Ok(seen(&mut looking).await? == expected)
    })
    .await?;
    it.close().await
}

/// An answer that names no group is what a provider says that is set up wrongly.
#[tokio::test]
async fn an_answer_without_groups_takes_nothing_away() -> Result<()> {
    let it = Asking::new().await?;
    let mut cy = it.signs_in("cy", &["family", GROUP]).await?;
    let says = |value: Value| vec![Misbehaviour::Claim("groups", value)];
    for misbehaviour in [
        says(json!([])),
        says(json!("others")),
        says(json!([7])),
        vec![
            Misbehaviour::NoClaim("groups"),
            Misbehaviour::Userinfo("groups", Value::Null),
        ],
    ] {
        for how in &misbehaviour {
            it.0.provider.misbehave(how.clone());
        }
        it.asks_about_everybody().await?;
        let me = it.0.me(&mut cy).await?.context("signed out")?;
        assert_eq!(roles(&me), [FAMILY], "{misbehaviour:?}");
        assert_eq!(me.instance_role, InstanceRole::Admin, "{misbehaviour:?}");
        it.0.provider.behave();
    }
    it.close().await
}

/// Whoever is deactivated has nothing left within minutes, whatever they came in with, and gets it all back with the
/// next sign-in once the provider lets them.
#[tokio::test]
async fn whoever_is_deactivated_is_out_and_nobody_else() -> Result<()> {
    let it = Asking::new().await?;
    // He came long before her, so he can show that her refusal is about her.
    let mut dan = it.signs_in("dan", &["family"]).await?;
    let long_ago = "UPDATE sso_refresh_tokens SET signed_in_at = signed_in_at - interval '1 hour'";
    it.0.db.run(long_ago, &[]).await?;
    let mut cy = it.signs_in("cy", &["family"]).await?;
    let new = json!({ "name": "script", "scope": "write", "lifetime": "week",
                      "reach": { "kind": "workspace" } });
    let me = it.0.me(&mut cy).await?.context("signed in")?;
    let workspace = me.workspaces.first().context("no workspace")?.id.0;
    let uri = format!("/api/workspaces/{workspace}/tokens");
    let made: Value = cy.post(&it.0.app, &uri, new).await?.json()?;
    let secret: ApiTokenSecret = serde_json::from_value(made["secret"].clone())
        .with_context(|| format!("no token: {made}"))?;
    let program = async || {
        let uri = format!("/api/workspaces/{workspace}/spaces");
        let call = it.0.app.call(Method::GET, &uri);
        let answer = call
            .header(header::AUTHORIZATION, format!("Bearer {}", secret.expose()))
            .send()
            .await?;
        anyhow::Ok(answer.status.as_u16())
    };
    assert_eq!(program().await?, 200);

    it.0.provider.deactivate(&Persona::new("cy"));
    let refused = "SELECT subject FROM sso_refresh_tokens WHERE refused_at IS NOT NULL";
    it.asks_until("she is refused", async || {
        Ok(it.0.count(refused).await? == 1)
    })
    .await?;
    assert!(it.is_signed_in(&mut cy).await?, "nothing is certain yet");
    let mut looking = cy.clone();
    it.asks_until("she is signed out", async || {
        Ok(!it.is_signed_in(&mut looking).await?)
    })
    .await?;
    assert_eq!(program().await?, 401);
    assert!(it.is_signed_in(&mut dan).await?);
    assert_eq!(roles(&it.0.me(&mut dan).await?.context("out")?), [FAMILY]);

    it.0.provider.reactivate(&Persona::new("cy"));
    let mut back = it.signs_in("cy", &["family"]).await?;
    assert_eq!(roles(&it.0.me(&mut back).await?.context("out")?), [FAMILY]);
    assert_eq!(program().await?, 200);
    it.close().await
}

/// She is the only one who is connected. The provider says that her session is over, and refuses her token: that is
/// enough. But only its own word counts, about this server, and written now. And if she only signs out there, she stays.
#[tokio::test]
async fn whoever_is_the_only_one_is_out_by_the_word_of_the_provider() -> Result<()> {
    let it = Asking::new().await?;
    let mut cy = it.signs_in("cy", &["family"]).await?;
    let who = Persona::new("cy");
    let new = json!({ "name": "script", "scope": "read", "lifetime": "week",
                      "reach": { "kind": "workspace" } });
    let me = it.0.me(&mut cy).await?.context("signed in")?;
    let workspace = me.workspaces.first().context("no workspace")?.id.0;
    let uri = format!("/api/workspaces/{workspace}/tokens");
    let made: Value = cy.post(&it.0.app, &uri, new).await?.json()?;
    let secret: ApiTokenSecret = serde_json::from_value(made["secret"].clone())?;
    let program = async || {
        let uri = format!("/api/workspaces/{workspace}/spaces");
        let call = it.0.app.call(Method::GET, &uri);
        let key = format!("Bearer {}", secret.expose());
        let answer = call.header(header::AUTHORIZATION, key).send().await?;
        anyhow::Ok(answer.status.as_u16())
    };
    let told = async |how: Option<Misbehaviour>| {
        let provider = &it.0.provider;
        how.into_iter().for_each(|how| provider.misbehave(how));
        let token = provider.logout_token(Ended::AllOf(&who))?;
        provider.behave();
        let answer = send(&it.0.app, format!("logout_token={token}"), None).await?;
        anyhow::Ok(answer.status.as_u16())
    };
    let said = "SELECT subject FROM sso_refresh_tokens WHERE logged_out_at IS NOT NULL";

    assert_eq!(told(None).await?, 204);
    assert_eq!(it.0.count(said).await?, 1);
    it.asks_about_everybody().await?;
    assert_eq!(it.0.count(said).await?, 0, "she is still known");
    assert_eq!(program().await?, 200);

    let ago = |seconds: u64| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        anyhow::Ok(json!(now?.as_secs().saturating_sub(seconds)))
    };
    it.0.provider.deactivate(&who);
    for (how, status) in [
        (Misbehaviour::ForeignKey, 400),
        (
            Misbehaviour::Claim("iss", json!("https://sso.example.net/")),
            400,
        ),
        (Misbehaviour::Claim("aud", json!("another-client")), 400),
        (Misbehaviour::Claim("exp", ago(3600)?), 400),
        // It holds, and is older than the last time that the provider knew her.
        (Misbehaviour::Claim("iat", ago(600)?), 204),
    ] {
        assert_eq!(told(Some(how.clone())).await?, status, "{how:?}");
        assert_eq!(it.0.count(said).await?, 0, "{how:?}");
    }

    assert_eq!(told(None).await?, 204);
    let refused = "SELECT subject FROM sso_refresh_tokens WHERE refused_at IS NOT NULL";
    it.asks_until("she is refused", async || {
        Ok(it.0.count(refused).await? == 1)
    })
    .await?;
    assert_eq!(program().await?, 200, "it may be for a moment only");
    let suspended = "SELECT id::text FROM users WHERE disabled_by_provider";
    it.asks_after("1 minute", "she is let go", async || {
        Ok(it.0.count(suspended).await? == 1)
    })
    .await?;
    assert_eq!(program().await?, 401);
    it.close().await
}

/// A provider that ends all that came of a sign-in after a fixed time does so to whoever came first, then to the next
/// one, and all of them are at work.
#[tokio::test]
async fn a_provider_that_ends_old_grants_signs_nobody_out() -> Result<()> {
    let it = Asking::new().await?;
    let mut people = Vec::new();
    for name in ["cy", "dan", "eve"] {
        people.push(it.signs_in(name, &["family"]).await?);
    }
    for ended in 1..=2 {
        it.0.provider.end_oldest_grant();
        let refused = "SELECT subject FROM sso_refresh_tokens WHERE refused_at IS NOT NULL";
        it.asks_until("the next one is refused", async || {
            Ok(it.0.count(refused).await? == ended)
        })
        .await?;
        for _ in 0..3 {
            it.asks_about_everybody().await?;
        }
        for browser in &mut people {
            assert!(it.is_signed_in(browser).await?, "after {ended}");
        }
    }
    it.close().await
}

/// Whatever is wrong with the provider, everybody goes on, and admins see what it is.
#[tokio::test]
async fn trouble_at_the_provider_removes_nobody() -> Result<()> {
    let it = Asking::new().await?;
    let mut cy = it.signs_in("cy", &["family"]).await?;
    let mut dan = it.signs_in("dan", &["family"]).await?;
    let trouble = async || {
        Ok::<_, anyhow::Error>(match it.changes().await? {
            ProviderChanges::WithinMinutes { trouble, .. } => trouble,
            other @ (ProviderChanges::AtSignIn | ProviderChanges::WithoutSecretKey) => {
                anyhow::bail!("{other:?}")
            }
        })
    };
    assert_eq!(trouble().await?, None);
    let at_token = |trouble| Misbehaviour::At(Endpoint::Token, trouble);
    for (rule, expected) in [
        (at_token(Trouble::Status(500, String::new())), "500"),
        (at_token(Trouble::Status(400, "no".to_owned())), "400"),
        (
            at_token(Trouble::Status(
                401,
                r#"{"error":"invalid_client"}"#.to_owned(),
            )),
            "invalid_client",
        ),
        (Misbehaviour::ForeignKey, "signature"),
        (
            Misbehaviour::Claim("sub", json!("somebody-else")),
            "somebody else",
        ),
        // Last, because the client believes it for some seconds.
        (Misbehaviour::Down, "503"),
    ] {
        it.0.provider.misbehave(rule.clone());
        it.asks_until(&format!("{rule:?} is seen"), async || {
            let now = trouble().await?;
            Ok(now.is_some_and(|why| why.contains(expected)))
        })
        .await?;
        it.0.provider.behave();
        for browser in [&mut cy, &mut dan] {
            let me = it.0.me(browser).await?.context("signed out")?;
            assert_eq!(roles(&me), [FAMILY], "{rule:?}");
        }
        it.asks_about_everybody().await?;
        assert_eq!(trouble().await?, None, "{rule:?}");
    }

    // It refuses all tokens, as if everybody were gone.
    it.0.provider.misbehave(Misbehaviour::RefusesToRefresh);
    let refused = "SELECT subject FROM sso_refresh_tokens WHERE refused_at IS NOT NULL";
    it.asks_until("both are refused", async || {
        Ok(it.0.count(refused).await? == 2)
    })
    .await?;
    let asked = it.0.provider.requests().token;
    // Otherwise they have their next turn only after 45 minutes.
    let turn = "UPDATE sso_refresh_tokens SET next_at = now()";
    it.0.db.run(turn, &[]).await?;
    it.asks_until("both are asked about again", async || {
        Ok(it.0.provider.requests().token >= asked + 2)
    })
    .await?;
    assert_eq!(it.0.count(refused).await?, 2);
    assert!(it.is_signed_in(&mut cy).await? && it.is_signed_in(&mut dan).await?);
    it.close().await
}

/// It is a secret of the person: nobody who has the database alone can ask the provider with it, and one that was
/// moved to somebody else opens for nobody.
#[tokio::test]
async fn a_token_is_stored_sealed_and_for_one_person() -> Result<()> {
    let it = Asking::new().await?;
    it.signs_in("cy", &["family"]).await?;
    it.signs_in("dan", &["family"]).await?;
    let stored = it.stored().await?;
    assert_eq!(stored.len(), 2);
    for secret in it.0.provider.secrets() {
        let is_there = |text: &Option<String>| text.as_ref().is_some_and(|it| it.contains(&secret));
        assert!(!stored.iter().any(is_there), "{secret}");
    }
    let asked = it.0.provider.requests().token;
    let swap = "UPDATE sso_refresh_tokens t SET sealed = o.sealed
                  FROM sso_refresh_tokens o WHERE o.subject <> t.subject";
    it.0.db.run(swap, &[]).await?;
    let aside = "SELECT subject FROM sso_refresh_tokens WHERE closed_at IS NOT NULL";
    it.asks_until("both are set aside", async || {
        Ok(it.0.count(aside).await? == 2)
    })
    .await?;
    assert_eq!(it.stored().await?.len(), 2, "a key may be missing");
    assert_eq!(it.0.provider.requests().token, asked);
    it.close().await
}

/// Without the scope, or without a secret key, everything is as it was before there was any of this.
#[tokio::test]
async fn a_server_that_cannot_ask_keeps_nothing_and_says_so() -> Result<()> {
    let keyless = |config: &mut Config| {
        setup(config);
        config.secret_key = None;
    };
    let online = "openid profile email";
    for (rig, expected) in [
        (
            Rig::asking_for(online, setup).await?,
            ProviderChanges::AtSignIn,
        ),
        (
            Rig::asking_for(OFFLINE, keyless).await?,
            ProviderChanges::WithoutSecretKey,
        ),
    ] {
        let it = Asking(rig);
        workspaces(&it.0).await?;
        it.signs_in("cy", &["family"]).await?;
        assert_eq!(it.stored().await?, []);
        assert_eq!(it.changes().await?, expected);
        // It has nothing to do, and ends by itself.
        run_sso_questions(it.0.state.clone(), CancellationToken::new()).await;
        it.close().await?;
    }

    // The provider does not offer it. People sign in all the same, and admins see who that is.
    let it = Asking::new().await?;
    it.0.provider.offer_no_refresh_tokens();
    it.signs_in("cy", &["family"]).await?;
    let ProviderChanges::WithinMinutes { people, others, .. } = it.changes().await? else {
        anyhow::bail!("it asks for it");
    };
    let others: Vec<&str> = others.iter().map(|one| one.display_name.as_str()).collect();
    assert_eq!((people, others), (0, vec!["cy Example"]));
    it.close().await
}

/// Whoever connects an account that they have signs in through the provider later, or never. The rules look at their
/// groups all the same.
#[tokio::test]
async fn whoever_connected_their_account_gets_what_their_groups_give() -> Result<()> {
    let mut it = Asking::new().await?;
    it.0.who.groups = vec!["family".to_owned()];
    it.0.provider.welcome(it.0.who.clone());
    let mut ana = Browser::of(&it.0.ana);
    it.0.go(&mut ana, link(), &it.0.who).await?;
    assert_eq!(it.stored().await?, []);
    assert_eq!(it.0.say_yes(&mut ana).await?.status.as_u16(), 204);
    let mut looking = ana.clone();
    it.asks_until("she is in the workspace", async || {
        let me = it.0.me(&mut looking).await?.context("signed out")?;
        Ok(roles(&me) == [FAMILY])
    })
    .await?;
    it.regroup("ana", &["others"]);
    let sql = "SELECT u.display_name FROM memberships m JOIN users u ON u.id = m.user_id
                WHERE u.instance_role <> 'admin'";
    it.asks_until("she is out again", async || Ok(it.0.count(sql).await? == 0))
        .await?;
    let me = it.0.me(&mut ana).await?.context("signed out")?;
    assert_eq!(roles(&me), []);
    it.close().await
}

/// The secret key is another one, and the one from before is beside it. Nobody has to sign in for that, not even once the old
/// one is gone.
#[tokio::test]
async fn a_changed_secret_key_costs_nobody_a_sign_in() -> Result<()> {
    let it = Asking::new().await?;
    let mut cleo = it.signs_in("cleo", &["family"]).await?;
    let key = |digits: &str| SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32));
    let both = SecretKeys::from(key("6f")?).after(vec![key("5e")?]);
    let both = both.context("the same key twice")?;
    let db = it.0.state.db().clone();
    let sealed = it.stored().await?;
    let again = settle_secret_keys(&db, Some(&both)).await?;
    let again = again.context("nothing to do")?;
    run_sealing(db, again, CancellationToken::new()).await;
    assert_ne!(it.stored().await?, sealed);

    let new = key("6f")?.into();
    let it = Asking(it.0.started_again(|config| config.secret_key = Some(new)));
    it.regroup("cleo", &["others"]);
    it.asks_until("she has left", async || {
        Ok(roles(&it.0.me(&mut cleo).await?.context("signed out")?).is_empty())
    })
    .await?;
    it.close().await
}
