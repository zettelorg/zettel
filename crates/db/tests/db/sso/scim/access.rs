//! The secret of the provider.

use anyhow::Result;
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, OldScimSecret};
use zettel_db::sso::ScimWanted;
use zettel_test_support::fixtures::ISSUER;

use super::{Listed, is_active, said, secret};
use crate::identity::still_waits;
use crate::support::refused_as;

const NO: Option<ApiErrorCode> = Some(ApiErrorCode::Unauthenticated);

/// The old one is good until the provider has used the new one, or ends at once if somebody else may have it.
#[tokio::test]
async fn a_secret_is_replaced_without_a_gap() -> Result<()> {
    let server = Listed::new("").await?;
    let (db, root) = (&server.db, &server.root);
    let good = async |n| refused_as(db.admit_scim(secret(n), ISSUER).await).is_none();
    assert!(good(1).await && !good(2).await);
    db.make_scim_secret(
        root,
        ISSUER,
        (&secret(2), OldScimSecret::UntilTheNewOneIsUsed),
    )
    .await?;
    assert!(good(1).await && good(1).await);
    assert!(server.access().await?.is_replaced);
    // Nobody has seen the new one, because the answer got lost, and the admin makes another.
    db.make_scim_secret(
        root,
        ISSUER,
        (&secret(4), OldScimSecret::UntilTheNewOneIsUsed),
    )
    .await?;
    db.make_scim_secret(
        root,
        ISSUER,
        (&secret(2), OldScimSecret::UntilTheNewOneIsUsed),
    )
    .await?;
    assert!(good(1).await && !good(4).await);
    server.add("Cleo").await?;
    assert!(good(2).await && !good(1).await && good(2).await);
    assert!(!server.access().await?.is_replaced);
    // Whoever was let in with the old one a moment ago writes nothing any more.
    assert_eq!(
        refused_as(db.add_scim_person(&server.caller, &said("Dan")?).await),
        NO
    );

    db.make_scim_secret(root, ISSUER, (&secret(3), OldScimSecret::EndsNow))
        .await?;
    assert!(!good(2).await && good(3).await);
    assert_eq!(server.accounts().await?, ["Cleo"], "the list goes on");
    let log = "SELECT action FROM instance_audit_log WHERE action LIKE 'scim%'";
    assert_eq!(server.test.texts(log, &[]).await?.len(), 5);
    server.test.close().await
}

/// The list goes with it, and nobody loses anything. Whoever it had suspended is back with a sign-in.
#[tokio::test]
async fn turning_it_off_leaves_accounts_as_they_are() -> Result<()> {
    let server = Listed::new("").await?;
    let (ben, _) = (server.add("Ben").await?, server.add("Cleo").await?);
    server.change(&ben, &is_active(false)).await?;
    server.group("cooks", &[&ben]).await?;
    for _ in 0..2 {
        server.db.turn_scim_off(&server.root).await?;
    }
    assert!(server.db.scim_access(&server.root, ISSUER).await?.is_none());
    assert_eq!(
        refused_as(server.db.admit_scim(secret(1), ISSUER).await),
        NO
    );
    let all = server
        .db
        .scim_people(&server.caller, &ScimWanted::All, (0, 9));
    assert_eq!(all.await?.total, 0);
    assert_eq!(server.accounts().await?, ["Ben (suspended)", "Cleo"]);

    let claims = crate::sso::support::Claims::of("Ben")?;
    let token = crate::sso::support::secret(1);
    let session = crate::sso::support::session(&token);
    let (person, rules) = (claims.person(), crate::sso::support::rules());
    let admit = zettel_db::sso::Admit::Known;
    server
        .db
        .sso_sign_in(&person, &rules, admit, session)
        .await?;
    assert_eq!(server.accounts().await?, ["Ben", "Cleo"]);
    server.test.close().await
}

/// An admin has to see that the provider calls people something else on its list than when they sign in.
#[tokio::test]
async fn admins_see_whether_the_list_fits_the_accounts() -> Result<()> {
    let server = Listed::new("").await?;
    let owner = &server.world.a.owner;
    owner.connect(server.test.pool(), ISSUER, None).await?;
    server.add("Cleo").await?;
    let counts = async || {
        let it = server.access().await?;
        anyhow::Ok((it.people, it.known, it.unlisted))
    };
    // He has never signed in there, and she has not yet.
    assert_eq!(counts().await?, (1, 0, 0));
    let signed_in = "UPDATE identities SET last_used_at = now() WHERE user_id = $1::uuid";
    server
        .test
        .run(signed_in, &[&owner.id.0.to_string()])
        .await?;
    assert_eq!(counts().await?, (1, 0, 1));
    server
        .test
        .run("UPDATE identities SET last_used_at = now()", &[])
        .await?;
    assert_eq!(counts().await?, (1, 1, 1));
    server.test.close().await
}

/// An admin enables somebody, and has the settings of the server first and then the row on the list. The list does it in the
/// same order, so neither waits for what the other one has.
#[tokio::test]
async fn whoever_writes_the_list_waits_before_it_has_anything() -> Result<()> {
    let server = Listed::new("").await?;
    let cleo = server.add("Cleo").await?;
    let mut admin = server.test.pool().begin().await?;
    sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
        .execute(&mut *admin)
        .await?;
    let mut provider = JoinSet::new();
    let (db, caller) = (server.db.clone(), server.caller.clone());
    provider.spawn(async move {
        let gone = is_active(false);
        db.change_scim_person(&caller, cleo.id, &gone).await
    });
    still_waits(&server.test, &mut provider, 1).await?;
    sqlx::query("SELECT 1 FROM scim_people FOR UPDATE NOWAIT")
        .execute(&mut *admin)
        .await?;
    admin.commit().await?;
    while let Some(done) = provider.join_next().await {
        done??;
    }
    assert_eq!(server.accounts().await?, ["Cleo (suspended)"]);
    server.test.close().await
}
