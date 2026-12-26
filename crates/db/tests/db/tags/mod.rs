//! Tags of a workspace, and on its pages.

mod approval;
mod manage;
mod pages;
mod reads;
mod schema;
mod speed;

use std::collections::BTreeSet;

use anyhow::Result;
use uuid::Uuid;
use zettel_api::{BlockColor, NewTag, PageId, TagEdit, TagName};
use zettel_test_support::fixtures::TagWorld;

use crate::tree::support::Stage;

/// Pages with tags on them.
async fn tagged() -> Result<(Stage, TagWorld)> {
    let stage = Stage::new().await?;
    let tags = TagWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    Ok((stage, tags))
}

fn name(text: &str) -> Result<TagName> {
    Ok(TagName::try_from(text.to_owned())?)
}

fn new(text: &str) -> Result<NewTag> {
    let color = BlockColor::Green;
    Ok(NewTag {
        name: name(text)?,
        color,
    })
}

fn rename(text: &str) -> Result<TagEdit> {
    Ok(TagEdit::Rename { name: name(text)? })
}

/// Of which pages search has to read something again, since the last call. `known` has the versions then.
async fn touched(stage: &Stage, known: &mut BTreeSet<(Uuid, Uuid)>) -> Result<BTreeSet<PageId>> {
    let versions: Vec<(Uuid, Uuid)> = sqlx::query_as("SELECT id, search_version FROM pages")
        .fetch_all(stage.test_db.pool())
        .await?;
    let now = BTreeSet::from_iter(versions);
    let changed = now.difference(known).map(|(page, _)| PageId(*page));
    let changed = changed.collect();
    *known = now;
    Ok(changed)
}
