//! What happens to somebody whom the provider has let go, and how they come back.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccountStatus, DisabledBy, InstanceRole, NewPassword, PasswordSignIn, PublicLinkSecret,
    ResetToken, SsoFailure, TokenScope, UserChange,
};
use zettel_db::sso::{Admit, Refused};
use zettel_db::{AccountSignal, Channel, Committed, PasswordHash, ResetIssuer, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER, PageWorld, PublicWorld, World};

use super::{Says, Watched, give_token, known, passes, token};
use crate::sso::support::{Claims, Server, by_secret, secret, user, why};
use crate::support::{handle, session};

/// Everything that lets her in ends, whatever it began with. Her place in the workspace is left alone, and so is
/// everybody else.
#[tokio::test]
async fn all_that_lets_them_in_ends_at_once_and_nothing_else() -> Result<()> {
    let test = TestDb::new().await?;
    let world = World::create(&test).await?;
    let (db, pool) = (&handle(&test), test.pool());
    let (cleo, other) = (&world.a.member, &world.a.owner);
    for actor in [other, cleo] {
        actor.connect(pool, ISSUER, None).await?;
        give_token(&test, actor).await?;
    }
    let phone = cleo.elsewhere(pool).await?;
    phone.began_at(pool, ISSUER).await?;
    let program = world.a.api_token(&test, cleo, TokenScope::Write);
    let program = SecretHash::of(&program.await?.try_into()?);
    let members = "SELECT user_id::text || role FROM memberships ORDER BY 1";
    let before = test.texts(members, &[]).await?;

    passes(&test, "6 minutes", &cleo.subject()).await?;
    let first = db.ask_about(ISSUER).await?.context("nobody")?;
    assert_eq!(db.was_refused(&first).await?, Refused::Open);
    assert!(session(db, cleo).await?.is_some(), "nothing is certain yet");
    let witness = db.ask_about(ISSUER).await?.context("no witness")?;
    let claims = Claims {
        subject: other.subject(),
        ..Claims::of("Owner")?
    };
    db.still_there(&witness, &claims.person(), (None, None))
        .await?;
    assert_eq!(
        db.ask_about(ISSUER).await?,
        None,
        "it may be for a moment only"
    );
    passes(&test, "1 minute", "").await?;
    let mut signals = db.signals();
    let second = db.ask_about(ISSUER).await?.context("not again")?;
    assert_eq!(second.user_id(), cleo.id);
    assert_eq!(db.was_refused(&second).await?, Refused::Suspended);

    let told = AccountSignal::UserDisabled(cleo.id);
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![told]));
    assert!(session(db, cleo).await?.is_none());
    assert!(session(db, &phone).await?.is_none());
    let by_program = db.principal_by_token(&program, Channel::Rest);
    assert!(by_program.await?.is_none());
    assert!(session(db, other).await?.is_some());
    assert_eq!(test.texts(members, &[]).await?, before);
    let log = "SELECT action || ' ' || (subject_id = $1::uuid) || ' ' || (actor_id IS NULL)
                 FROM instance_audit_log";
    assert_eq!(
        test.texts(log, &[&cleo.id.0.to_string()]).await?,
        [Some("sso_account_disabled true true".to_owned())]
    );

    // An answer that comes twice changes nothing more.
    assert_eq!(db.was_refused(&second).await?, Refused::TooLate);
    test.close().await
}

