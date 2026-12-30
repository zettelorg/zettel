//! The provider says that a session of somebody is over, and then refuses their token. That needs nobody else.

use std::time::Duration;

use anyhow::Result;
use zettel_db::sso::Refused;

use super::{Says, Watched, came, passes};

const NOW: Duration = Duration::ZERO;
const REFUSED: fn(&str) -> Says = |_| Says::Refused;
const KNOWN: fn(&str) -> Says = |_| Says::Known;

/// The only one there is, so nobody could show anything. The provider's word may also come after the first refusal.
#[tokio::test]
async fn whoever_is_the_only_one_is_let_go_after_a_logout() -> Result<()> {
    for is_refused_first in [false, true] {
        let people = Watched::new(&["Cleo"]).await?;
        people.passes("6 minutes").await?;
        if is_refused_first {
            assert_eq!(people.round(REFUSED).await?, [came("Cleo", Refused::Open)]);
            people.passes("5 seconds").await?;
        }
        people.is_logged_out("Cleo", NOW).await?;
        if !is_refused_first {
            people.passes("6 seconds").await?;
            assert_eq!(people.round(REFUSED).await?, [came("Cleo", Refused::Open)]);
        }
        people.assert_enabled(&["Cleo"]).await?;
        assert_eq!(people.next().await?, None, "it may be for a moment only");
        people.passes("1 minute").await?;
        let heard = people.round(REFUSED).await?;
        assert_eq!(heard, [came("Cleo", Refused::Suspended)]);
        people.close().await?;
    }
    Ok(())
}

/// Whoever only signs out there is still known. What was said is over with that, also if the provider refuses
/// everybody some minutes later.
#[tokio::test]
async fn whoever_signs_out_stays() -> Result<()> {
    let people = Watched::new(&["Cleo"]).await?;
    // With a session that began with a password, she is asked about every few minutes all the same.
    let cleo = people.actor("Cleo")?;
    cleo.elsewhere(people.server.test.pool()).await?;
    people.passes("6 minutes").await?;
    people.is_logged_out("Cleo", NOW).await?;
    people.passes("6 seconds").await?;
    assert_eq!(people.round(KNOWN).await?.len(), 1);
    people.passes("5 minutes").await?;
    for _ in 0..5 {
        people.two_rounds(REFUSED).await?;
        people.passes("46 minutes").await?;
    }
    people.assert_enabled(&["Cleo"]).await?;
    people.close().await
}

/// Each of these says too little: the logout came long before the refusal, or was written before the provider took the
/// token once more, or the provider was refusing everybody already, or nobody knows how old the token may get.
#[tokio::test]
async fn a_logout_that_shows_nothing_lets_nobody_go() -> Result<()> {
    for how in ["long ago", "sent again", "in trouble", "too old"] {
        let people = Watched::new(&["Cleo"]).await?;
        people.passes("6 minutes").await?;
        match how {
            "long ago" => {
                people.is_logged_out("Cleo", NOW).await?;
                people.passes("11 minutes").await?;
            }
            "sent again" => {
                assert_eq!(people.round(KNOWN).await?.len(), 1);
                people
                    .is_logged_out("Cleo", Duration::from_secs(300))
                    .await?;
                people.passes("6 minutes").await?;
            }
            "in trouble" => {
                people.two_rounds(REFUSED).await?;
                people.is_logged_out("Cleo", NOW).await?;
            }
            _ => {
                people.passes("1 hour").await?;
                people.is_logged_out("Cleo", NOW).await?;
                people.passes("6 seconds").await?;
            }
        }
        for _ in 0..5 {
            people.two_rounds(REFUSED).await?;
            people.passes("46 minutes").await?;
        }
        people.assert_enabled(&["Cleo"]).await?;
        people.close().await?;
    }
    Ok(())
}

/// It is about her, and not about him, whose token is refused as well.
#[tokio::test]
async fn a_logout_of_somebody_else_lets_nobody_go() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    people.is_logged_out("Cleo", NOW).await?;
    people.passes("6 seconds").await?;
    for _ in 0..3 {
        people.two_rounds(REFUSED).await?;
        people.passes("46 minutes").await?;
    }
    people.assert_enabled(&["Ben"]).await?;
    people.close().await
}

/// A token that may have been used before is refused for that, whatever the provider said.
#[tokio::test]
async fn a_token_that_may_be_used_up_says_nothing_after_a_logout_either() -> Result<()> {
    let people = Watched::new(&["Cleo"]).await?;
    people.passes("6 minutes").await?;
    people.is_logged_out("Cleo", NOW).await?;
    people.passes("6 seconds").await?;
    let asking = people.next_is("Cleo").await?;
    people.db().got_no_answer(&asking).await?;
    people.passes("6 seconds").await?;
    assert_eq!(
        people.round(REFUSED).await?,
        [came("Cleo", Refused::GivenUp)]
    );
    people.assert_enabled(&["Cleo"]).await?;
    passes(&people.server.test, "1 minute", "").await?;
    assert_eq!(people.next().await?, None);
    people.close().await
}
