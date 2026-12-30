//! Whose turn it is, and when.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::TokenScope;
use zettel_db::Db;
use zettel_db::sso::{ProviderLogout, Refused};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{ISSUER, World};

use super::{Says, Watched, came, give_token, known, passes};
use crate::support::handle;

fn everybody_is_known(_: &str) -> Says {
    Says::Known
}

/// Who has a way in is asked about every five minutes, and everybody else before a token gets old.
#[tokio::test]
async fn whoever_has_a_way_in_is_asked_about_more_often() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    let test = &people.server.test;
    let cleo = people.actor("Cleo")?.id.0.to_string();
    let away =
        "UPDATE sessions SET last_seen_at = now() - interval '31 days' WHERE user_id = $1::uuid";
    test.run(away, &[&cleo]).await?;

    assert_eq!(people.next().await?, None, "they have just signed in");
    people.passes("4 minutes 50 seconds").await?;
    assert_eq!(people.next().await?, None);
    people.passes("10 seconds").await?;
    assert_eq!(people.round(everybody_is_known).await?, [known("Ben")]);
    people.passes("5 minutes").await?;
    assert_eq!(people.round(everybody_is_known).await?, [known("Ben")]);
    people.passes("35 minutes").await?;
    // Whoever has waited longest comes first.
    assert_eq!(
        people.round(everybody_is_known).await?,
        [known("Ben"), known("Cleo")]
    );

    // She is back, and nobody has to wait for the 45 minutes.
    people.passes("6 minutes").await?;
    let back = "UPDATE sessions SET last_seen_at = now() WHERE user_id = $1::uuid";
    test.run(back, &[&cleo]).await?;
    assert_eq!(people.round(everybody_is_known).await?.len(), 2);
    people.close().await
}

/// An API token goes on without any session, so it counts as one.
#[tokio::test]
async fn a_living_api_token_is_a_way_in() -> Result<()> {
    let test = TestDb::new().await?;
    let world = World::create(&test).await?;
    let db = handle(&test);
    let member = &world.a.member;
    member.connect(test.pool(), ISSUER, None).await?;
    give_token(&test, member).await?;
    world.a.api_token(&test, member, TokenScope::Write).await?;
    test.run("DELETE FROM sessions", &[]).await?;
    passes(&test, "6 minutes", "").await?;
    let asking = db.ask_about(ISSUER).await?.context("nobody")?;
    assert_eq!(asking.user_id(), member.id);
    db.was_not_asked(&asking).await?;
    test.run("UPDATE api_tokens SET expires_at = now()", &[])
        .await?;
    test.run("UPDATE sso_refresh_tokens SET next_at = NULL", &[])
        .await?;
    assert_eq!(db.ask_about(ISSUER).await?, None);
    test.close().await
}

#[tokio::test]
async fn nobody_is_asked_about_who_is_disabled_or_belongs_to_another_provider() -> Result<()> {
    let people = Watched::new(&["Ben"]).await?;
    people.passes("6 minutes").await?;
    assert_eq!(
        people.db().ask_about("https://other.example.org/").await?,
        None
    );
    let disable = "UPDATE users SET disabled_at = now() WHERE display_name = 'Ben'";
    people.server.test.run(disable, &[]).await?;
    assert_eq!(people.next().await?, None);
    people.close().await
}

/// Many ask at the same moment, as while one server takes over from another.
#[tokio::test]
async fn two_servers_never_ask_with_the_same_token() -> Result<()> {
    let names = ["Ben", "Cleo", "Dan", "Eve", "Finn", "Gus"];
    let people = Watched::new(&names).await?;
    people.passes("6 minutes").await?;
    let mut servers = JoinSet::new();
    for _ in 0..12 {
        let db: Db = handle(&people.server.test);
        servers.spawn(async move { db.ask_about(ISSUER).await });
    }
    let mut asked = Vec::new();
    while let Some(one) = servers.join_next().await {
        asked.extend(one??.map(|asking| asking.user_id().0));
    }
    // One that comes too close to another gets nobody, and looks again.
    while let Some(asking) = people.next().await? {
        asked.push(asking.user_id().0);
    }
    asked.sort();
    let count = asked.len();
    asked.dedup();
    assert_eq!((asked.len(), count), (names.len(), names.len()));
    people.close().await
}

