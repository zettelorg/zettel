//! What a page says about itself to whoever reads it: where it is, its tags and the pages below it. All that its reader may
//! know is there, and of the rest only that something above it is hidden.

use std::collections::BTreeSet;

use anyhow::{Result, bail, ensure};
use uuid::Uuid;
use zettel_api::{
    self as api, ApiErrorBody, ApiErrorCode, LiveOrTrashed, MarkdownBody, PathStep, Subpages,
};
use zettel_ops::Operation;

use super::people::Caller;
use super::said::is_theirs;
use super::truth::{Page, Truth, VIEW};
use crate::support::Answer;

/// From the space down. `None` for what the reader cannot open, once for several of those in a row.
fn way<'a>(truth: &'a Truth, caller: &Caller, page: &Page) -> Vec<Option<&'a str>> {
    let mut way = Vec::new();
    let mut above = page.parent.and_then(|id| truth.page(id));
    while let Some(page) = above {
        way.push((truth.on_page(caller, page) >= VIEW).then_some(page.title.as_str()));
        above = page.parent.and_then(|id| truth.page(id));
    }
    let space = truth.spaces.iter().find(|space| space.id == page.space);
    let space = space.filter(|space| truth.on_space(caller, space) >= VIEW);
    way.push(space.map(|space| space.name.as_str()));
    way.reverse();
    way.dedup_by(|next, step| next.is_none() && step.is_none());
    way
}

fn name(step: &PathStep) -> Option<&str> {
    match step {
        PathStep::Space { name } => Some(name.as_str()),
        PathStep::Page { title } => Some(title.as_str()),
        PathStep::Hidden => None,
    }
}

/// Fails if `path` is not all that the reader may know of where the page is.
fn is_there(
    (truth, _, caller): (&Truth, Uuid, &Caller),
    page: &Page,
    path: &[PathStep],
) -> Result<()> {
    let path: Vec<_> = path.iter().map(name).collect();
    let expected = way(truth, caller, page);
    ensure!(path == expected, "it is in {path:?} and not {expected:?}");
    Ok(())
}

/// Fails if `answer`, that of reading `page`, lacks something or has too much of it.
pub(super) fn all_there(
    reader @ (truth, _, caller): (&Truth, Uuid, &Caller),
    page: Uuid,
    operation: &Operation,
    answer: &Answer,
) -> Result<()> {
    let page = truth.page(page).filter(|page| is_theirs(reader, page));
    let Some(page) = page else {
        return Ok(());
    };
    match operation.id.as_str() {
        "read_page" => {}
        // Every answer that is a page has its path from the same statement.
        "get_page" => return is_there(reader, page, &answer.json::<api::Page>()?.path),
        _ => return Ok(()),
    }
    if !answer.status.is_success() {
        let ApiErrorBody { code, field, .. } = answer.error()?;
        // They can open it, and it has no such heading.
        if field.as_deref() == Some("heading") {
            return Ok(());
        }
        ensure!(code == ApiErrorCode::PageDamaged, "{answer:?}");
        return Ok(());
    }
    let read: MarkdownBody = answer.json()?;
    is_there(reader, page, &read.path)?;
    let is_trashed = match read.state {
        LiveOrTrashed::Live => false,
        LiveOrTrashed::Trashed => true,
    };
    ensure!(is_trashed == page.trash_root.is_some(), "{:?}", read.state);

    let tags: BTreeSet<_> = read.tags.iter().map(|tag| tag.as_str()).collect();
    let expected = truth.tags.iter().filter(|tag| tag.pages.contains(&page.id));
    let expected: BTreeSet<_> = expected.map(|tag| tag.name.as_str()).collect();
    ensure!(tags == expected, "it has {tags:?} and not {expected:?}");

    let below = truth.pages.iter().filter(|it| it.parent == Some(page.id));
    let below = below.filter(|it| it.trash_root.is_none() && truth.on_page(caller, it) >= VIEW);
    let below: BTreeSet<_> = below.map(|it| it.id).collect();
    let Subpages { count, pages } = read.subpages;
    let shown: BTreeSet<_> = pages.iter().map(|it| it.id.0).collect();
    if below.len() > usize::from(Subpages::MAX_SHOWN) {
        bail!("teach this test what is shown of {} pages", below.len());
    }
    ensure!(shown == below, "below it are {shown:?} and not {below:?}");
    ensure!(
        usize::from(count.get()) == below.len(),
        "{count:?} are counted"
    );
    Ok(())
}
