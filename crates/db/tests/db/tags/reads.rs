//! Who gets to see which tags, and which pages with them.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, BlockColor, PageId, PageNode, PartOf, SearchText, TagId};
use zettel_db::{DbError, Scope};
use zettel_test_support::fixtures::Tags;

use super::{ids, tagged};
use crate::support::refused_as;
use crate::tree::support::{Stage, VIEW, refusal};

async fn known(stage: &Stage, who: &Scope) -> Result<Vec<TagId>, DbError> {
    Ok(ids(&stage.db.tags(who).await?))
}

fn page_ids(pages: &[PageNode]) -> Vec<PageId> {
    pages.iter().map(|page| page.id).collect()
}

#[tokio::test]
async fn a_guest_knows_the_tags_of_the_pages_they_can_read() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let all = [tags.internal, tags.personnel, tags.read_me, tags.unused];
    assert_eq!(known(&stage, &stage.member).await?, all);
    // Members know all of them, also one that is only on a page they cannot open.
    assert_eq!(known(&stage, &stage.admin).await?, all);
    assert_eq!(known(&stage, &stage.guest).await?, [tags.read_me]);
    let team = stage.program_for(stage.pages.team.id).await?;
    assert_eq!(known(&stage, &team).await?, [tags.internal, tags.read_me]);
    let elsewhere = stage.program_for(stage.pages.private.id).await?;
    assert_eq!(known(&stage, &elsewhere).await?, []);

    // The same by itself, where what is hidden cannot be told from nothing.
    let nothing = stage
        .db
        .tagged_pages(&stage.guest, TagId::generate(), PartOf::default());
    let nothing = refusal(nothing.await);
    assert_eq!(nothing.map(|it| it.code), Some(ApiErrorCode::NotFound));
    for hidden in [tags.internal, tags.personnel, tags.unused] {
        let refused = stage
            .db
            .tagged_pages(&stage.guest, hidden, PartOf::default())
            .await;
        assert_eq!(refusal(refused), nothing);
    }
    // They lose the page, and with it the tag.
    let list = stage.pages.extended_list.0.to_string();
    let lose = "DELETE FROM access_grants WHERE access_list_id = $1::uuid";
    let page = stage
        .db
        .page_access(&stage.guest, stage.pages.extended, VIEW);
    let page = page.await?;
    let shown = stage.db.tags_on_page(&page).await?;
    assert_eq!(shown, stage.db.tags(&stage.guest).await?);
    assert_eq!(ids(&shown), [tags.read_me]);
    stage.test_db.run(lose, &[&list]).await?;
    assert_eq!(known(&stage, &stage.guest).await?, []);
    assert_eq!(stage.db.tags_on_page(&page).await?, []);
    stage.close().await
}

#[tokio::test]
async fn a_tag_is_found_by_a_part_of_its_name() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let cafe = Tags::new(&stage.test_db, &stage.world.a).await?;
    let cafe = cafe.tag("Café Meier", BlockColor::Rose, &[]).await?;
    for (who, part, expected) in [
        (&stage.member, "ME", vec![cafe, tags.read_me, tags.unused]),
        (&stage.member, "cafe\u{301}  mei", vec![cafe]),
        (&stage.member, "cafe", vec![cafe]),
        (&stage.member, "", known(&stage, &stage.member).await?),
        (&stage.member, "soup", vec![]),
        // They know of no other one.
        (&stage.guest, "me", vec![tags.read_me]),
    ] {
        let part = SearchText::try_from(part.to_owned())?;
        let found = stage.db.tags_named(who, &part).await?;
        assert_eq!(ids(&found), expected, "{part:?}");
    }
    stage.close().await
}

#[tokio::test]
async fn the_pages_with_a_tag_are_those_that_the_reader_can_see() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let pages = &stage.pages;
    for (who, tag, expected) in [
        (
            &stage.member,
            tags.read_me,
            vec![pages.child, pages.extended],
        ),
        (&stage.guest, tags.read_me, vec![pages.extended]),
        // The other one is in the trash.
        (&stage.owner, tags.internal, vec![pages.child]),
        (&stage.member, tags.personnel, vec![pages.restricted]),
        // It is on a page, and nothing says so.
        (&stage.owner, tags.personnel, vec![]),
        (&stage.owner, tags.unused, vec![]),
    ] {
        let found = stage.db.tagged_pages(who, tag, PartOf::default()).await?;
        assert_eq!((page_ids(&found.items), found.next), (expected, None));
    }
    // As the tree shows them.
    let found = stage
        .db
        .tagged_pages(&stage.guest, tags.read_me, PartOf::default());
    let tree = stage.db.tree_page(&stage.guest, PartOf::default()).await?;
    assert_eq!(found.await?.items, tree.items);
    stage.close().await
}

