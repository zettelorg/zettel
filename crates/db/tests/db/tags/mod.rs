//! Tags of a workspace, and on its pages.

mod deleted;
mod limits;
mod manage;
mod pages;
mod reads;
mod schema;
mod several;
mod speed;

use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::{Result, bail, ensure};
use tokio::sync::broadcast::Receiver;
use uuid::Uuid;
use zettel_api::{AccessListId, BlockColor, NewTag, PageId, Tag, TagEdit, TagId, TagName};
use zettel_db::{Committed, WorkspaceSignal};
use zettel_test_support::fixtures::TagWorld;

use crate::tree::support::{Stage, announced};

/// Pages with tags on them.
async fn tagged() -> Result<(Stage, TagWorld)> {
    let stage = Stage::new().await?;
    let tags = TagWorld::create(&stage.test_db, &stage.world.a, &stage.pages).await?;
    Ok((stage, tags))
}

fn ids(tags: &[Tag]) -> Vec<TagId> {
    tags.iter().map(|tag| tag.id).collect()
}

fn name(text: &str) -> Result<TagName> {
    Ok(TagName::try_from(text.to_owned())?)
}

fn new(text: &str) -> Result<NewTag> {
    Ok(NewTag {
        name: name(text)?,
        color: Some(BlockColor::Green),
    })
}

fn rename(text: &str) -> Result<TagEdit> {
    Ok(TagEdit::Rename { name: name(text)? })
}

/// The lists that go with the last change of a tag, about which nothing else was said but to whoever has changed it.
fn told_of_a_tag(signals: &mut Receiver<Arc<Committed>>) -> Result<Vec<AccessListId>> {
    let mut told = announced(signals)?;
    told.retain(|signal| !matches!(signal, WorkspaceSignal::SearchedLater(_)));
    let Some(WorkspaceSignal::TagsChanged(mut lists)) = told.pop() else {
        bail!("nothing about tags");
    };
    ensure!(told.is_empty(), "{told:?}");
    lists.sort_unstable();
    Ok(lists)
}

/// What the server does by itself after a change, for all that is written down.
async fn read_all_again(stage: &Stage) -> Result<()> {
    while stage.db.read_again_step().await? {}
    Ok(())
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
