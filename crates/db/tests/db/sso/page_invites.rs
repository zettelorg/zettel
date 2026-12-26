//! Accepting an invite to a single page through the provider.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, SsoFailure};
use zettel_db::SecretHash;
use zettel_db::sso::SsoOutcome;
use zettel_test_support::fixtures::{ISSUER, PageWorld, Tree};

use super::support::{Claims, rules, secret, session, why};
use crate::access::sees;
use crate::support::{principal, world};

/// Somebody new becomes a guest with that page. A member, who would find an invite to the workspace still
/// open, gets the page and keeps their role.
#[tokio::test]
async fn an_invite_to_a_page_opens_it_for_whoever_the_provider_knows() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let mut links = Vec::new();
    for _ in 0..2 {
        let (_, token) = tree
            .invite(pages.restricted, AccessLevel::Comment, &world.a.member)
            .await?;
        links.push(SecretHash::of(&zettel_api::InviteToken::try_from(token)?));
    }
    let admin = &world.a.admin;
    admin.connect(test_db.pool(), ISSUER, None).await?;
    let known = Claims {
        subject: admin.subject(),
        ..Claims::of("Admin")?
    };
    let new = Claims::of("Cy")?;
    for (n, (claims, link)) in [(&new, &links[0]), (&known, &links[1])]
        .into_iter()
        .enumerate()
    {
        let token = secret(u8::try_from(n)?);
        let joined = db
            .sso_accept_invite(&claims.person(), &rules(), link, session(&token))
            .await?;
        let SsoOutcome::Joined(user, slug) = joined else {
            anyhow::bail!("{joined:?}");
        };
        assert_eq!(slug.as_str(), "a");
        let signed_in = super::support::by_secret(&db, &token)
            .await?
            .context("signed in")?;
        assert_eq!(signed_in.user_id(), user);
        let reader = db.enter(&signed_in.into(), world.a.id).await?;
        let seen = sees(&test_db, &db, &reader).await?;
        if user == admin.id {
            assert!(seen.contains(&"Salaries comment".to_owned()), "{seen:?}");
            let same = db.enter(&principal(&db, admin).await?, world.a.id).await?;
            assert_eq!(same.shown_role(), zettel_api::WorkspaceRole::Admin);
        } else {
            assert_eq!(seen, ["Salaries comment"]);
        }
        // Used up, by the member as well.
        let again = db
            .sso_accept_invite(&new.person(), &rules(), link, session(&secret(9)))
            .await?;
        assert_eq!(why(again), Some(SsoFailure::InviteInvalid));
    }
    test_db.close().await
}
