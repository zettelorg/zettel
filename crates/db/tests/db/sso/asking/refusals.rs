//! When a refusal is about the person, and when it is not.

use std::time::{Duration, SystemTime};

use anyhow::Result;
use zettel_db::sso::{Admit, Refused};

use super::{Says, Watched, came, known, passes, token};
use crate::sso::support::{Claims, user};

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
        [came("Cleo", Refused::Suspended)]
    );
    people.assert_enabled(&["Ben", "Dan"]).await?;
    // She is asked about now and then: the provider may know her again.
    people.passes("6 minutes").await?;
    assert_eq!(people.round(without("Cleo")).await?.len(), 2);
    people.passes("40 minutes").await?;
    let heard = people.round(without("Cleo")).await?;
    assert!(heard.contains(&came("Cleo", Refused::Open)), "{heard:?}");
    people.assert_enabled(&["Ben", "Dan"]).await?;
    people.close().await
}

/// Somebody changed a setting of the provider, and it refuses every token. Nobody is to blame, however long that
/// lasts: here two days. When it is well again everything goes on as before, without anybody signing in.
#[tokio::test]
async fn a_provider_that_refuses_everybody_removes_nobody() -> Result<()> {
    let everybody = ["Ben", "Cleo", "Dan"];
    let people = Watched::new(&everybody).await?;
    // It was well until now.
    for _ in 0..2 {
        people.passes("46 minutes").await?;
        assert_eq!(people.round(|_| Says::Known).await?.len(), 3);
    }
    let mut refusals = 0;
    for _ in 0..64 {
        people.passes("45 minutes").await?;
        let heard = people.two_rounds(|_| Says::Refused).await?;
        assert!(heard.iter().all(|(_, what)| what == "Open"), "{heard:?}");
        refusals += heard.len();
        people.assert_enabled(&everybody).await?;
    }
    assert!(refusals > 90, "they were hardly asked about: {refusals}");
    assert_eq!(people.with_token().await?, everybody);

    people.passes("1 day").await?;
    let heard = people.round(|_| Says::Known).await?;
    assert_eq!(heard.len(), 3, "{heard:?}");
    people.assert_enabled(&everybody).await?;
    people.close().await
}

/// While it does, others go: one after another their accounts are deleted, or they disconnect. Whoever is left is not
/// to blame for that.
#[tokio::test]
async fn whoever_is_left_over_is_not_the_one_who_is_gone() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo", "Dan"]).await?;
    people.passes("6 minutes").await?;
    assert_eq!(people.round(|_| Says::Known).await?.len(), 3);
    for gone in [
        "DELETE FROM users WHERE display_name = 'Dan'",
        "DELETE FROM identities i USING users u WHERE u.id = i.user_id AND u.display_name = 'Cleo'",
    ] {
        people.passes("6 minutes").await?;
        people.two_rounds(|_| Says::Refused).await?;
        assert_eq!(people.server.test.run(gone, &[]).await?, 1);
    }
    for _ in 0..40 {
        people.passes("46 minutes").await?;
        people.two_rounds(|_| Says::Refused).await?;
    }
    assert!(people.enabled().await?.contains("Ben"));
    people.close().await
}

/// It was set up anew, or its database was lost, and knows none of the old tokens. Whoever signs in has a new one,
/// which shows that it is well, and nothing about those who have not signed in yet.
#[tokio::test]
async fn a_provider_that_begins_anew_removes_nobody() -> Result<()> {
    for everybody in [&["Ben", "Cleo"][..], &["Ben", "Cleo", "Dan"]] {
        let people = Watched::new(everybody).await?;
        people.passes("6 minutes").await?;
        people.round(|_| Says::Known).await?;
        people.passes("6 minutes").await?;
        people.two_rounds(|_| Says::Refused).await?;

        let mut claims = Claims::of("Ben")?;
        claims.refresh = Some(token(3));
        user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
        for _ in 0..40 {
            people.passes("46 minutes").await?;
            let says = |name: &str| {
                if name == "Ben" {
                    Says::Known
                } else {
                    Says::Refused
                }
            };
            people.two_rounds(says).await?;
            people.assert_enabled(everybody).await?;
        }
        people.close().await?;
    }
    Ok(())
}