/// The public links of somebody whom it lets go open nothing, and wait for them. They end if an admin says so too.
#[tokio::test]
async fn public_links_rest_until_whoever_keeps_them_is_back() -> Result<()> {
    let test = TestDb::new().await?;
    let world = World::create(&test).await?;
    let pages = PageWorld::create(&test, &world.a).await?;
    let public = PublicWorld::create(&test, &world.a, &pages).await?;
    let (db, pool) = (&handle(&test), test.pool());
    let root = session(db, &world.instance_admin).await?.context("out")?;
    let root = root.instance_admin().context("an admin")?;
    let policy = PasswordSignIn::Everyone;
    let (cleo, other) = (&world.a.member, &world.a.owner);
    for actor in [other, cleo] {
        actor.connect(pool, ISSUER, None).await?;
        give_token(&test, actor).await?;
    }
    let all = "SELECT id::text FROM public_links ORDER BY id";
    let kept = test.texts(all, &[]).await?;
    assert!(!kept.is_empty());
    let opens = async || {
        let secret = SecretHash::of(&PublicLinkSecret::try_from(
            public.restricted_secret.clone(),
        )?);
        anyhow::Ok(db.visitor(&secret).await.is_ok())
    };
    assert!(opens().await?);

    for by_mistake in [true, false] {
        passes(&test, "6 minutes", &cleo.subject()).await?;
        let first = db.ask_about(ISSUER).await?.context("nobody")?;
        assert_eq!(db.was_refused(&first).await?, Refused::Open);
        let witness = db.ask_about(ISSUER).await?.context("no witness")?;
        let claims = Claims {
            subject: other.subject(),
            refresh: Some(token(2)),
            ..Claims::of("Owner")?
        };
        db.still_there(&witness, &claims.person(), (None, None))
            .await?;
        passes(&test, "1 minute", "").await?;
        let second = db.ask_about(ISSUER).await?.context("not again")?;
        assert_eq!(db.was_refused(&second).await?, Refused::Suspended);
        assert!(!opens().await?, "a visitor reads it");
        db.clean_up().await;
        assert_eq!(test.texts(all, &[]).await?, kept, "they rest");
        if by_mistake {
            passes(&test, "46 minutes", &cleo.subject()).await?;
            let again = db.ask_about(ISSUER).await?.context("never again")?;
            assert_eq!(again.user_id(), cleo.id);
            let claims = Claims {
                subject: cleo.subject(),
                refresh: Some(token(3)),
                ..Claims::of("Member")?
            };
            db.still_there(&again, &claims.person(), (None, None))
                .await?;
            assert!(opens().await?, "they are back");
        } else {
            db.change_user(&root, cleo.id, UserChange::Disable, policy)
                .await?;
            let left = "SELECT id::text FROM public_links WHERE kept_by = $1::uuid";
            let left = test.texts(left, &[&cleo.id.0.to_string()]).await?;
            assert_eq!(left.len(), 0, "an admin has said so");
        }
    }
    test.close().await
}

/// An admin enables somebody whom the provider refuses. That stands until they sign in there.
#[tokio::test]
async fn whoever_an_admin_enables_is_not_let_go_again() -> Result<()> {
    for is_away_in_between in [false, true] {
        enabled_by_an_admin(is_away_in_between).await?;
    }
    Ok(())
}

async fn enabled_by_an_admin(is_away_in_between: bool) -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    let root = people.server.principal(&people.server.root).await?;
    let root = root.instance_admin().context("an admin")?;
    let gone = |name: &str| {
        if name == "Cleo" {
            Says::Refused
        } else {
            Says::Known
        }
    };
    people.passes("6 minutes").await?;
    people.two_rounds(gone).await?;
    people.assert_enabled(&["Ben"]).await?;
    if is_away_in_between {
        people.passes("46 minutes").await?;
        while let Some(asking) = people.next().await? {
            people.db().was_not_asked(&asking).await?;
        }
    }
    let cleo = people.actor("Cleo")?.id;
    let policy = PasswordSignIn::Everyone;
    people
        .db()
        .change_user(&root, cleo, UserChange::Enable, policy)
        .await?;
    for _ in 0..5 {
        people.passes("46 minutes").await?;
        people.two_rounds(gone).await?;
    }
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}

/// Her browser asked for no token this time. That she signed in says more than a refusal of the one from before.
#[tokio::test]
async fn a_sign_in_without_a_token_outweighs_a_refusal_of_the_older_one() -> Result<()> {
    for how_far in 0..3 {
        let people = Watched::new(&["Ben", "Cleo"]).await?;
        let gone = |name: &str| {
            if name == "Cleo" {
                Says::Refused
            } else {
                Says::Known
            }
        };
        people.passes("6 minutes").await?;
        // Nobody knows yet that her token is good for nothing, or it was refused once, or she was let go for it.
        if how_far > 0 {
            people.round(gone).await?;
        }
        if how_far > 1 {
            people.passes("1 minute").await?;
            people.round(gone).await?;
            people.assert_enabled(&["Ben"]).await?;
        }
        let claims = Claims::of("Cleo")?;
        user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
        for _ in 0..5 {
            people.two_rounds(gone).await?;
            people.passes("46 minutes").await?;
        }
        people.assert_enabled(&["Ben", "Cleo"]).await?;
        assert_eq!(people.with_token().await?, ["Ben"], "{how_far}");
        people.close().await?;
    }
    Ok(())
}

