//! When a refusal is about the person, and when it is not.

use anyhow::{Context as _, Result};
use zettel_db::sso::Refused;

use super::{Says, Watched, came, known, passes};

fn without(gone: &'static str) -> impl Fn(&str) -> Says {
    move |name| {
        if name == gone {
            Says::Refused
        } else {
            Says::Known
        }
    }
}

/// Cleo was deactivated. One refusal is not enough: somebody else is asked about, and a minute later she once more.
#[tokio::test]
async fn whoever_is_gone_is_refused_twice_while_others_are_known() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo", "Dan"]).await?;
    let cleo = people.actor("Cleo")?.subject();
    passes(&people.server.test, "6 minutes", &cleo).await?;
    assert_eq!(
        people.round(without("Cleo")).await?,
        [came("Cleo", Refused::Open), known("Ben")]
    );
    people.passes("50 seconds").await?;
    assert_eq!(people.round(without("Cleo")).await?, []);
    people.assert_enabled(&["Ben", "Cleo", "Dan"]).await?;
    people.passes("10 seconds").await?;
    assert_eq!(
        people.round(without("Cleo")).await?,
        [came("Cleo", Refused::Disabled)]
    );
    people.assert_enabled(&["Ben", "Dan"]).await?;
    assert_eq!(people.with_token().await?, ["Ben", "Dan"]);
    people.passes("6 minutes").await?;
    assert_eq!(people.round(without("Cleo")).await?.len(), 2);
    people.close().await
}

/// Somebody changed a setting of the provider, and it refuses every token. Nobody is to blame, however long that
/// lasts, and when it is well again everything goes on as before.
#[tokio::test]
async fn a_provider_that_refuses_everybody_removes_nobody() -> Result<()> {
    let everybody = ["Ben", "Cleo", "Dan"];
    let people = Watched::new(&everybody).await?;
    // It was well until now.
    for _ in 0..2 {
        people.passes("46 minutes").await?;
        assert_eq!(people.round(|_| Says::Known).await?.len(), 3);
    }
    for _ in 0..12 {
        people.passes("46 minutes").await?;
        let heard = people.round(|_| Says::Refused).await?;
        assert_eq!(heard.len(), 3, "{heard:?}");
        assert!(heard.iter().all(|(_, what)| what == "Open"), "{heard:?}");
    }
    people.assert_enabled(&everybody).await?;

    // One is accepted, so all are asked about again.
    people.passes("46 minutes").await?;
    let first = people.next().await?.context("nobody")?;
    people.known(&first).await?;
    people.passes("1 minute").await?;
    let heard = people.round(|_| Says::Known).await?;
    assert_eq!(heard.len(), 2, "{heard:?}");
    people.assert_enabled(&everybody).await?;
    assert_eq!(people.with_token().await?, everybody);
    people.close().await
}

/// The server was off for three days, and this provider takes no token that is older than two. Whoever signs in since
/// has a new one, which says nothing about the old ones.
#[tokio::test]
async fn a_token_that_may_be_too_old_says_nothing() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    passes(
        &people.server.test,
        "3 days",
        &people.actor("Cleo")?.subject(),
    )
    .await?;
    people.passes("6 minutes").await?;
    let heard = people.round(without("Cleo")).await?;
    assert_eq!(heard, [came("Cleo", Refused::Open), known("Ben")]);
    for _ in 0..33 {
        people.passes("46 minutes").await?;
        people.round(without("Cleo")).await?;
    }
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    // Nobody finds out any more, so she is among those whom nobody can ask about.
    assert_eq!(people.with_token().await?, ["Ben"]);
    people.close().await
}

/// The same, with a provider that still takes tokens of that age: Ben's was as old, whether he was asked about before
/// her or after. So hers is not refused for that.
#[tokio::test]
async fn a_token_as_old_that_is_taken_shows_that_age_is_no_reason() -> Result<()> {
    for (first, times) in [("Ben", 2), ("Cleo", 1)] {
        let people = Watched::new(&["Ben", "Cleo"]).await?;
        people.passes("3 days").await?;
        let subject = people.actor(first)?.subject();
        passes(&people.server.test, "1 minute", &subject).await?;
        let mut heard = people.two_rounds(without("Cleo")).await?;
        heard.sort();
        let mut expected = vec![known("Ben"); times];
        expected.extend([came("Cleo", Refused::Disabled), came("Cleo", Refused::Open)]);
        assert_eq!(heard, expected, "{first} came first");
        people.close().await?;
    }
    Ok(())
}

/// With nobody else to ask about, the provider has to have taken a token of hers before.
#[tokio::test]
async fn whoever_is_alone_is_let_go_only_by_a_provider_that_has_answered_before() -> Result<()> {
    let people = Watched::new(&["Cleo"]).await?;
    for _ in 0..3 {
        people.passes("6 minutes").await?;
        people.round(without("Cleo")).await?;
        people.passes("40 minutes").await?;
    }
    people.assert_enabled(&["Cleo"]).await?;
    people.close().await?;

    let people = Watched::new(&["Cleo"]).await?;
    people.passes("6 minutes").await?;
    assert_eq!(people.round(|_| Says::Known).await?, [known("Cleo")]);
    people.passes("6 minutes").await?;
    let gone = without("Cleo");
    assert_eq!(people.round(&gone).await?, [came("Cleo", Refused::Open)]);
    people.passes("50 seconds").await?;
    assert_eq!(people.round(&gone).await?, []);
    people.passes("10 seconds").await?;
    assert_eq!(
        people.round(&gone).await?,
        [came("Cleo", Refused::Disabled)]
    );
    people.close().await
}

/// What a backup has in it may have been used since. A table that was restored is another one to Postgres.
#[tokio::test]
async fn a_token_from_a_backup_says_nothing_before_it_is_taken_once() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    let restored = "UPDATE sso_refresh_tokens SET kept_in = kept_in + 1";
    people.server.test.run(restored, &[]).await?;
    people.passes("6 minutes").await?;
    let mut heard = people.round(without("Cleo")).await?;
    heard.sort();
    assert_eq!(heard, [known("Ben"), came("Cleo", Refused::GivenUp)]);
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    // His next one was stored here.
    people.passes("6 minutes").await?;
    let heard = people.round(without("Ben")).await?;
    assert_eq!(heard, [came("Ben", Refused::Open)]);
    people.close().await
}

/// Two refusals count only if they follow each other: in between, the provider may have used the token up.
#[tokio::test]
async fn trouble_between_two_refusals_begins_anew() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    passes(
        &people.server.test,
        "6 minutes",
        &people.actor("Cleo")?.subject(),
    )
    .await?;
    let cleo = people.next_is("Cleo").await?;
    assert_eq!(people.db().was_refused(&cleo).await?, Refused::Open);
    let ben = people.next_is("Ben").await?;
    people.known(&ben).await?;
    people.passes("1 minute").await?;
    let cleo = people.next_is("Cleo").await?;
    people.db().was_not_asked(&cleo).await?;
    people.passes("1 minute").await?;
    let cleo = people.next_is("Cleo").await?;
    assert_eq!(people.db().was_refused(&cleo).await?, Refused::Open);
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}
