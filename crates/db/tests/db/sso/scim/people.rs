//! People on the list, and their accounts.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, PasswordSignIn, SsoFailure, UserChange};
use zettel_db::sso::{Admit, ScimPersonChange, ScimWanted, SsoOutcome};
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, is_active, said};
use crate::sso::support::{self, Claims, rules, why};
use crate::support::{refused_as, session};

async fn signs_in(server: &Listed, name: &str, n: u8) -> Result<SsoOutcome> {
    let token = support::secret(n);
    let (claims, rules) = (Claims::of(name)?, rules());
    let person = claims.person();
    let session = support::session(&token);
    Ok(server
        .db
        .sso_sign_in(&person, &rules, Admit::Known, session)
        .await?)
}

/// She has an account before she has ever been here, and her first sign-in finds it, also where only people with an invite
/// get one. The list made it, and the log says so.
#[tokio::test]
async fn somebody_on_the_list_has_an_account_from_then_on() -> Result<()> {
    let server = Listed::new("").await?;
    let cleo = server.add("Cleo").await?;
    assert_eq!(server.accounts().await?, ["Cleo"]);
    // The provider sends it once more, or makes its list anew.
    assert_eq!(server.add("Cleo").await?, cleo);
    assert_eq!(server.accounts().await?, ["Cleo"]);
    assert_eq!(why(signs_in(&server, "Cleo", 1).await?), None);
    let log = "SELECT action FROM instance_audit_log WHERE action = 'sso_account_created' AND actor_id IS NULL";
    assert_eq!(server.test.texts(log, &[]).await?.len(), 1);

    // The name follows, and the address that she signs in with here does not: that is hers.
    let change = ScimPersonChange {
        name: Some("Cleo Baker".to_owned().try_into()?),
        email: Some("baker@example.org".to_owned().try_into()?),
        ..ScimPersonChange::default()
    };
    server.change(&cleo, &change).await?;
    assert_eq!(server.accounts().await?, ["Cleo Baker"]);
    let email = "SELECT email FROM users WHERE display_name = 'Cleo Baker'";
    let email = server.test.texts(email, &[]).await?;
    assert_eq!(email, [Some("cleo@example.org".to_owned())]);
    server.test.close().await
}

/// Whoever can write an address at the provider would get into the account here. So it stays with whoever has it, and
/// admins see who waits.
#[tokio::test]
async fn an_address_connects_nobody() -> Result<()> {
    let server = Listed::new("").await?;
    let owner = &server.world.a.owner;
    let mut change = said("Mallory")?;
    change.email = Some(owner.email.clone().try_into()?);
    server.db.add_scim_person(&server.caller, &change).await?;
    change = said("Nobody")?;
    change.email = None;
    let nobody = server.db.add_scim_person(&server.caller, &change).await?;
    assert_eq!(server.accounts().await?, Vec::<String>::new());
    let connected = "SELECT subject FROM identities";
    assert!(server.test.texts(connected, &[]).await?.is_empty());
    let waiting = server.access().await?.waiting;
    let waiting: Vec<_> = waiting
        .iter()
        .map(|it| format!("{} {:?}", it.user_name, it.why))
        .collect();
    assert_eq!(waiting, ["mallory Connection", "nobody Address"]);

    // With an address there is an account, and nobody waits who is not active.
    let change = ScimPersonChange {
        email: Some("nobody@example.org".to_owned().try_into()?),
        ..ScimPersonChange::default()
    };
    server.change(&nobody, &change).await?;
    assert_eq!(server.accounts().await?, ["Nobody"]);
    let mut gone = said("Gone")?;
    gone.is_active = Some(false);
    server.db.add_scim_person(&server.caller, &gone).await?;
    assert_eq!(server.accounts().await?, ["Nobody"]);
    assert_eq!(server.access().await?.waiting.len(), 1);
    server.test.close().await
}

/// Not active, and deleted there: both end all that lets them in, and nothing of theirs is deleted. That they can still
/// sign in at the provider does not count against it: some say with this list who may come here.
#[tokio::test]
async fn whoever_is_not_active_is_suspended_until_they_are() -> Result<()> {
    for is_deleted in [false, true] {
        let server = Listed::new("").await?;
        let cleo = server.add("Cleo").await?;
        signs_in(&server, "Cleo", 1).await?;
        if is_deleted {
            server
                .db
                .delete_scim_person(&server.caller, cleo.id)
                .await?;
            let again = server.db.delete_scim_person(&server.caller, cleo.id).await;
            assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
        } else {
            server.change(&cleo, &is_active(false)).await?;
        }
        assert_eq!(server.accounts().await?, ["Cleo (suspended)"]);
        assert!(
            support::by_secret(&server.db, &support::secret(1))
                .await?
                .is_none()
        );
        let refused = signs_in(&server, "Cleo", 2).await?;
        assert_eq!(why(refused), Some(SsoFailure::AccountDisabled));

        // The provider sends her once more. She is the same person.
        assert_eq!(server.add("Cleo").await?.id, cleo.id);
        assert_eq!(server.accounts().await?, ["Cleo"]);
        assert_eq!(why(signs_in(&server, "Cleo", 3).await?), None);
        server.test.close().await?;
    }
    Ok(())
}