#[tokio::test]
async fn many_pages_with_a_tag_come_in_parts_without_gaps() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let made = stage
        .test_db
        .run(
            "WITH made AS (
               INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, trashed_at, trash_root_id)
               SELECT $1::uuid, new.id, l.space_id, 'd' || lpad(i::text, 6, '0'), l.id,
                      CASE WHEN i % 10 = 1 THEN now() END, CASE WHEN i % 10 = 1 THEN new.id END
                 FROM generate_series(1, 300) i, LATERAL (SELECT uuidv7() AS id WHERE i > 0) new,
                      access_lists l
                WHERE l.id = CASE WHEN i % 10 = 0 THEN $2::uuid ELSE $3::uuid END
               RETURNING id
             ) INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
               SELECT $1::uuid, made.id, o.property_id, o.id, o.id FROM made, property_options o
                WHERE o.id = $4::uuid",
            &[
                &stage.world.a.id.0.to_string(),
                &stage.pages.closed.list.0.to_string(),
                &stage.pages.team.list.0.to_string(),
                &tags.unused.0.to_string(),
            ],
        )
        .await?;
    assert_eq!(made, 300);
    let (mut all, mut after) = (Vec::new(), None);
    for size in [100, 100, 40] {
        let part = stage
            .db
            .tagged_pages(&stage.owner, tags.unused, PartOf::behind(after));
        let part = part.await?;
        assert_eq!(part.items.len(), size);
        assert_eq!(part.next.is_some(), size == 100);
        after = part.next;
        all.extend(page_ids(&part.items));
    }
    assert!(all.is_sorted());
    all.dedup();
    assert_eq!(all.len(), 240, "30 are in the trash, and 30 are hidden");

    // Exactly one part.
    let end = all.get(139).context("a page")?;
    let last = stage
        .db
        .tagged_pages(&stage.owner, tags.unused, PartOf::behind(Some(*end)));
    let last = last.await?;
    assert_eq!((last.items.len(), last.next), (100, None));
    let guest = stage
        .db
        .tagged_pages(&stage.guest, tags.unused, PartOf::default())
        .await;
    assert_eq!(refused_as(guest), Some(ApiErrorCode::NotFound));
    stage.close().await
}

/// For a search that names tags. What the caller may not know of is not told from what is not there.
#[tokio::test]
async fn tags_are_found_by_what_they_are_called() -> Result<()> {
    let (stage, tags) = tagged().await?;
    let made = Tags::new(&stage.test_db, &stage.world.a).await?;
    let plain = made.tag("Cafe", BlockColor::Blue, &[]).await?;
    let accent = made.tag("Café", BlockColor::Blue, &[]).await?;
    let all = stage.db.tags(&stage.member).await?;
    let name_of = |id| {
        let found = all.iter().find(|tag| tag.id == id);
        found.map(|tag| tag.name.clone()).context("no such tag")
    };
    let called = async |who: &Scope, name: &str| {
        let names = [name.to_owned().try_into()?];
        anyhow::Ok(stage.db.tags_called(who, &names).await)
    };
    let member = &stage.member;
    // Its own case and accents come first, and then whoever is alike.
    assert_eq!(called(member, "CAFE").await??, [plain]);
    assert_eq!(called(member, "café").await??, [accent]);
    let mut alike = called(member, "cafë").await??;
    alike.sort_unstable();
    let mut both = [plain, accent];
    both.sort_unstable();
    assert_eq!(alike, both);
    assert_eq!(stage.db.tags_called(member, &[]).await?, []);

    let part = called(member, "Caf").await?.unwrap_err();
    assert_eq!(part.to_string().matches("\"Caf").count(), 3, "{part}");
    let hidden = name_of(tags.internal)?;
    let refused = |name| called(&stage.guest, name);
    let (there, nowhere) = (refused(hidden.as_str()).await?, refused("Nowhere").await?);
    let [there, nowhere] = [there, nowhere].map(|it| it.unwrap_err().to_string());
    assert_eq!(there.replace(hidden.as_str(), "Nowhere"), nowhere);
    stage.close().await
}
