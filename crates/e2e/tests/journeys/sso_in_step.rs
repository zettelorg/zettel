//! What changes at the provider counts for whoever is there already, and nobody signs in for that.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, ApiErrorCode, Grantee, TokenScope};
use zettel_e2e::{Member, Person, Provider, Settings, Stage, refused, until};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;
use zettel_test_support::page_client::Gone;
use zettel_test_support::socket::Heard;

use super::sso::{me, sign_in};
use super::sso_app::signs_in_to_the_app;
use super::sso_groups::hears_at_last;

/// 4401: they are nobody here any more. 4403: they may not be there any more.
const SIGNED_OUT: u16 = 4401;
const NOT_ALLOWED: u16 = 4403;

pub(super) const KEY: &str = "7c1f0e5b9d3a48266fb2c4d801e97a5310f8be6d24c79a03e5d1b84f6a90c2e7";

/// A server that asks again, as `docs/authentik.md` sets it up.
pub(super) async fn stage(people: &[&str]) -> Result<(Stage, Provider)> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?;
    let provider = Provider::start(&settings, people).await?;
    let settings = provider
        .known_to(settings)
        .set("ZETTEL_SECRET_KEY", KEY)
        .set("ZETTEL_OIDC_SCOPES", "openid profile email offline_access")
        .set("ZETTEL_OIDC_NEW_ACCOUNTS", "anyone")
        .set("ZETTEL_OIDC_WORKSPACES", "cooks=a:member:follow")
        .set("ZETTEL_OIDC_GROUPS", "bakers=a:Friends");
    Ok((Stage::with(db, &settings).await?, provider))
}

pub(super) async fn signs_in(stage: &Stage, provider: &Provider, name: &str) -> Result<Member> {
    let (browser, landed) = sign_in(provider, stage.server.url(), name).await?;
    assert_eq!(landed, "/w/a");
    Ok(browser.member_of(stage.world.a.id))
}

/// Six minutes pass for whoever is asked about.
pub(super) async fn six_minutes_later(db: &TestDb) -> Result<()> {
    let sql = "UPDATE sso_refresh_tokens
                  SET signed_in_at = signed_in_at - interval '6 minutes', began_at = began_at - interval '6 minutes',
                      given_at = given_at - interval '6 minutes', accepted_at = accepted_at - interval '6 minutes',
                      asked_at = asked_at - interval '6 minutes', refused_at = refused_at - interval '6 minutes',
                          last_refused_at = last_refused_at - interval '6 minutes',
                          logged_out_at = logged_out_at - interval '6 minutes',
                          doubted_at = doubted_at - interval '6 minutes', called_at = called_at - interval '6 minutes',
                      next_at = next_at - interval '6 minutes'";
    db.run(sql, &[]).await?;
    Ok(())
}

/// Until the provider has taken everybody's token again. Whoever it refuses keeps this waiting.
pub(super) async fn everybody_was_asked_about(db: &TestDb) -> Result<()> {
    let left = "SELECT subject FROM sso_refresh_tokens
                 WHERE coalesce(accepted_at, given_at) < now() - interval '5 minutes'";
    until("everybody was asked about", async || {
        Ok(db.texts(left, &[]).await?.is_empty())
    })
    .await
}