/// One of its servers is wrong, and refuses whoever comes there. Nobody can tell that from people who are gone. So the
/// mistake undoes itself: when it is well, all are back, and none of them has done anything for it.
#[tokio::test]
async fn whoever_was_let_go_by_mistake_is_back_by_themselves() -> Result<()> {
    let everybody = ["Ben", "Cleo", "Dan", "Eve"];
    let people = Watched::new(&everybody).await?;
    let says = |name: &str| {
        if name == "Ben" {
            Says::Known
        } else {
            Says::Refused
        }
    };
    for _ in 0..4 {
        people.passes("46 minutes").await?;
        people.two_rounds(says).await?;
    }
    people.assert_enabled(&["Ben"]).await?;
    people.passes("46 minutes").await?;
    people.round(|_| Says::Known).await?;
    people.assert_enabled(&everybody).await?;
    assert_eq!(people.suspended().await?.len(), 0);
    people.close().await
}

/// Those who were refused with her sign in again, which says that it was not about them. It says nothing about her.
#[tokio::test]
async fn whoever_signs_in_again_shows_nothing_about_the_others() -> Result<()> {
    let everybody = ["Ben", "Cleo", "Dan"];
    let people = Watched::new(&everybody).await?;
    people.passes("6 minutes").await?;
    assert_eq!(people.round(|_| Says::Known).await?.len(), 3);
    people.passes("6 minutes").await?;
    people.two_rounds(|_| Says::Refused).await?;
    for (name, n, still_refused) in [("Ben", 1, vec!["Cleo", "Dan"]), ("Dan", 2, vec!["Cleo"])] {
        let mut claims = Claims::of(name)?;
        claims.refresh = Some(token(n));
        user(people.server.sign_in(&claims, Admit::Known, n).await?)?;
        for _ in 0..5 {
            people.passes("46 minutes").await?;
            let says = |name: &str| {
                if still_refused.contains(&name) {
                    Says::Refused
                } else {
                    Says::Known
                }
            };
            people.two_rounds(says).await?;
        }
        people.assert_enabled(&everybody).await?;
    }
    people.close().await
}

/// Ben was known a moment after she was refused. Then the server was off, and since then the provider refuses
/// everybody. What it said about Ben this morning says nothing now.
#[tokio::test]
async fn what_was_heard_long_ago_shows_nothing() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    assert_eq!(people.round(|_| Says::Known).await?.len(), 2);
    passes(
        &people.server.test,
        "6 minutes",
        &people.actor("Cleo")?.subject(),
    )
    .await?;
    let heard = people.round(without("Cleo")).await?;
    assert_eq!(heard, [came("Cleo", Refused::Open), known("Ben")]);
    people.passes("5 hours").await?;
    for _ in 0..5 {
        people.two_rounds(|_| Says::Refused).await?;
        people.passes("46 minutes").await?;
    }
    people.assert_enabled(&["Ben", "Cleo"]).await?;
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
    // Ben had signed in before that, and he was asked about in time.
    let long_ago = "UPDATE sso_refresh_tokens SET signed_in_at = now() - interval '5 days'
                     WHERE subject = $1";
    let ben = people.actor("Ben")?.subject();
    people.server.test.run(long_ago, &[&ben]).await?;
    people.passes("6 minutes").await?;
    let heard = people.round(without("Cleo")).await?;
    assert_eq!(heard, [came("Cleo", Refused::Open), known("Ben")]);
    for _ in 0..40 {
        people.passes("46 minutes").await?;
        people.two_rounds(without("Cleo")).await?;
    }
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}