/// An answer that was under way when she signed in is about the time before.
#[tokio::test]
async fn an_answer_from_before_a_sign_in_without_a_token_comes_too_late() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    people
        .round(|name| {
            if name == "Cleo" {
                Says::Refused
            } else {
                Says::Known
            }
        })
        .await?;
    people.passes("1 minute").await?;
    let second = people.next_is("Cleo").await?;
    let claims = Claims::of("Cleo")?;
    user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
    assert_eq!(people.db().was_refused(&second).await?, Refused::TooLate);
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.close().await
}

/// The link disconnects the account from the provider, which could never give it back then.
#[tokio::test]
async fn a_reset_link_takes_a_suspended_account_from_the_provider() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    let root = people.server.principal(&people.server.root).await?;
    let root = root.instance_admin().context("an admin")?;
    let cleo = people.actor("Cleo")?.id;
    let link: ResetToken = "5".repeat(64).try_into()?;
    let hash = SecretHash::of(&link);
    people
        .db()
        .create_reset(ResetIssuer::Admin(&root, cleo), &hash)
        .await?;
    people.passes("6 minutes").await?;
    people
        .two_rounds(|name| {
            if name == "Cleo" {
                Says::Refused
            } else {
                Says::Known
            }
        })
        .await?;
    assert_eq!(people.suspended().await?.len(), 1);
    let password = PasswordHash::of(&NewPassword::try_from("correct horse".to_owned())?);
    people.db().reset_password(&hash, &password, None).await?;
    let users = people.db().users(&root).await?;
    let she = users.iter().find(|user| user.id == cleo);
    let AccountStatus::Disabled { by, .. } = she.context("no Cleo")?.account else {
        anyhow::bail!("the link enabled her");
    };
    assert_eq!(by, DisabledBy::Admin);
    people.close().await
}

/// The provider is wrong, or it has let them in again. Signing in there is all that it takes, and everything is there.
#[tokio::test]
async fn whoever_signs_in_there_again_has_their_account_back() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    let gone = |name: &str| {
        if name == "Cleo" {
            Says::Refused
        } else {
            Says::Known
        }
    };
    passes(
        &people.server.test,
        "6 minutes",
        &people.actor("Cleo")?.subject(),
    )
    .await?;
    people.two_rounds(gone).await?;
    people.assert_enabled(&["Ben"]).await?;

    let mut claims = Claims::of("Cleo")?;
    claims.refresh = Some(token(3));
    let back = people.server.sign_in(&claims, Admit::Known, 1).await?;
    assert_eq!(user(back)?, people.actor("Cleo")?.id);
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    assert!(by_secret(people.db(), &secret(1)).await?.is_some());
    assert_eq!(people.with_token().await?, ["Ben", "Cleo"]);
    assert_eq!(
        people.server.log().await?,
        [
            "sso_account_disabled Cleo by another",
            "sso_account_enabled Cleo by another"
        ]
    );
    people.close().await
}

/// What an admin says goes: the provider does not enable an account that one of them disabled, also if the provider
/// had let the person go before.
#[tokio::test]
async fn an_account_that_an_admin_disabled_stays_disabled() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    let (db, policy) = (people.db(), PasswordSignIn::Everyone);
    let root = people.server.principal(&people.server.root).await?;
    let root = root.instance_admin().context("an admin")?;
    let by = async |actor: &Actor| {
        let users = db.users(&root).await?;
        let user = users.into_iter().find(|user| user.id == actor.id);
        anyhow::Ok(match user.context("no account")?.account {
            AccountStatus::Enabled => None,
            AccountStatus::Disabled { by, .. } => Some(by),
        })
    };
    let (ben, cleo) = (people.actor("Ben")?, people.actor("Cleo")?);
    passes(&people.server.test, "6 minutes", &cleo.subject()).await?;
    let gone = |name: &str| {
        if name == "Cleo" {
            Says::Refused
        } else {
            Says::Known
        }
    };
    people.two_rounds(gone).await?;
    assert_eq!(by(cleo).await?, Some(DisabledBy::Provider));
    // The provider is being asked about Ben while an admin disables him, and knows him.
    people.passes("6 minutes").await?;
    let under_way = people.next_is("Ben").await?;
    for actor in [ben, cleo] {
        db.change_user(&root, actor.id, UserChange::Disable, policy)
            .await?;
        assert_eq!(by(actor).await?, Some(DisabledBy::Admin));
    }
    people.known(&under_way).await?;
    assert_eq!(by(ben).await?, Some(DisabledBy::Admin));
    for (name, n) in [("Ben", 1), ("Cleo", 2)] {
        let claims = Claims::of(name)?;
        let refused = people.server.sign_in(&claims, Admit::Anyone, n).await?;
        assert_eq!(why(refused), Some(SsoFailure::AccountDisabled));
    }
    people.assert_enabled(&[]).await?;

    // And an admin enables one that the provider let go.
    db.change_user(&root, cleo.id, UserChange::Enable, policy)
        .await?;
    assert_eq!(by(cleo).await?, None);
    people.close().await
}