/// The server is gone in the middle. The next one asks once more, in time for a provider that takes a used token for
/// half a minute. If that one is refused, it may have been used, and says nothing about her.
#[tokio::test]
async fn whoever_a_server_was_asking_about_when_it_died_is_asked_about_again() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    let dead = people.next().await?.context("nobody")?;
    let other = people.next().await?.context("only one")?;
    people.known(&other).await?;
    assert_eq!(people.next().await?, None, "the first is still asking");
    people.passes("20 seconds").await?;
    assert_eq!(people.next().await?, None);
    people.passes("6 seconds").await?;
    let again = people.next().await?.context("given up")?;
    assert_eq!(again.user_id(), dead.user_id());
    assert_eq!(people.db().was_refused(&again).await?, Refused::GivenUp);
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    assert_eq!(people.with_token().await?.len(), 1);
    people.close().await
}

/// Somebody whose question fails each time does not keep the others from being asked about.
#[tokio::test]
async fn trouble_with_one_leaves_the_others_their_turn() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    passes(
        &people.server.test,
        "20 minutes",
        &people.actor("Ben")?.subject(),
    )
    .await?;
    people.passes("6 minutes").await?;
    let ben = people.next_is("Ben").await?;
    people.db().was_not_asked(&ben).await?;
    let cleo = people.next_is("Cleo").await?;
    people.db().got_no_answer(&cleo).await?;
    assert_eq!(people.next().await?, None);

    // The one that may have been used is asked again first, while the provider may still take it.
    people.passes("6 seconds").await?;
    let cleo = people.next_is("Cleo").await?;
    people.known(&cleo).await?;
    people.passes("1 minute").await?;
    let ben = people.next_is("Ben").await?;
    people.db().was_answered_badly(&ben, None).await?;
    people.passes("3 minutes 50 seconds").await?;
    assert_eq!(people.next().await?, None);
    people.passes("70 seconds").await?;
    assert_eq!(people.round(everybody_is_known).await?.len(), 2);
    people.close().await
}

/// The connection to the database broke after that was stored, and the server says it once more. She is asked about
/// again as soon as after the first time: later, the provider would not take the token any more.
#[tokio::test]
async fn an_answer_that_did_not_come_is_written_down_once() -> Result<()> {
    let people = Watched::new(&["Cleo"]).await?;
    people.passes("6 minutes").await?;
    let cleo = people.next_is("Cleo").await?;
    people.db().got_no_answer(&cleo).await?;
    people.db().got_no_answer(&cleo).await?;
    people.passes("6 seconds").await?;
    people.next_is("Cleo").await?;
    people.close().await
}

/// The provider tells about an ended session also when it deactivates somebody.
#[tokio::test]
async fn whoever_is_signed_out_there_is_asked_about_soon() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo", "Dan"]).await?;
    let subject = people.actor("Cleo")?.subject();
    let sid = "UPDATE sso_sessions SET sid = subject";
    people.server.test.run(sid, &[]).await?;
    let now = std::time::SystemTime::now();
    let named = ProviderLogout::Session(&subject);
    assert_eq!(
        people
            .db()
            .end_provider_sessions(ISSUER, named, now)
            .await?,
        1
    );
    // By name alone, and with no session here.
    let dan = people.actor("Dan")?;
    people.server.test.run("DELETE FROM sessions", &[]).await?;
    let subject = dan.subject();
    let named = ProviderLogout::AllOf(&subject);
    assert_eq!(
        people
            .db()
            .end_provider_sessions(ISSUER, named, now)
            .await?,
        0
    );

    assert_eq!(
        people.next().await?,
        None,
        "the provider may not be done yet"
    );
    people.passes("6 seconds").await?;
    let mut asked = people
        .two_rounds(|name| {
            if name == "Dan" {
                Says::Refused
            } else {
                Says::Known
            }
        })
        .await?;
    // Dan is refused, and Ben is asked about for that.
    asked.retain(|(name, _)| *name != "Ben");
    asked.sort();
    assert_eq!(
        asked,
        [
            known("Cleo"),
            came("Dan", Refused::Open),
            came("Dan", Refused::Suspended),
        ]
    );
    people.close().await
}