/// She has two pages open, the desktop app and a program at work. Out of one group, she loses one page; deactivated, she loses
/// everything, with nobody at the server doing anything. Sam is in the same groups, and notices nothing.
#[tokio::test]
async fn whoever_leaves_or_is_deactivated_loses_what_they_have_open() -> Result<()> {
    let (stage, mut provider) = stage(&["cleo:cooks,bakers", "sam:cooks,bakers"]).await?;
    let owner = stage.member(&stage.world.a.owner)?;
    let bread = owner.write_page(stage.pages.empty.top(), "Bread").await?;
    let bakers = Grantee::Group {
        group_id: stage.world.a.group,
    };
    owner.share(bread, bakers, AccessLevel::Edit).await?;
    // He came long before her, so he can show that a refusal of hers is about her.
    let sam = signs_in(&stage, &provider, "sam").await?;
    let long_ago = "UPDATE sso_refresh_tokens SET signed_in_at = signed_in_at - interval '1 hour'";
    stage.db.run(long_ago, &[]).await?;
    let cleo = signs_in(&stage, &provider, "cleo").await?;
    let mut events = cleo.listen().await?;
    let mut for_bakers = cleo.open_page(bread, 1).await?;
    let mut for_everyone = cleo.open_page(stage.pages.root, 2).await?;
    let mut of_sam = sam.open_page(bread, 3).await?;
    for_bakers.write("Rye").await?;
    for_bakers.saved().await?;

    provider.change("cleo:cooks").await?;
    six_minutes_later(&stage.db).await?;
    assert_eq!(for_bakers.end().await?, Gone::Closed(NOT_ALLOWED));
    let gone = refused(cleo.call("get_page", &[&bread]).done().await)?;
    assert_eq!(gone, ApiErrorCode::NotFound);
    for_everyone.write("Still here").await?;
    for_everyone.saved().await?;

    let she = Actor {
        id: me(cleo.person()).await?.context("signed in")?.user_id,
        ..stage.world.a.member.clone()
    };
    let secret = stage.world.a.api_token(&stage.db, &she, TokenScope::Read);
    let program = Person::program(stage.server.url(), &secret.await?)?;
    let program = program.member_of(stage.world.a.id);
    let mut listening = program.listen().await?;
    let app = signs_in_to_the_app(stage.server.url(), (&provider, "cleo"), cleo.person()).await?;
    let app = app.member_of(stage.world.a.id);
    let mut in_app = app.listen().await?;
    provider.have_done("deactivate cleo").await?;
    six_minutes_later(&stage.db).await?;
    // It may be for a moment only, so she is asked about once more.
    until("the provider refuses to say more about her", async || {
        let refused = "SELECT subject FROM sso_refresh_tokens WHERE refused_at IS NOT NULL";
        Ok(!stage.db.texts(refused, &[]).await?.is_empty())
    })
    .await?;
    six_minutes_later(&stage.db).await?;
    assert_eq!(for_everyone.end().await?, Gone::Closed(SIGNED_OUT));
    for of_hers in [&mut events, &mut in_app, &mut listening] {
        hears_at_last(of_hers, |heard| *heard == Heard::Closed(SIGNED_OUT)).await?;
    }
    for who in [&cleo, &app, &program] {
        assert_eq!(refused(who.tree().await)?, ApiErrorCode::Unauthenticated);
    }
    of_sam.write("Wheat").await?;
    of_sam.saved().await?;
    assert!(sam.titles().await?.contains(&"Bread".to_owned()));
    drop((events, in_app, for_bakers, for_everyone, listening, of_sam));
    stage.end().await
}

/// The server dies at the worst moment: the provider has used her token up and given another one, which nobody has.
/// The next server asks at once with the old one, which such a provider still takes for a while. Where it does not, nobody
/// can ask about her any more, and that is all: she stays.
#[tokio::test]
async fn a_server_that_dies_while_it_asks_signs_nobody_out() -> Result<()> {
    for has_grace in [true, false] {
        let (mut stage, mut provider) = stage(&["cleo:cooks", "sam:cooks"]).await?;
        if !has_grace {
            provider.have_done("no-grace").await?;
        }
        let cleo = signs_in(&stage, &provider, "cleo").await?;
        let sam = signs_in(&stage, &provider, "sam").await?;
        let before = provider.asked().await?;
        provider.have_done("lose-answers").await?;
        six_minutes_later(&stage.db).await?;
        until("the provider has both tokens", async || {
            Ok(provider.asked().await? == before + 2)
        })
        .await?;
        stage.server.kill().await?;
        provider.have_done("behave").await?;
        let settings = stage.server.settings().clone();
        stage.server = settings.start().await?;

        // The new server waits until it is certain that the other one is gone.
        six_minutes_later(&stage.db).await?;
        until("nobody is being asked about", async || {
            let asking = "SELECT subject FROM sso_refresh_tokens
                           WHERE asked_at IS NOT NULL OR doubted_at IS NOT NULL OR given_at < now() - interval '5 minutes'";
            Ok(stage.db.texts(asking, &[]).await?.is_empty())
        })
        .await?;
        let left = "SELECT subject FROM sso_refresh_tokens";
        let left = stage.db.texts(left, &[]).await?.len();
        assert_eq!(left, if has_grace { 2 } else { 0 });
        for who in [&cleo, &sam] {
            assert!(me(who.person()).await?.is_some(), "{has_grace}");
            who.tree().await?;
        }
        if has_grace {
            six_minutes_later(&stage.db).await?;
            everybody_was_asked_about(&stage.db).await?;
        }
        stage.end().await?;
    }
    Ok(())
}
