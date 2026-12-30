//! The tree level by level: what is asked of it, and that nobody misses a page there.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};
use uuid::Uuid;
use zettel_api::{PageTree, TreeItem};
use zettel_ops::Operation;

use super::people::{Caller, Stage};
use super::truth::{Truth, VIEW};

/// A query, what it is about, and in which of its parameters that is. A page that is not there is refused in
/// other words than a space.
pub(super) struct Query {
    pub(super) about: Option<Uuid>,
    pub(super) named_in: &'static str,
    pub(super) text: String,
}

pub(super) fn is_asked(operation: &Operation) -> bool {
    operation.id.as_str() == "get_page_tree"
}

/// All of it from everything there is, and what is behind everything there is. The first one for each parameter is about
/// an id that nothing has.
pub(super) fn queries(truth: &Truth) -> Vec<Query> {
    let nowhere = || vec![Uuid::now_v7()];
    let pages = || truth.pages.iter().map(|page| page.id);
    let spaces = || truth.spaces.iter().map(|space| space.id);
    let mut queries = vec![Query {
        about: None,
        named_in: "nothing",
        text: "?depth=5&limit=500".to_owned(),
    }];
    let named = [
        ("page_id", nowhere().into_iter().chain(pages()).collect()),
        ("space_id", nowhere().into_iter().chain(spaces()).collect()),
        (
            "after",
            nowhere()
                .into_iter()
                .chain(pages())
                .chain(spaces())
                .collect::<Vec<_>>(),
        ),
    ];
    for (named_in, ids) in named {
        queries.extend(ids.into_iter().map(|id| Query {
            about: Some(id),
            named_in,
            text: format!("?depth=5&limit=500&{named_in}={id}"),
        }));
    }
    queries
}

/// How many items a part has here: few, so that lists are cut, and not so few that a program is told to wait.
const LIMIT: usize = 20;

/// Every page that somebody finds who asks for all parts, and on where an item says that something is missing.
async fn found(stage: &Stage, workspace: Uuid, caller: &Caller) -> Result<BTreeSet<Uuid>> {
    let mut found = BTreeSet::new();
    let mut asked = BTreeSet::new();
    let mut open = vec![String::new()];
    while let Some(about) = open.pop() {
        if !asked.insert(about.clone()) {
            continue;
        }
        let at = format!("/api/workspaces/{workspace}/page-tree?depth=5&limit={LIMIT}{about}");
        let mut after = String::new();
        loop {
            let part = caller.get(&stage.app, &format!("{at}{after}")).await?;
            let PageTree { items, next } = part.json()?;
            open.extend(incomplete(&items));
            let pages = items.iter().filter(|item| match item {
                TreeItem::Space { .. } => false,
                TreeItem::Page { .. } | TreeItem::Database { .. } => true,
            });
            found.extend(pages.map(|page| page.id().0));
            let Some(next) = next else {
                break;
            };
            after = format!("&after={}", next.0);
        }
    }
    Ok(found)
}

/// How to ask for the items that have more below them than is here.
fn incomplete(items: &[TreeItem]) -> Vec<String> {
    let mut shown: BTreeMap<Uuid, u16> = BTreeMap::new();
    let mut above: Vec<&TreeItem> = Vec::new();
    for item in items {
        above.retain(|above| above.depth() < item.depth());
        if let Some(parent) = above.last() {
            *shown.entry(parent.id().0).or_default() += 1;
        }
        above.push(item);
    }
    let missing = items.iter().filter(|item| {
        let shown = shown.get(&item.id().0).copied().unwrap_or(0);
        item.subpages().get() > shown
    });
    let ask = |item: &TreeItem| match item {
        TreeItem::Space { id, .. } => format!("&space_id={}", id.0),
        TreeItem::Page { id, .. } | TreeItem::Database { id, .. } => format!("&page_id={}", id.0),
    };
    missing.map(ask).collect()
}

/// Whether the tree leads to a page: it does not to the rows of a database that lists them, nor through them.
fn is_led_to(truth: &Truth, caller: &Caller, page: Uuid) -> bool {
    let mut at = truth.page(page);
    while let Some(page) = at {
        if truth.databases.lists(truth, caller, page.id) {
            return false;
        }
        let above = page.parent.and_then(|above| truth.page(above));
        at = above.filter(|above| truth.on_page(caller, above) >= VIEW);
    }
    true
}

/// Nobody misses a page that they can open, wherever the lists are cut. `live` are those.
pub(super) async fn is_whole(
    (stage, truth): (&Stage, &Truth),
    workspace: Uuid,
    caller: &Caller,
    live: impl Iterator<Item = Uuid>,
) -> Result<()> {
    // It is not among what the assistant may ask.
    if caller.is_assistant {
        return Ok(());
    }
    let found = found(stage, workspace, caller).await?;
    let expected: BTreeSet<_> = live
        .filter(|page| is_led_to(truth, caller, *page))
        .collect();
    ensure!(
        found == expected,
        "the levels of the tree have {found:?} and not {expected:?}"
    );
    Ok(())
}
