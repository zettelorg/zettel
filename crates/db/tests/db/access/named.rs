//! People by a name or an address, for a search.

use anyhow::Result;
use zettel_api::{ApiErrorCode, SaidPerson, TokenScope, UserId};
use zettel_db::{DbError, Scope};
use zettel_test_support::fixtures::PageWorld;

use crate::support::{program, refused_as, scope, token_scope, world};

fn said(words: &[&str]) -> Result<Vec<SaidPerson>> {
    let words = words
        .iter()
        .map(|word| SaidPerson::try_from((*word).to_owned()));
    Ok(words.collect::<Result<_, _>>()?)
}

#[tokio::test]
async fn a_search_finds_people_by_what_somebody_who_knows_them_says() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let member = scope(&db, &a.member, a.id).await?;
    let called = async |who: &Scope, words: &[&str]| -> Result<Result<Vec<UserId>, DbError>> {
        Ok(db.people_called(who, &said(words)?).await)
    };
    let both = called(&member, &["me", &a.owner.email, "ADMIN-A"]).await??;
    assert_eq!(both, [a.member.id, a.owner.id, a.admin.id]);
    assert_eq!(called(&member, &[]).await??, []);

    // A part of a name lists whoever has it, as for sharing a page.
    let part = called(&member, &["admin"]).await?.unwrap_err();
    assert!(part.to_string().contains(&a.admin.email), "{part}");
    assert!(part.to_string().contains("`created_by`"), "{part}");
    assert_eq!(refused_as(Err::<(), _>(part)), Some(ApiErrorCode::NotFound));
    // Somebody in another workspace is nobody here.
    let elsewhere = called(&member, &[&world.b.member.email])
        .await?
        .unwrap_err();
    let nowhere = called(&member, &["nobody@example.org"]).await?.unwrap_err();
    let elsewhere = elsewhere.to_string();
    let same = elsewhere.replace(&world.b.member.email, "nobody@example.org");
    assert_eq!(same, nowhere.to_string());
    test_db.close().await
}

/// Whoever may not read the list of the members is told of nobody, and can still ask for what they made themselves.
#[tokio::test]
async fn a_guest_and_a_program_for_one_space_can_say_only_who_they_are() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let guest = scope(&db, &a.guest, a.id).await?;
    let secret = a
        .space_token(&test_db, &a.member, TokenScope::Write, pages.team.id)
        .await?;
    let confined = program(&db, a, secret).await?;
    for (who, id) in [(&guest, a.guest.id), (&confined, a.member.id)] {
        assert_eq!(db.people_called(who, &said(&["me"])?).await?, [id]);
        let mut told = Vec::new();
        for word in [a.owner.email.as_str(), "owner-a", "Nobody"] {
            let refused = db.people_called(who, &said(&[word])?).await.unwrap_err();
            told.push(refused.to_string());
            assert_eq!(
                refused_as(Err::<(), _>(refused)),
                Some(ApiErrorCode::Forbidden)
            );
        }
        told.dedup();
        assert_eq!(told.len(), 1, "{told:?}");
    }
    // One that goes everywhere knows them as its owner does.
    let everywhere = token_scope(&test_db, &db, a, &a.member, TokenScope::Read).await?;
    let owner = db.people_called(&everywhere, &said(&["owner-a"])?).await?;
    assert_eq!(owner, [a.owner.id]);
    test_db.close().await
}
