//! What an answer changes, and where the tokens come from and go to.

use anyhow::{Context as _, Result};
use zettel_api::{DisplayName, PasswordSignIn};
use zettel_db::sso::{
    Admit, ConfirmedBy, Heard, KnownGroups, NewPurpose, Provider, Refused, TokenWalk,
};
use zettel_test_support::fixtures::ISSUER;

use super::{Says, Watched, token};
use crate::identity::sessions::verified;
use crate::sso::support::{Claims, GROUP, Server, pending, rules, secret, session, user};

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

const PERSON: &str = "SELECT u.display_name || ' ' || coalesce(i.admin_group, '-') || ' '
                             || coalesce(i.last_used_at::text, 'never')
                        FROM identities i JOIN users u ON u.id = i.user_id";

/// As after a sign-in, but for the time of the last one. Without groups nobody stops being an admin.
#[tokio::test]
async fn what_the_provider_says_counts_as_after_a_sign_in() -> Result<()> {
    let people = Watched::new(&["Ben"]).await?;
    let ask = async |name: &str, groups: &[&str]| {
        people.passes("6 minutes").await?;
        let asking = people.next().await?.context("nobody")?;
        let mut claims = Claims::of("Ben")?;
        claims.name = Some(DisplayName::try_from(name.to_owned())?);
        claims.groups = names(groups);
        let known = KnownGroups::new(&claims.groups);
        let said = claims.person();
        let heard = people
            .db()
            .still_there(&asking, &said, (known, Some(GROUP)));
        assert_eq!(heard.await?, Heard::InTime);
        let person = people.server.test.texts(PERSON, &[]).await?.pop();
        person.flatten().context("no person")
    };
    assert_eq!(ask("Ben", &["cooks"]).await?, "Ben - never");
    assert_eq!(
        ask("Benjamin", &["cooks", GROUP]).await?,
        format!("Benjamin {GROUP} never")
    );
    assert_eq!(
        ask("Benjamin", &[]).await?,
        format!("Benjamin {GROUP} never")
    );
    assert_eq!(ask("Benjamin", &["cooks"]).await?, "Benjamin - never");

    // He has chosen his own name since.
    let own = "UPDATE users SET display_name = 'Benny' WHERE display_name = 'Benjamin'";
    people.server.test.run(own, &[]).await?;
    assert_eq!(ask("Ben", &["cooks"]).await?, "Benny - never");
    assert_eq!(
        people.server.log().await?,
        [
            "sso_admin_granted Benjamin by another",
            "sso_admin_revoked Benjamin by another"
        ]
        .map(|line| line.replace("Benjamin", "Benny"))
    );
    people.close().await
}

/// What the provider said cannot be used, and it gave no other token. Maybe the one that it took is good for nothing now,
/// so a refusal after that says nothing about him.
#[tokio::test]
async fn a_token_that_was_taken_without_another_one_may_be_used_up() -> Result<()> {
    let people = Watched::new(&["Ben"]).await?;
    people.passes("6 minutes").await?;
    let asking = people.next().await?.context("nobody")?;
    people.db().was_answered_badly(&asking, None).await?;
    people.passes("6 minutes").await?;
    let asking = people.next().await?.context("nobody")?;
    let refused = people.db().was_refused(&asking).await?;
    assert_eq!(refused, Refused::GivenUp);
    people.close().await
}

/// Many providers give another token each time, and some never do.
#[tokio::test]
async fn the_next_token_takes_the_place_of_the_one_before() -> Result<()> {
    let people = Watched::new(&["Ben"]).await?;
    let mut claims = Claims::of("Ben")?;
    let mut last = b"token".to_vec();
    for next in [Some(token(1)), None, Some(token(2))] {
        people.passes("6 minutes").await?;
        let asking = people.next().await?.context("nobody")?;
        assert_eq!(asking.token().as_bytes(), last);
        claims.refresh = next.clone();
        let said = claims.person();
        let answered = people.db().still_there(&asking, &said, (None, None));
        assert_eq!(answered.await?, Heard::InTime);
        last = next.map_or(last, |next| next.as_bytes().to_vec());
        // The same answer again is about a token that is not there any more.
        let twice = people.db().still_there(&asking, &said, (None, None));
        assert_eq!(twice.await?, Heard::TooLate);
    }
    people.passes("6 minutes").await?;
    let asking = people.next().await?.context("nobody")?;
    people
        .db()
        .was_answered_badly(&asking, Some(&token(4)))
        .await?;
    people.passes("6 minutes").await?;
    let asking = people.next().await?.context("nobody")?;
    assert_eq!(*asking.token(), token(4));
    people.db().give_token_up(&asking).await?;
    assert_eq!(people.with_token().await?, Vec::<String>::new());
    people.close().await
}

