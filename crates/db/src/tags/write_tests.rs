//! `ensure_tags`, which takes a transaction that nothing outside this crate can open.

use anyhow::Result;
use zettel_api::ApiErrorCode;
use zettel_test_support::fixtures::Tags;

use super::*;
use crate::write::tests::{code, scope, world};

fn names(names: &[&str]) -> Result<Vec<TagName>> {
    let names = names
        .iter()
        .map(|name| TagName::try_from((*name).to_owned()));
    Ok(names.collect::<Result<_, _>>()?)
}

#[tokio::test]
async fn tags_that_are_there_are_found_and_the_others_made() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let soup = Tags::new(&test_db, &world.a).await?;
    let soup = soup.tag("Soup", BlockColor::Rose, &[]).await?;
    // In another workspace, so it is not the one that is meant.
    Tags::new(&test_db, &world.b)
        .await?
        .tag("Bread", BlockColor::Rose, &[])
        .await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let mut signals = db.signals();

    let mut tx = db.write_in(&member).await?;
    let wanted = names(&["Bread", "SOUP", "bread", "Apples"])?;
    let found = ensure_tags(&mut tx, &wanted).await?;
    assert_eq!(ensure_tags(&mut tx, &[]).await?, []);
    tx.commit().await?;
    assert_eq!(found[1], soup);
    assert_eq!(found[0], found[2], "one of them made it");
    let tags = db.tags(&member).await?;
    let shown: Vec<_> = tags.iter().map(|tag| (tag.name.as_str(), tag.id)).collect();
    assert_eq!(
        shown,
        [("Apples", found[3]), ("Bread", found[0]), ("Soup", soup)]
    );
    assert_eq!(tags[2].color, BlockColor::Rose, "it stays as it was");
    let announced = signals.try_recv()?;
    let expected = crate::Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::TagsChanged(Vec::new())],
    };
    assert_eq!(*announced, expected);

    // Nothing is new the second time.
    let mut tx = db.write_in(&member).await?;
    assert_eq!(ensure_tags(&mut tx, &wanted).await?, found);
    tx.commit().await?;
    assert!(signals.try_recv().is_err());
    let positions = "SELECT count(DISTINCT position)::text FROM property_options o
                       JOIN properties t ON t.id = o.property_id AND t.workspace_id = $1::uuid";
    let workspace = world.a.id.0.to_string();
    let positions = test_db.texts(positions, &[&workspace]).await?;
    assert_eq!(positions, [Some("3".to_owned())]);

    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let mut tx = db.write_in(&guest).await?;
    let refused = ensure_tags(&mut tx, &wanted).await.unwrap_err();
    assert_eq!(code(&refused), Some(ApiErrorCode::Forbidden));
    drop(tx);
    test_db.close().await
}

/// Nothing is left of those that would still have had a place.
#[tokio::test]
async fn as_many_tags_are_made_at_once_as_there_is_room_for() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let wanted: Vec<String> = (0..5_001).map(|number| format!("Tag {number}")).collect();
    let wanted: Vec<&str> = wanted.iter().map(String::as_str).collect();
    let wanted = names(&wanted)?;
    let mut tx = db.write_in(&member).await?;
    assert_eq!(ensure_tags(&mut tx, &wanted[..5_000]).await?.len(), 5_000);
    tx.commit().await?;
    let mut tx = db.write_in(&member).await?;
    let refused = ensure_tags(&mut tx, &wanted).await.unwrap_err();
    assert_eq!(code(&refused), Some(ApiErrorCode::Conflict));
    drop(tx);
    // They are all there already.
    let mut tx = db.write_in(&member).await?;
    assert_eq!(ensure_tags(&mut tx, &wanted[1..5_000]).await?.len(), 4_999);
    tx.commit().await?;
    assert_eq!(db.tags(&member).await?.len(), 5_000);
    test_db.close().await
}

#[test]
fn the_colour_of_a_name_stays_the_same() -> Result<()> {
    let color = |text: &str| anyhow::Ok(color_of(TagName::try_from(text.to_owned())?.as_str()));
    assert_eq!(color("Soup")?, color("SOUP")?);
    let some = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n",
    ];
    let some = some
        .map(color)
        .into_iter()
        .collect::<Result<std::collections::BTreeSet<_>>>()?;
    assert!(some.len() > 3, "{some:?}");
    Ok(())
}