/// A mistake at the provider must leave somebody who can put it right. She is signed out where she came in by the
/// provider, and her password is good.
#[tokio::test]
async fn the_last_admin_keeps_their_account() -> Result<()> {
    let server = Server::new().await?;
    let (db, pool) = (&server.db, server.test.pool());
    let root = &server.root;
    let phone = root.elsewhere(pool).await?;
    let ben = Actor::create(pool, "Ben", InstanceRole::Admin).await?;
    for actor in [&server.ana, root, &ben] {
        actor.connect(pool, ISSUER, None).await?;
        give_token(&server.test, actor).await?;
    }
    phone.began_at(pool, ISSUER).await?;

    // While there are two of them, neither is the last.
    for (admin, expected) in [(&ben, Refused::Suspended), (root, Refused::LastAdmin)] {
        passes(&server.test, "6 minutes", &admin.subject()).await?;
        let first = db.ask_about(ISSUER).await?.context("nobody")?;
        assert_eq!(first.user_id(), admin.id);
        assert_eq!(db.was_refused(&first).await?, Refused::Open);
        let witness = db.ask_about(ISSUER).await?.context("no witness")?;
        let subject = witness.subject().to_owned();
        let claims = Claims {
            subject,
            ..Claims::of("Ana")?
        };
        db.still_there(&witness, &claims.person(), (None, None))
            .await?;
        passes(&server.test, "1 minute", "").await?;
        let second = db.ask_about(ISSUER).await?.context("not again")?;
        assert_eq!(db.was_refused(&second).await?, expected);
    }
    // She is asked about again in a while, and nobody else is because of her.
    for _ in 0..3 {
        assert_eq!(db.ask_about(ISSUER).await?, None, "again already");
        passes(&server.test, "1 minute", "").await?;
    }
    passes(&server.test, "45 minutes", "").await?;
    let mut asked = Vec::new();
    while let Some(asking) = db.ask_about(ISSUER).await? {
        asked.push(asking.user_id());
    }
    assert!(asked.contains(&root.id), "never again");
    assert!(session(db, root).await?.is_some());
    assert!(session(db, &phone).await?.is_none());
    server.test.close().await
}

#[tokio::test]
async fn whoever_signed_in_meanwhile_is_not_let_go_by_an_older_answer() -> Result<()> {
    let people = Watched::new(&["Ben", "Cleo"]).await?;
    passes(
        &people.server.test,
        "6 minutes",
        &people.actor("Cleo")?.subject(),
    )
    .await?;
    let first = people.next_is("Cleo").await?;
    people.db().was_refused(&first).await?;
    let ben = people.next_is("Ben").await?;
    people.known(&ben).await?;
    people.passes("1 minute").await?;
    let second = people.next_is("Cleo").await?;
    let mut claims = Claims::of("Cleo")?;
    claims.refresh = Some(token(3));
    user(people.server.sign_in(&claims, Admit::Known, 1).await?)?;
    assert_eq!(people.db().was_refused(&second).await?, Refused::TooLate);
    people.assert_enabled(&["Ben", "Cleo"]).await?;
    people.passes("6 minutes").await?;
    assert_eq!(
        people.round(|_| Says::Known).await?,
        [known("Ben"), known("Cleo")]
    );
    people.close().await
}