/// Somebody new whom the list has as not active gets no account by signing in, wherever anybody would.
#[tokio::test]
async fn nobody_gets_an_account_past_the_list() -> Result<()> {
    let server = Listed::new("").await?;
    let mut gone = said("Cleo")?;
    gone.is_active = Some(false);
    server.db.add_scim_person(&server.caller, &gone).await?;
    let token = support::secret(1);
    let (claims, rules) = (Claims::of("Cleo")?, rules());
    let person = claims.person();
    let session = support::session(&token);
    let outcome = server
        .db
        .sso_sign_in(&person, &rules, Admit::Anyone, session);
    assert_eq!(why(outcome.await?), Some(SsoFailure::AccountDisabled));
    server.test.close().await
}

/// What an admin does by hand counts more than the list, in both directions.
#[tokio::test]
async fn an_admin_counts_more_than_the_list() -> Result<()> {
    let server = Listed::new("").await?;
    let cleo = server.add("Cleo").await?;
    let policy = PasswordSignIn::Everyone;
    let user = "SELECT user_id::text FROM identities";
    let user = server.test.texts(user, &[]).await?.pop().flatten();
    let user = zettel_api::UserId(user.context("no account")?.parse()?);
    let does = async |change| {
        server
            .db
            .change_user(&server.root, user, change, policy)
            .await
    };

    server.change(&cleo, &is_active(false)).await?;
    does(UserChange::Enable).await?;
    // The list says the same as before, with something else in it.
    server.change(&cleo, &is_active(false)).await?;
    assert_eq!(server.accounts().await?, ["Cleo"]);
    assert_eq!(why(signs_in(&server, "Cleo", 1).await?), None);
    // It has her as active in between, and after that its word counts again.
    server.change(&cleo, &is_active(true)).await?;
    server.change(&cleo, &is_active(false)).await?;
    assert_eq!(server.accounts().await?, ["Cleo (suspended)"]);

    does(UserChange::Disable).await?;
    server.change(&cleo, &is_active(true)).await?;
    assert_eq!(server.accounts().await?, ["Cleo (disabled)"]);
    server.test.close().await
}

/// As when the provider refuses to know her: somebody has to be left who can put a mistake right.
#[tokio::test]
async fn the_last_admin_keeps_their_account() -> Result<()> {
    let server = Listed::new("").await?;
    let root = server.world.instance_admin.clone();
    let listed = server.connected(&root).await?;
    server.change(&listed, &is_active(false)).await?;
    assert!(session(&server.db, &root).await?.is_some());
    server
        .db
        .delete_scim_person(&server.caller, listed.id)
        .await?;
    assert!(session(&server.db, &root).await?.is_some());
    server.test.close().await
}

/// Who somebody is does not change. Another subject would give the account to another person at the provider.
#[tokio::test]
async fn a_subject_is_for_good() -> Result<()> {
    let server = Listed::new("").await?;
    let cleo = server.add("Cleo").await?;
    let other = server.change(&cleo, &said("Dan")?).await;
    assert_eq!(refused_as(other), Some(ApiErrorCode::Conflict));
    let mut nobody = said("Eve")?;
    nobody.subject = None;
    let nobody = server.db.add_scim_person(&server.caller, &nobody).await;
    assert_eq!(refused_as(nobody), Some(ApiErrorCode::BadRequest));
    assert_eq!(server.accounts().await?, ["Cleo"]);
    server.test.close().await
}

/// It is found by each of its names, piece by piece, and shows nobody else whom this server knows.
#[tokio::test]
async fn the_list_has_who_the_provider_put_there() -> Result<()> {
    let server = Listed::new("").await?;
    let mut all = Vec::new();
    for name in ["Ben", "Cleo", "Dan"] {
        all.push(server.add(name).await?);
    }
    server
        .db
        .delete_scim_person(&server.caller, all[1].id)
        .await?;
    let find = async |wanted: ScimWanted, piece| {
        let page = server
            .db
            .scim_people(&server.caller, &wanted, piece)
            .await?;
        let names = page.items.iter().map(|it| it.user_name.clone());
        anyhow::Ok((page.total, names.collect::<Vec<_>>()))
    };
    let two = |names: &[&str]| {
        names
            .iter()
            .map(|&name| name.to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        find(ScimWanted::All, (0, 10)).await?,
        (2, two(&["ben", "dan"]))
    );
    assert_eq!(find(ScimWanted::All, (1, 10)).await?, (2, two(&["dan"])));
    assert_eq!(find(ScimWanted::All, (0, 0)).await?, (2, two(&[])));
    let named = ScimWanted::Named("DAN".to_owned());
    assert_eq!(find(named, (0, 10)).await?, (1, two(&["dan"])));
    let subject = ScimWanted::External(all[0].subject.clone());
    assert_eq!(find(subject, (0, 10)).await?, (1, two(&["ben"])));
    assert_eq!(
        find(ScimWanted::Id(all[1].id), (0, 10)).await?,
        (0, two(&[]))
    );

    // The secret is for this provider alone, and goes with it when that gets another address.
    let elsewhere = "https://other.example.org/";
    let other = server.db.admit_scim(super::secret(1), elsewhere).await;
    assert_eq!(refused_as(other), Some(ApiErrorCode::Unauthenticated));
    server.db.move_issuer(ISSUER, elsewhere).await?;
    let old = server
        .db
        .add_scim_person(&server.caller, &said("Eve")?)
        .await;
    assert_eq!(refused_as(old), Some(ApiErrorCode::Unauthenticated));
    let other = server.db.admit_scim(super::secret(1), elsewhere).await?;
    let page = server.db.scim_people(&other, &ScimWanted::All, (0, 10));
    assert_eq!(page.await?.total, 2);
    server.test.close().await
}