/// The wish for a token can be taken out of the address of a sign-in. Whoever does that is asked about all the same.
#[tokio::test]
async fn a_sign_in_without_a_token_keeps_the_one_from_before() -> Result<()> {
    let server = Server::new().await?;
    let mut claims = Claims::of("Ben")?;
    let stored = async || {
        let sql = "SELECT encode(sealed, 'hex') FROM sso_refresh_tokens";
        server.test.texts(sql, &[]).await
    };
    user(server.sign_in(&claims, Admit::Anyone, 1).await?)?;
    assert_eq!(stored().await?, []);
    claims.refresh = Some(token(1));
    user(server.sign_in(&claims, Admit::Anyone, 2).await?)?;
    assert_eq!(stored().await?, [Some("01".repeat(40))]);
    claims.refresh = None;
    user(server.sign_in(&claims, Admit::Anyone, 3).await?)?;
    assert_eq!(stored().await?, [Some("01".repeat(40))]);
    server.test.close().await
}

/// Whoever connects an account that has a password never signed in through the provider yet, and is asked about from
/// then on: with the session that they have, and with the one that they get for their password.
#[tokio::test]
async fn connecting_an_account_keeps_the_token() -> Result<()> {
    let tokens = "SELECT encode(sealed, 'hex') FROM sso_refresh_tokens";
    for by_password in [false, true] {
        let server = Server::new().await?;
        let ana = server.principal(&server.ana).await?;
        let password = verified(server.test.pool(), &server.ana).await?;
        let purpose = if by_password {
            NewPurpose::PasswordLink(server.ana.id, &password)
        } else {
            NewPurpose::Link(&ana)
        };
        let connecting = server.connecting(purpose).await?;
        let mut claims = server.claims()?;
        claims.refresh = Some(token(5));
        user(server.hold(&connecting, &claims).await?)?;
        assert_eq!(server.count(tokens).await?, 0, "she has not said yes");
        let question = server.question().await?;
        let (rules, new) = (rules(), secret(1));
        let by = if by_password {
            ConfirmedBy::Password {
                rules: &rules,
                session: session(&new),
            }
        } else {
            ConfirmedBy::Session(&ana)
        };
        server
            .db
            .confirm_connection(&pending(1), ISSUER, question, by)
            .await?;
        assert_eq!(
            server.test.texts(tokens, &[]).await?,
            [Some("05".repeat(40))]
        );
        server.test.close().await?;
    }
    Ok(())
}

/// The server seals with another key while somebody says yes. What they get is the token as it is sealed now: as it was read
/// before that, no key would open it once the old one is gone.
#[tokio::test]
async fn a_yes_takes_the_token_as_it_is_sealed_by_then() -> Result<()> {
    let server = Server::new().await?;
    let ana = server.principal(&server.ana).await?;
    let connecting = server.connecting(NewPurpose::Link(&ana)).await?;
    let mut claims = server.claims()?;
    claims.refresh = Some(token(5));
    user(server.hold(&connecting, &claims).await?)?;
    let question = server.question().await?;
    // The yes has read the question, and waits for the account.
    let mut held = server.test.pool().begin().await?;
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE")
        .bind(server.ana.id.0)
        .execute(&mut *held)
        .await?;
    let secret = pending(1);
    let yes = server
        .db
        .confirm_connection(&secret, ISSUER, question, ConfirmedBy::Session(&ana));
    let sealing = async {
        server.test.until_waiting(1).await?;
        let mut walk = TokenWalk::default();
        while let Some(part) = server.db.stored_refresh_tokens(&mut walk, 9).await? {
            for was in part {
                assert!(server.db.store_token_again(&was, &token(6)).await?);
            }
        }
        held.commit().await?;
        anyhow::Ok(())
    };
    let (yes, sealed) = tokio::join!(yes, sealing);
    sealed?;
    yes?;
    let stored = "SELECT encode(sealed, 'hex') FROM sso_refresh_tokens";
    assert_eq!(
        server.test.texts(stored, &[]).await?,
        [Some("06".repeat(40))]
    );
    server.test.close().await
}

