//! Who gets to see which tags, and which pages with them.

use anyhow::{Context as _, Result};
use zettel_api::{ApiErrorCode, PageId, PageNode, TagId};
use zettel_db::{DbError, Scope};

use super::tagged;
use crate::support::refused_as;
use crate::tree::support::{Stage, VIEW, refusal};

async fn known(stage: &Stage, who: &Scope) -> Result<Vec<TagId>, DbError> {
    let tags = stage.db.tags(who).await?;
    Ok(tags.into_iter().map(|tag| tag.id).collect())
}

fn ids(pages: &[PageNode]) -> Vec<PageId> {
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
    let nothing = stage.db.tagged_pages(&stage.guest, TagId::generate(), None);
    let nothing = refusal(nothing.await);
    assert_eq!(nothing.map(|it| it.code), Some(ApiErrorCode::NotFound));
    for hidden in [tags.internal, tags.personnel, tags.unused] {
        let refused = stage.db.tagged_pages(&stage.guest, hidden, None).await;
        assert_eq!(refusal(refused), nothing);
    }
    // They lose the page, and with it the tag.
    let list = stage.pages.extended_list.0.to_string();
    let lose = "DELETE FROM access_grants WHERE access_list_id = $1::uuid";
    let page = stage
        .db
        .page_access(&stage.guest, stage.pages.extended, VIEW);
    let page = page.await?;
    assert_eq!(stage.db.tags_on_page(&page).await?, [tags.read_me]);
    stage.test_db.run(lose, &[&list]).await?;
    assert_eq!(known(&stage, &stage.guest).await?, []);
    assert_eq!(stage.db.tags_on_page(&page).await?, []);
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
        let found = stage.db.tagged_pages(who, tag, None).await?;
        assert_eq!((ids(&found.pages), found.next), (expected, None));
    }
    // As the tree shows them.
    let found = stage.db.tagged_pages(&stage.guest, tags.read_me, None);
    let tree = stage.db.tree_page(&stage.guest, None).await?;
    assert_eq!(found.await?.pages, tree.pages);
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
        let part = stage.db.tagged_pages(&stage.owner, tags.unused, after);
        let part = part.await?;
        assert_eq!(part.pages.len(), size);
        assert_eq!(part.next.is_some(), size == 100);
        after = part.next;
        all.extend(ids(&part.pages));
    }
    assert!(all.is_sorted());
    all.dedup();
    assert_eq!(all.len(), 240, "30 are in the trash, and 30 are hidden");

    // Exactly one part.
    let end = all.get(139).context("a page")?;
    let last = stage.db.tagged_pages(&stage.owner, tags.unused, Some(*end));
    let last = last.await?;
    assert_eq!((last.pages.len(), last.next), (100, None));
    let guest = stage.db.tagged_pages(&stage.guest, tags.unused, None).await;
    assert_eq!(refused_as(guest), Some(ApiErrorCode::NotFound));
    stage.close().await
}
