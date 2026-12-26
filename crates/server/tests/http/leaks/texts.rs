//! What stands on pages: a word on each that is on no other, and who may have read it.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::PageId;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Bodies, Fixture};

use super::reads::ids_in;
use super::truth::{Known, marks};

/// Puts `TEXT-<number>.` on every page of a workspace, also on those in the trash and those that cannot be
/// opened any more. The numbers go on after `last`, and the last one is returned.
pub(super) async fn mark(db: &TestDb, workspace: &Fixture, last: usize) -> Result<usize> {
    let bodies = Bodies::new(db, workspace).await?;
    let pages = "SELECT id::text FROM pages WHERE workspace_id = $1::uuid ORDER BY id";
    let pages = db.texts(pages, &[&workspace.id.0.to_string()]).await?;
    let mut number = last;
    for page in pages.into_iter().flatten() {
        number += 1;
        let line = format!("TEXT-{number}.");
        bodies.mark(PageId(page.parse()?), &line).await?;
    }
    Ok(number)
}

/// Everything that is stored of the text of a page, with the page before it. A document keeps words and ids as
/// they are, between other bytes, and what was deleted from it for a while.
const TEXTS: &str = "
    SELECT page_id || ' ' || encode(snapshot, 'escape') FROM page_doc
    UNION ALL SELECT page_id || ' ' || encode(data, 'escape') FROM page_doc_update
    UNION ALL SELECT page_id || ' ' || encode(text, 'escape') FROM page_doc_unseen
    UNION ALL SELECT page_id || ' ' || blocks::text FROM page_projection
    UNION ALL SELECT page_id || ' ' || blocks::text FROM page_revision";

pub(super) async fn read(db: &TestDb) -> Result<BTreeMap<Uuid, Known>> {
    let mut texts: BTreeMap<Uuid, Known> = BTreeMap::new();
    for row in db.texts(TEXTS, &[]).await?.into_iter().flatten() {
        let (page, text) = row.split_once(' ').context("no page")?;
        let known = texts.entry(page.parse()?).or_default();
        known.marks.extend(marks(text));
        known.ids.extend(ids_in(text));
    }
    // An open page that is saved for the first time has no words yet, and is the same as before.
    texts.retain(|_, known| *known != Known::default());
    Ok(texts)
}
