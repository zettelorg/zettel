//! Something happens while a question is under way. Its answer is about the time before, and takes nothing away that is
//! newer.

use std::time::Duration;

use anyhow::{Context as _, Result};
use zettel_api::{PasswordSignIn, UserChange};
use zettel_db::sso::{Admit, Asking, Refused};

use super::{Says, Watched, came, known, token};
use crate::sso::support::{Claims, user};

const REFUSED: fn(&str) -> Says = |_| Says::Refused;
const KNOWN: fn(&str) -> Says = |_| Says::Known;

/// A question about `name`, which stays under way. Whoever else has a turn before them is known.
async fn under_way(people: &Watched, name: &str) -> Result<Asking> {
    loop {
        let asking = people.next().await?.context("it is nobody's turn")?;
        if people.name_of(&asking)? == name {
            return Ok(asking);
        }
        people.known(&asking).await?;
    }
}

/// The provider knew Ben, and then began to refuse everybody. What it said about him is stored after Cleo was refused.
#[tokio::test]
async fn whoever_was_known_before_a_refusal_shows_nothing_about_it() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    let (ben, cleo) = (people.next_is("Ben").await?, people.next_is("Cleo").await?);
    assert_eq!(people.db().was_refused(&cleo).await?, Refused::Open);
    people.known(&ben).await?;
    // He is asked about once more for that, and refused as well.
    let heard = people.round(REFUSED).await?;
    assert_eq!(heard, [came("Ben", Refused::Open)]);
    for _ in 0..3 {
        people.passes("1 minute").await?;
        people.round(REFUSED).await?;
    }
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}

/// She is the only one. The provider knew her, then she was deactivated there, and it said that her session was over
/// before the older answer was stored. If she had only signed out, she is known at the next question.
#[tokio::test]
async fn a_logout_outlives_the_answer_from_before_it() -> Result<()> {
    for is_gone in [true, false] {
        let people = Watched::new(&["Cleo"]).await?;
        people.passes("6 minutes").await?;
        let before = people.next_is("Cleo").await?;
        people.is_logged_out("Cleo", Duration::ZERO).await?;
        people.known(&before).await?;
        assert_eq!(people.next().await?, None, "in a moment");
        people.passes("6 seconds").await?;
        if is_gone {
            let heard = people.two_rounds(REFUSED).await?;
            let expected = [
                came("Cleo", Refused::Open),
                came("Cleo", Refused::Suspended),
            ];
            assert_eq!(heard, expected);
        } else {
            assert_eq!(people.round(KNOWN).await?, [known("Cleo")]);
            people.passes("5 minutes").await?;
            people.two_rounds(REFUSED).await?;
            people.assert_enabled(&["Cleo"]).await?;
        }
        people.close().await?;
    }
    Ok(())
}

/// She signs in without a token, or an admin enables her account. The answer from before brings the only token that is
/// good, and says nothing else that counts. She is asked about at once, and with that all is as ever.
#[tokio::test]
async fn a_newer_word_about_somebody_keeps_the_token_of_an_older_answer() -> Result<()> {
    for by_an_admin in [false, true] {
        let people = Watched::new(&["Ben", "Cleo"]).await?;
        people.passes("6 minutes").await?;
        if by_an_admin {
            people
                .two_rounds(|name| {
                    if name == "Cleo" {
                        Says::Refused
                    } else {
                        Says::Known
                    }
                })
                .await?;
            people.passes("46 minutes").await?;
        }
        let before = under_way(&people, "Cleo").await?;
        if by_an_admin {
            let root = people.server.principal(&people.server.root).await?;
            let root = root.instance_admin().context("an admin")?;
            let policy = PasswordSignIn::Everyone;
            people
                .db()
                .change_user(&root, before.user_id(), UserChange::Enable, policy)
                .await?;
        } else {
            let claims = Claims::of("Cleo")?;
            user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
        }
        people.known(&before).await?;
        assert_eq!(people.with_token().await?, ["Ben", "Cleo"]);
        let again = people.next_is("Cleo").await?;
        assert_eq!(again.token(), &token(9), "the new one");
        people.known(&again).await?;
        assert_eq!(people.next().await?, None);
        people.close().await?;
    }
    Ok(())
}

/// The other way round: the refusal is from before, and says nothing.
#[tokio::test]
async fn a_newer_word_about_somebody_outweighs_an_older_refusal() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    let before = under_way(&people, "Cleo").await?;
    let claims = Claims::of("Cleo")?;
    user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
    assert_eq!(people.db().was_refused(&before).await?, Refused::TooLate);
    let refused = "SELECT subject FROM sso_refresh_tokens WHERE refused_at IS NOT NULL";
    assert!(people.server.test.texts(refused, &[]).await?.is_empty());
    people.close().await
}

/// The provider's list suspends her while it is asked about her. That question is answered all the same: she is asked about
/// again as anybody who is suspended, and comes back when the provider knows her.
#[tokio::test]
async fn a_refusal_counts_as_an_answer_for_whoever_was_suspended_meanwhile() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    let hers = |name: &str| {
        if name == "Cleo" {
            Says::Refused
        } else {
            Says::Known
        }
    };
    people.round(hers).await?;
    people.passes("1 minute").await?;
    // It is known to be about her by now.
    let asking = under_way(&people, "Cleo").await?;
    let suspended = "UPDATE users SET disabled_at = now(), disabled_by_provider = TRUE WHERE display_name = 'Cleo'";
    people.server.test.run(suspended, &[]).await?;
    assert_eq!(people.db().was_refused(&asking).await?, Refused::TooLate);
    let open = "SELECT subject FROM sso_refresh_tokens WHERE asked_at IS NOT NULL";
    assert!(people.server.test.texts(open, &[]).await?.is_empty());
    people.passes("46 minutes").await?;
    people.round(hers).await?;
    assert_eq!(people.with_token().await?, ["Ben", "Cleo"]);
    people.passes("46 minutes").await?;
    people.round(KNOWN).await?;
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}