/// No key opens it for now. It stays, nobody is asked about with it, and they are listed as somebody about whom nobody can ask,
/// until the next start, or until the token is sealed again or is another one.
#[tokio::test]
async fn a_token_that_no_key_opens_is_set_aside_and_never_deleted() -> Result<()> {
    let people = Watched::new(&["Ben"]).await?;
    let root = people.server.principal(&people.server.root).await?;
    let root = root.instance_admin().context("an admin")?;
    let others = async || {
        let it = people.db().asked_about(&root, ISSUER).await?;
        anyhow::Ok((it.people, it.others.len()))
    };
    for again in 0..3 {
        people.passes("6 minutes").await?;
        let asking = people.next().await?.context("nobody")?;
        people.db().set_token_aside(&asking).await?;
        assert_eq!(people.with_token().await?, ["Ben"]);
        assert_eq!(others().await?, (0, 1));
        people.passes("2 hours").await?;
        assert!(people.next().await?.is_none(), "he is asked about");
        match again {
            0 => people.db().try_closed_tokens_again().await?,
            1 => {
                let mut walk = TokenWalk::default();
                while let Some(part) = people.db().stored_refresh_tokens(&mut walk, 9).await? {
                    for was in part {
                        people.db().store_token_again(&was, &token(6)).await?;
                    }
                }
            }
            _ => {
                let mut claims = Claims::of("Ben")?;
                claims.refresh = Some(token(7));
                user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
            }
        }
        assert_eq!(others().await?, (1, 0));
    }
    people.close().await
}

/// A provider that is not asked any more, and another one, have no use for what is there.
#[tokio::test]
async fn a_server_that_does_not_ask_keeps_no_tokens() -> Result<()> {
    for (issuer, is_asked_again, kept) in [
        (Some(ISSUER), true, 1),
        (Some(ISSUER), false, 0),
        (Some("https://other.example.org/"), true, 0),
        (None, false, 0),
    ] {
        let people = Watched::new(&["Ben"]).await?;
        let provider = issuer.map(|issuer| Provider {
            issuer,
            admin_group: None,
            fills: &[],
            is_asked_again,
        });
        let policy = PasswordSignIn::Everyone;
        people.db().settle_sso(provider, policy).await?;
        assert_eq!(people.with_token().await?.len(), kept, "{issuer:?}");
        people.close().await?;
    }
    Ok(())
}

/// The provider's address changed, and `zettel sso-move-issuer` was run.
#[tokio::test]
async fn tokens_move_with_the_name_of_the_provider() -> Result<()> {
    let people = Watched::new(&["Ben"]).await?;
    let new = "https://sso.example.org/";
    assert_eq!(people.db().move_issuer(ISSUER, new).await?, 1);
    people.passes("6 minutes").await?;
    assert!(people.next().await?.is_none());
    assert!(people.db().ask_about(new).await?.is_some());
    people.close().await
}

#[tokio::test]
async fn admins_see_whom_nobody_can_ask_about() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo", "Dan"]).await?;
    let root = people.server.principal(&people.server.root).await?;
    let root = root.instance_admin().context("an admin")?;
    let seen = async || {
        let it = people.db().asked_about(&root, ISSUER).await?;
        let others = it.others.iter().map(|one| one.display_name.as_str());
        let others: Vec<String> = others.map(str::to_owned).collect();
        anyhow::Ok((it.people, it.heard_at.is_some(), others))
    };
    assert_eq!(seen().await?, (3, false, names(&[])));
    people.passes("6 minutes").await?;
    let ben = people.next().await?.context("nobody")?;
    people.db().give_token_up(&ben).await?;
    let gone = people.name_of(&ben)?.to_owned();
    assert_eq!(seen().await?, (2, false, vec![gone.clone()]));
    let heard = people.round(|_| Says::Known).await?;
    assert_eq!(heard.len(), 2);
    assert!(heard.iter().all(|(name, _)| *name != gone));
    assert_eq!(seen().await?, (2, true, vec![gone]));
    // Refused, and nobody knows yet what that means.
    people.passes("6 minutes").await?;
    people.round(|_| Says::Refused).await?;
    assert_eq!(seen().await?.2.len(), 3);
    people.close().await
}
