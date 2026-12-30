//! What is asked for a reader in the middle of a change of several pages.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, MovePages, NewPlace, PageDraft, PageId, PagesMove, PagesRestore,
    PagesTagging, ParentRef, SeveralPages, TagName, TagPages,
};
use zettel_db::Scope;

use super::Round;
use super::asked::new_page;
use super::filled::{Filled, below};

/// A name that `filled.sql` gives a tag: the first is on every third page.
fn label(n: u32) -> Result<TagName> {
    Ok(TagName::try_from(format!("Label {n}"))?)
}

/// Where `pages` go in a request: to the end of `parent`, or directly after one of the pages there.
fn put(pages: &[PageId], parent: Option<ParentRef>, after: Option<PageId>) -> MovePages {
    let (parent_page_id, space_id) = match parent {
        Some(ParentRef::Page { page_id }) => (Some(page_id), None),
        Some(ParentRef::Space { space_id }) => (None, Some(space_id)),
        None => (None, None),
    };
    MovePages {
        page_ids: pages.to_vec(),
        parent_page_id,
        space_id,
        before_page_id: None,
        after_page_id: after,
        position: None,
        access_change: AccessChangeConsent::Accept,
    }
}

pub(super) async fn changes(
    round: &mut Round,
    filled: &Filled,
    (who, scope): (&str, &Scope),
) -> Result<()> {
    let db = round.db().clone();
    let team = filled.pages.team;
    let mut pages = Vec::new();
    for _ in 0..3 {
        let new = PageDraft {
            tags: vec![label(1)?],
            ..new_page(NewPlace::last_in(team.top()))?
        };
        let made = db.create_page_with(scope, &new, None);
        let made = round.ask((who, "a page with a tag"), made).await?;
        pages.push(made.context("they see that tag")?.page.node.id);
    }
    let tagging = PagesTagging::try_from(TagPages {
        page_ids: pages.clone(),
        add: vec![label(4)?],
        remove: vec![label(1)?],
    })?;
    round
        .ask((who, "tags of several"), db.tag_pages(scope, &tagging))
        .await?;
    for (what, parent, after) in [
        ("several into a page", Some(below(filled.pages.root)), None),
        (
            "several into another space",
            Some(filled.pages.empty.top()),
            None,
        ),
        ("several beside a page", None, Some(filled.sheet(150)?)),
        ("several back", Some(team.top()), None),
    ] {
        let to = PagesMove::try_from(put(&pages, parent, after))?;
        round.ask((who, what), db.move_pages(scope, &to)).await?;
    }
    let several = SeveralPages::try_from(pages.clone())?;
    for (what, parent) in [
        ("several out of the trash", None),
        (
            "several out of the trash to a page",
            Some(below(filled.pages.root)),
        ),
    ] {
        round
            .ask(
                (who, "several into the trash"),
                db.trash_pages(scope, &several),
            )
            .await?;
        let to = PagesRestore::try_from(put(&pages, parent, None))?;
        round.ask((who, what), db.restore_pages(scope, &to)).await?;
    }
    Ok(())
}
