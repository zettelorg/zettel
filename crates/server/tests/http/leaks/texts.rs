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
/// opened any more, and beside it a link to the next page there is, of any workspace: whoever cannot see that
/// one must not read what it is called. The numbers go on after `last`, and the last one is returned.
pub(super) async fn mark(db: &TestDb, workspace: &Fixture, last: usize) -> Result<usize> {
    let bodies = Bodies::new(db, workspace).await?;
    let pages =
        "SELECT p.id || ' ' || coalesce((SELECT min(n.id::text) FROM pages n WHERE n.id > p.id),
                                                (SELECT min(n.id::text) FROM pages n))
                   FROM pages p WHERE p.workspace_id = $1::uuid ORDER BY p.id";
    let pages = db.texts(pages, &[&workspace.id.0.to_string()]).await?;
    let mut number = last;
    for pair in pages.into_iter().flatten() {
        number += 1;
        let (page, next) = pair.split_once(' ').context("no next page")?;
        let (page, next) = (PageId(page.parse()?), PageId(next.parse()?));
        bodies.mark(page, &format!("TEXT-{number}."), next).await?;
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
    UNION ALL SELECT page_id || ' ' || blocks::text FROM page_revision
    UNION ALL SELECT page_id || ' ' || id || ' ' || coalesce(title, '') FROM link_previews";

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