/// The same, with a provider that still takes tokens of that age. If Ben's was as old, hers is not refused for that. If
/// his was a minute younger, hers may have been too old by that minute.
#[tokio::test]
async fn a_token_as_old_that_is_taken_shows_that_age_is_no_reason() -> Result<()> {
    for (older, is_let_go) in [("Ben", true), ("Cleo", false)] {
        let people = Watched::new(&["Ben", "Cleo"]).await?;
        people.passes("3 days").await?;
        let subject = people.actor(older)?.subject();
        passes(&people.server.test, "1 minute", &subject).await?;
        for _ in 0..3 {
            people.two_rounds(without("Cleo")).await?;
            people.passes("46 minutes").await?;
        }
        let is_out = people.suspended().await?.contains("Cleo");
        assert_eq!(is_out, is_let_go, "{older} had the older one");
        people.close().await?;
    }
    Ok(())
}

/// It refused everybody for days, and took nobody's token for so long that hers is too old now. Ben came in time.
#[tokio::test]
async fn a_token_that_got_too_old_while_everybody_was_refused_says_nothing() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    people.two_rounds(|_| Says::Refused).await?;
    people.passes("3 days").await?;
    let subject = people.actor("Cleo")?.subject();
    let later = "UPDATE sso_refresh_tokens SET next_at = now() + interval '5 hours'
                  WHERE subject = $1";
    people.server.test.run(later, &[&subject]).await?;
    assert_eq!(people.round(|_| Says::Known).await?, [known("Ben")]);
    people.passes("5 hours").await?;
    for _ in 0..5 {
        people.two_rounds(without("Cleo")).await?;
        people.passes("46 minutes").await?;
    }
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}

/// Some providers end all that came of a sign-in after a fixed time, however often its token was renewed. Cleo signed in
/// before the others, so it is her turn first.
#[tokio::test]
async fn whoever_signed_in_first_may_only_have_to_do_so_again() -> Result<()> {
    let people = Watched::new(&["Cleo", "Ben", "Dan"]).await?;
    for _ in 0..3 {
        people.passes("46 minutes").await?;
        people.two_rounds(|_| Says::Known).await?;
    }
    for _ in 0..5 {
        people.passes("46 minutes").await?;
        people.two_rounds(without("Cleo")).await?;
    }
    people.assert_enabled(&["Ben", "Cleo", "Dan"]).await?;
    people.close().await
}

/// Such a provider may count from the login there. Cleo came here again within the same session, after Ben had signed in,
/// so what she has is older than what he has.
#[tokio::test]
async fn a_second_sign_in_does_not_make_what_the_provider_gave_younger() -> Result<()> {
    for (logged_in, is_let_go) in [("before him", false), ("after him", true)] {
        let people = Watched::new(&["Cleo", "Ben"]).await?;
        people.passes("1 hour").await?;
        let mut claims = Claims::of("Cleo")?;
        let ago = Duration::from_secs(if is_let_go { 5 } else { 5 * 60 * 60 });
        claims.logged_in_at = Some(SystemTime::now() - ago);
        claims.refresh = Some(token(1));
        user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
        people.passes("6 minutes").await?;
        people.two_rounds(without("Cleo")).await?;
        let is_out = people.suspended().await?.contains("Cleo");
        assert_eq!(is_out, is_let_go, "she logged in {logged_in}");
        people.close().await?;
    }
    Ok(())
}

/// With nobody else to ask about, nobody can tell a person who is gone from a provider that refuses everybody.
#[tokio::test]
async fn whoever_is_the_only_one_is_never_let_go() -> Result<()> {
    let people = Watched::new(&["Cleo"]).await?;
    people.passes("6 minutes").await?;
    assert_eq!(people.round(|_| Says::Known).await?, [known("Cleo")]);
    for _ in 0..40 {
        people.passes("46 minutes").await?;
        people.two_rounds(without("Cleo")).await?;
    }
    people.assert_enabled(&["Cleo"]).await?;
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
