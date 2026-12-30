//! There may be another copy of a token: in a database that was made from this one, in one that this one was put back from,
//! or on its way from the provider.

use anyhow::{Context as _, Result};
use zettel_db::sso::{Admit, Refused};

use super::{Says, Watched, came, known, token};
use crate::sso::support::{Claims, user};

fn only_ben(name: &str) -> Says {
    if name == "Ben" {
        Says::Known
    } else {
        Says::Refused
    }
}

/// `sql` makes the database one that was put back. A server is started on it.
async fn put_back(people: &Watched, sql: &'static str) -> Result<()> {
    people.db().watch_over_tokens().await?;
    people.server.test.run(sql, &[]).await?;
    people.db().watch_over_tokens().await?;
    Ok(())
}

/// A backup that somebody looks into, or that takes the place of the real one. With the tokens in it the server would
/// use up what the other one needs, or has used already.
#[tokio::test]
async fn a_database_from_a_dump_asks_about_nobody_before_they_sign_in() -> Result<()> {
    // Two new servers of Postgres that are filled in the same way give the table the same number.
    let another = "UPDATE sso_watch SET cluster = '7000000000000000000'";
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    put_back(&people, another).await?;
    assert_eq!(people.with_token().await?, Vec::<String>::new());
    people.close().await?;

    let people = Watched::new(&["Ben", "Cleo"]).await?;
    put_back(&people, "UPDATE sso_watch SET table_oid = table_oid + 1").await?;
    people.passes("3 days").await?;
    assert_eq!(people.next().await?, None);
    people.assert_enabled(&["Ben", "Cleo"]).await?;

    let mut claims = Claims::of("Cleo")?;
    claims.refresh = Some(token(1));
    user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
    people.db().watch_over_tokens().await?;
    people.passes("6 minutes").await?;
    people.next_is("Cleo").await?;
    people.close().await
}

/// A disk that was put back, a database that went back to a point in time, or one that took over and has not heard the
/// last. Cleo is at work, so her token was used since. Ben is not, and his is good, which shows nothing about hers.
#[tokio::test]
async fn an_older_state_of_the_database_removes_nobody() -> Result<()> {
    for how in [
        "UPDATE sso_watch SET seen_at = now() - interval '3 minutes'",
        "UPDATE sso_watch SET timeline = '00000000'",
    ] {
        let people = Watched::new(&["Ben", "Cleo"]).await?;
        people.passes("6 minutes").await?;
        put_back(&people, how).await?;
        assert_eq!(people.with_token().await?, ["Ben", "Cleo"], "{how}");
        people.two_rounds(only_ben).await?;
        people.assert_enabled(&["Ben", "Cleo"]).await?;
        assert_eq!(people.with_token().await?, ["Ben"], "{how}");
        people.close().await?;
    }
    Ok(())
}

/// Once the provider has taken the token, a refusal says as much as ever.
#[tokio::test]
async fn whoever_was_known_since_can_be_let_go_again() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    put_back(
        &people,
        "UPDATE sso_watch SET seen_at = now() - interval '1 day'",
    )
    .await?;
    let mut heard = people.round(|_| Says::Known).await?;
    heard.sort();
    assert_eq!(heard, [known("Ben"), known("Cleo")]);
    people.passes("6 minutes").await?;
    people.two_rounds(only_ben).await?;
    people.assert_enabled(&["Ben"]).await?;
    people.close().await
}

/// A server that is started anew, or a Postgres that does not say on which timeline it is.
#[tokio::test]
async fn a_short_break_changes_nothing() -> Result<()> {
    for how in [
        "UPDATE sso_watch SET seen_at = now() - interval '110 seconds'",
        "UPDATE sso_watch SET timeline = NULL",
        "UPDATE sso_watch SET cluster = NULL",
    ] {
        let people = Watched::new(&["Ben", "Cleo"]).await?;
        people.passes("6 minutes").await?;
        people.round(only_ben).await?;
        put_back(&people, how).await?;
        people.passes("1 minute").await?;
        let heard = people.round(only_ben).await?;
        assert_eq!(heard, [came("Cleo", Refused::Suspended)], "{how}");
        people.close().await?;
    }
    Ok(())
}

/// Otherwise nobody would notice that it went back to a point in time.
#[tokio::test]
async fn postgres_says_which_timeline_it_is_on() -> Result<()> {
    let people = Watched::new(&[]).await?;
    people.db().watch_over_tokens().await?;
    let sql = "SELECT timeline FROM sso_watch";
    let timeline = people.server.test.texts(sql, &[]).await?;
    let timeline = timeline.into_iter().next().flatten().context("none")?;
    assert_eq!(timeline.len(), 8, "{timeline}");
    people.close().await
}

/// The first answer waited for the database for so long that somebody has asked with the used token once more. What it
/// brought may have ended with that.
#[tokio::test]
async fn an_answer_that_was_overtaken_brings_a_token_in_doubt() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    let first = loop {
        let asking = people.next().await?.context("nobody")?;
        if people.name_of(&asking)? == "Cleo" {
            break asking;
        }
        people.known(&asking).await?;
    };
    people.passes("26 seconds").await?;
    let second = people.next_is("Cleo").await?;
    assert_ne!(first, second);
    // What came of the first question ends nothing that belongs to the second.
    assert_eq!(people.db().was_refused(&first).await?, Refused::TooLate);
    people.db().was_not_asked(&first).await?;
    people.db().give_token_up(&first).await?;
    assert_eq!(people.next().await?, None, "somebody is asking");

    people.known(&first).await?;
    assert_eq!(people.db().was_refused(&second).await?, Refused::TooLate);
    people.passes("6 minutes").await?;
    let heard = people.two_rounds(only_ben).await?;
    assert!(heard.contains(&came("Cleo", Refused::GivenUp)), "{heard:?}");
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}
