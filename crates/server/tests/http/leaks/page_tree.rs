//! The tree level by level: what is asked of it, and that nobody misses a page there.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use uuid::Uuid;
use zettel_api::{PageTree, TreeItem, TreeItemKind};
use zettel_ops::Operation;

use super::people::{Caller, Stage};
use super::truth::Truth;

/// A query, what it is about, and in which of its parameters that is. A page that is not there is told in
/// another way than a space, and than a list that goes on.
pub(super) struct Query {
    pub(super) about: Option<Uuid>,
    pub(super) named_in: &'static str,
    pub(super) text: String,
}

pub(super) fn is_asked(operation: &Operation) -> bool {
    operation.id.as_str() == "get_page_tree"
}

/// All of it from everything there is, and what is behind the beginning of every list there is. The first one for each
/// parameter is about an id that nothing has.
pub(super) fn queries(truth: &Truth) -> Vec<Query> {
    let ids = |known: Vec<Uuid>| [vec![Uuid::now_v7()], known].concat();
    let pages = ids(truth.pages.iter().map(|page| page.id).collect());
    let spaces = ids(truth.spaces.iter().map(|space| space.id).collect());
    let mut queries = vec![Query {
        about: None,
        named_in: "nothing",
        text: "?depth=5&limit=500".to_owned(),
    }];
    let last = Uuid::now_v7();
    let mut ask = |ids: &[Uuid], named_in: &'static str, value: &dyn Fn(Uuid) -> String| {
        queries.extend(ids.iter().map(|id| Query {
            about: Some(*id),
            named_in,
            text: format!("?depth=5&limit=500&{}", value(*id)),
        }));
    };
    ask(&pages, "page_ids", &|id| format!("page_ids={id}"));
    ask(&spaces, "space_id", &|id| format!("space_id={id}"));
    ask(&pages, "after a page", &|id| format!("after=below_{id}_00"));
    ask(&spaces, "after a space", &|id| format!("after=top_{id}_00"));
    ask(&spaces, "after a detached page", &|id| {
        format!("after=detached_{id}_{}", Uuid::nil())
    });
    // Behind a place among all spaces, and among all pages in something hidden: it names nothing that anybody may not know.
    queries.extend(
        [
            format!("team_00_{last}"),
            format!("private_00_{last}"),
            format!("detached_{}", Uuid::nil()),
        ]
        .map(|place| Query {
            about: None,
            named_in: "nothing",
            text: format!("?depth=5&limit=500&after={place}"),
        }),
    );
    // Those that a caller cannot open are left out, whatever is asked for beside them.
    queries.extend(pages.chunks(100).map(|some| {
        let some: Vec<String> = some.iter().map(Uuid::to_string).collect();
        Query {
            about: None,
            named_in: "nothing",
            text: format!("?depth=5&limit=500&page_ids={}", some.join(",")),
        }
    }));
    queries
}

/// How many items a part has here: few, so that lists are cut, and not so few that a program is told to wait.
const LIMIT: usize = 20;

/// Every page that somebody finds who asks for the rest of each list, and on where an item says that something is below it
/// and nothing of that is there.
async fn found(stage: &Stage, workspace: Uuid, caller: &Caller) -> Result<BTreeSet<Uuid>> {
    let mut found = BTreeSet::new();
    let (mut open, mut pages) = (vec![String::new()], Vec::new());
    loop {
        let about = match open.pop() {
            Some(about) => about,
            None if pages.is_empty() => break,
            None => {
                let some = pages.split_off(pages.len().saturating_sub(100));
                format!("&page_ids={}", some.join(","))
            }
        };
        let at = format!("/api/workspaces/{workspace}/page-tree?depth=5&limit={LIMIT}{about}");
        let PageTree { items, next } = caller.get(&stage.app, &at).await?.json()?;
        for (item, shown) in items.iter().zip(shown_below(&items)) {
            let id = item.id().0;
            let is_open = shown || item.subpages().get() == 0;
            match item.kind() {
                TreeItemKind::Space if is_open => {}
                TreeItemKind::Space => open.push(format!("&space_id={id}")),
                TreeItemKind::Page | TreeItemKind::Database => {
                    found.insert(id);
                    pages.extend((!is_open).then(|| id.to_string()));
                }
            }
        }
        open.extend(next.map(|next| format!("&after={}", String::from(next))));
    }
    Ok(found)
}

/// Whether anything that is directly below an item is here, for each of them: that comes right behind it.
fn shown_below(items: &[TreeItem]) -> Vec<bool> {
    let next = items.iter().skip(1).map(TreeItem::depth).chain([0]);
    let shown = items
        .iter()
        .zip(next)
        .map(|(item, next)| next > item.depth());
    shown.collect()
}

/// Nobody misses a page that they can open, wherever the lists are cut, nor a row of a database. `live` are those.
pub(super) async fn is_whole(
    stage: &Stage,
    workspace: Uuid,
    caller: &Caller,
    live: impl Iterator<Item = Uuid>,
) -> Result<()> {
    // It is not among what the assistant may ask.
    if caller.is_assistant {
        return Ok(());
    }
    let found = found(stage, workspace, caller).await?;
    let expected: BTreeSet<_> = live.collect();
    ensure!(
        found == expected,
        "the levels of the tree have {found:?} and not {expected:?}"
    );
    Ok(())
}
