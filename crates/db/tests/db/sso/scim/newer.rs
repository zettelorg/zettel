//! What the list says and what the provider says when somebody signs in, or when it is asked, can overtake each other.
//! Whatever was said later counts.

use anyhow::{Context as _, Result};
use zettel_api::SsoFailure;
use zettel_db::sso::{Admit, KnownGroups, ScimMembers, SealedRefreshToken};
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, is_active};
use crate::sso::app;
use crate::sso::support::{Claims, by_secret, secret, user, why};

/// Cleo at the provider, in these groups.
fn cleo(groups: &[&str]) -> Result<Claims> {
    let mut claims = Claims::of("Cleo")?;
    claims.refresh = Some(SealedRefreshToken::new(vec![1; 40]));
    claims.groups = groups.iter().map(|&group| group.to_owned()).collect();
    Ok(claims)
}

async fn groups(server: &Listed) -> Result<Vec<String>> {
    let sql = "SELECT unnest(provider_groups) FROM identities ORDER BY 1";
    Ok(server
        .test
        .texts(sql, &[])
        .await?
        .into_iter()
        .flatten()
        .collect())
}

/// Everybody's session ends when the list says so, the one in the desktop app too. A code that is on its way since before
/// opens nothing, and signing in does not either, for as long as the list says that she is not active.
#[tokio::test]
async fn the_list_ends_the_session_of_the_app_and_a_code_for_it() -> Result<()> {
    let server = Listed::new("").await?;
    let person = server.add("Cleo").await?;
    app::says_yes(&server.db, &cleo(&[])?, Admit::Known).await?;
    user(app::comes(&server.db, Admit::Known, 1).await?)?;
    app::says_yes(&server.db, &cleo(&[])?, Admit::Known).await?;
    server.change(&person, &is_active(false)).await?;
    assert!(by_secret(&server.db, &secret(1)).await?.is_none());
    let refused = why(app::comes(&server.db, Admit::Known, 2).await?);
    assert_eq!(refused, Some(SsoFailure::AccountDisabled));

    server.change(&person, &is_active(true)).await?;
    app::says_yes(&server.db, &cleo(&[])?, Admit::Known).await?;
    user(app::comes(&server.db, Admit::Known, 3).await?)?;
    server.test.close().await
}

/// She was in the group when she signed in for the app, and when the provider was asked. The list has taken her out since.
#[tokio::test]
async fn an_older_answer_does_not_bring_a_group_back() -> Result<()> {
    let server = Listed::new("").await?;
    let person = server.add("Cleo").await?;
    let cooks = server.group("cooks", &[&person]).await?;
    app::says_yes(&server.db, &cleo(&["cooks"])?, Admit::Known).await?;
    let gone = ScimMembers::Remove(vec![person.id]);
    server.members(&cooks, gone).await?;
    user(app::comes(&server.db, Admit::Known, 1).await?)?;
    assert_eq!(groups(&server).await?, Vec::<String>::new(), "a sign-in");

    let back = ScimMembers::Add(vec![person.id]);
    server.members(&cooks, back).await?;
    let asking = server.db.ask_about(ISSUER).await?;
    let asking = asking.context("it is nobody's turn")?;
    let gone = ScimMembers::Remove(vec![person.id]);
    server.members(&cooks, gone).await?;
    let said = cleo(&["cooks"])?;
    let known = KnownGroups::new(&said.groups);
    server
        .db
        .still_there(&asking, &said.person(), (known, None))
        .await?;
    assert_eq!(groups(&server).await?, Vec::<String>::new(), "an answer");
    // The next one is newer than the list, and counts.
    let sql = "UPDATE sso_refresh_tokens SET next_at = now()";
    server.test.run(sql, &[]).await?;
    let asking = server.db.ask_about(ISSUER).await?;
    let asking = asking.context("it is nobody's turn")?;
    server
        .db
        .still_there(&asking, &said.person(), (known, None))
        .await?;
    assert_eq!(groups(&server).await?, ["cooks"]);
    server.test.close().await
}
