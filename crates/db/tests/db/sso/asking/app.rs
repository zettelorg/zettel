//! People who sign in to the desktop app are asked about as everybody else is. The app comes for its session some minutes
//! after the provider has said who they are, and what is known by then is newer.

use std::time::Duration;

use anyhow::Result;
use zettel_api::SsoFailure;
use zettel_db::sso::{Admit, Refused};

use super::{Says, Watched, came, known, token};
use crate::sso::app::{comes, says_yes};
use crate::sso::support::{Claims, by_secret, secret, user, why};

/// Cleo at the browser, with a token of her own, in these groups.
fn cleo(n: u8, groups: &[&str]) -> Result<Claims> {
    let mut claims = Claims::of("Cleo")?;
    claims.refresh = Some(token(n));
    claims.groups = groups.iter().map(|&group| group.to_owned()).collect();
    Ok(claims)
}

/// `UPDATE` about the row that waits for the app: the browser came back so much earlier.
async fn has_waited(people: &Watched, time: &'static str) -> Result<()> {
    let sql = "UPDATE sso_app_sign_ins SET created_at = created_at - $1::text::interval";
    people.server.test.run(sql, &[time]).await?;
    Ok(())
}

async fn one(people: &Watched, sql: &'static str) -> Result<Option<String>> {
    let subject = people.actor("Cleo")?.subject();
    let found = people.server.test.texts(sql, &[&subject]).await?;
    Ok(found.into_iter().next().flatten())
}

const TOKEN: &str = "SELECT encode(sealed, 'hex') FROM sso_refresh_tokens WHERE subject = $1";
const GROUPS: &str = "SELECT provider_groups::text FROM identities WHERE subject = $1";

/// Her browser and the app are two sessions, and one token stands for both: the newest. She is let go, and both end.
#[tokio::test]
async fn whoever_is_let_go_loses_the_session_in_the_app_as_well() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    let (server, db) = (&people.server, people.db());
    user(server.sign_in(&cleo(1, &[])?, Admit::Known, 1).await?)?;
    says_yes(server, &cleo(2, &[])?, Admit::Known).await?;
    user(comes(db, Admit::Known, 2).await?)?;
    assert_eq!(one(&people, TOKEN).await?, Some("02".repeat(40)));
    people.passes("6 minutes").await?;
    let heard = people
        .two_rounds(|name| match name {
            "Ben" => Says::Known,
            _ => Says::Refused,
        })
        .await?;
    assert_eq!(heard.last(), Some(&came("Cleo", Refused::Suspended)));
    for n in [1, 2] {
        assert!(by_secret(db, &secret(n)).await?.is_none(), "{n}");
    }
    people.assert_enabled(&["Ben"]).await?;

    // The provider lets her in again. Nothing is enabled before the app has come: nobody has said yes to it.
    says_yes(server, &cleo(3, &[])?, Admit::Known).await?;
    people.assert_enabled(&["Ben"]).await?;
    user(comes(db, Admit::Known, 3).await?)?;
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}

/// The other way to show that somebody has gone. The app is all that she uses, and nobody else is there.
#[tokio::test]
async fn the_word_of_the_provider_is_enough_for_somebody_in_the_app() -> Result<()> {
    let people = Watched::new(&["Cleo"]).await?;
    says_yes(&people.server, &cleo(1, &[])?, Admit::Known).await?;
    user(comes(people.db(), Admit::Known, 1).await?)?;
    people.passes("6 minutes").await?;
    assert_eq!(people.round(|_| Says::Known).await?, [known("Cleo")]);
    people.is_logged_out("Cleo", Duration::ZERO).await?;
    people.passes("10 seconds").await?;
    let heard = people.two_rounds(|_| Says::Refused).await?;
    assert_eq!(heard.last(), Some(&came("Cleo", Refused::Suspended)));
    assert!(by_secret(people.db(), &secret(1)).await?.is_none());
    people.close().await
}

/// She looks at the question for some minutes. Meanwhile the provider was asked about her, for her session in the
/// browser, and has named other groups.
#[tokio::test]
async fn what_was_heard_while_the_app_was_on_its_way_stays() -> Result<()> {
    let people = Watched::new(&["Cleo"]).await?;
    let (server, db) = (&people.server, people.db());
    says_yes(server, &cleo(1, &["family"])?, Admit::Known).await?;
    has_waited(&people, "5 minutes").await?;
    user(
        server
            .sign_in(&cleo(2, &["others"])?, Admit::Known, 2)
            .await?,
    )?;
    user(comes(db, Admit::Known, 1).await?)?;
    assert_eq!(one(&people, GROUPS).await?, Some("{others}".to_owned()));
    assert_eq!(one(&people, TOKEN).await?, Some("02".repeat(40)));
    assert!(by_secret(db, &secret(1)).await?.is_some());

    // Nothing is newer than this one.
    says_yes(server, &cleo(3, &["family"])?, Admit::Known).await?;
    user(comes(db, Admit::Known, 3).await?)?;
    assert_eq!(one(&people, GROUPS).await?, Some("{family}".to_owned()));
    assert_eq!(one(&people, TOKEN).await?, Some("03".repeat(40)));
    people.close().await
}

/// She was deactivated while she looked at the question, and that is known. A login from before it does not undo it.
#[tokio::test]
async fn a_code_from_before_does_not_bring_back_whoever_was_let_go() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    let (server, db) = (&people.server, people.db());
    says_yes(server, &cleo(1, &[])?, Admit::Known).await?;
    has_waited(&people, "5 minutes").await?;
    let is_let_go = "UPDATE users SET disabled_at = now(), disabled_by_provider = TRUE
                      WHERE display_name = 'Cleo'";
    server.test.run(is_let_go, &[]).await?;
    let refused = why(comes(db, Admit::Known, 1).await?);
    assert_eq!(refused, Some(SsoFailure::AccountDisabled));
    people.assert_enabled(&["Ben"]).await?;
    people.close().await
}
