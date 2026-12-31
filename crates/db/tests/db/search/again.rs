//! What search has to read again, and nobody waits for.

use anyhow::{Context as _, Result};
use zettel_api::{TagEdit, TagName};
use zettel_db::{Committed, WorkspaceSignal};
use zettel_test_support::fixtures::Tags;

use super::Library;

const LEFT: &str = "SELECT cardinality(pages)::text FROM search_again ORDER BY id";

/// However many pages a tag is on: each step takes a thousand of them, and what a server leaves the next one finds.
#[tokio::test]
async fn very_many_pages_are_read_again_a_thousand_at_a_time() -> Result<()> {
    let library = Library::new().await?;
    let (stage, a) = (&library.stage, &library.stage.world.a);
    let (db, test_db) = (&stage.db, &stage.test_db);
    let tags = Tags::new(test_db, a).await?;
    let tag = tags
        .tag("Common", zettel_api::BlockColor::Blue, &[])
        .await?;
    test_db
        .run(
            "WITH made AS (
               INSERT INTO pages (workspace_id, id, space_id, position, access_list_id)
               SELECT $1::uuid, uuidv7(), $2::uuid, 'd' || lpad(i::text, 6, '0'), $3::uuid
                 FROM generate_series(1, 2500) i RETURNING id
             ) INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
               SELECT $1::uuid, made.id, o.property_id, o.id, o.id
                 FROM made, property_options o WHERE o.id = $4::uuid",
            &[
                &a.id.0.to_string(),
                &stage.pages.team.id.0.to_string(),
                &stage.pages.team.list.0.to_string(),
                &tag.0.to_string(),
            ],
        )
        .await?;
    let name = TagName::try_from("Frequent".to_owned())?;
    db.edit_tag(&stage.owner, tag, &TagEdit::Rename { name })
        .await?;
    let left = async || {
        let left = test_db.texts(LEFT, &[]).await?;
        anyhow::Ok(left.into_iter().flatten().collect::<Vec<_>>())
    };
    assert_eq!(left().await?, ["1000", "1000", "500"]);
    let mut signals = db.signals();
    assert!(db.read_again_step().await?);
    let told = signals.try_recv()?;
    let Committed::Workspace { signals: told, .. } = &*told else {
        anyhow::bail!("{told:?}");
    };
    let [WorkspaceSignal::SearchedAnew(pages)] = told.as_slice() else {
        anyhow::bail!("{told:?}");
    };
    assert_eq!((pages.len(), left().await?.len()), (1000, 2));
    // Another server goes on.
    let next = zettel_db::Db::from_pool(test_db.pool().clone());
    assert!(next.read_again_step().await? && next.read_again_step().await?);
    assert!(!next.read_again_step().await?);
    let first = pages.first().context("no page")?;
    assert!(db.pages_to_index(a.id, &[*first], 100).await?.pages[0].tags[0].1 == "Frequent");
    library.stage.close().await
}
