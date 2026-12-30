//! What a model gets of the tree: a list that is indented as people see it, in one text. As JSON every page would say the
//! same names of fields again, and a model would have to count how deep it is.

use serde_json::{Map, Value};
use zettel_api::{PageTree, SubpageCount, TreeItem};

use crate::JsonObject;
use crate::api::Api;
use crate::excerpt::MOST;
use crate::failure::Failure;
use crate::tools::Tool;

/// The tool whose answer this is.
pub(crate) const TREE: &str = "get_page_tree";

/// Its argument that says how much there may be in one answer.
const LIMIT: &str = "limit";

/// Said beside what the route says about itself.
pub(crate) const ABOUT: &str = "The answer has the list as `tree`: a line for each item, indented below what it is in, with \
    its title and then its id in brackets. `+5` behind that means that 5 more pages are directly below, which are not \
    shown: call again with this id as `page_id`, or as `space_id` if the brackets say `space`. If `next` is not null, the list \
    goes on: call again with it as `after`.";

/// For somebody who can open no space and no page.
const NOTHING: &str = "There is nothing here that this token can open.";

/// Asks for the tree, and once more for less of it if that is too long: the route knows best what to leave out, and
/// where such an answer goes on.
pub(crate) async fn read(
    tool: &Tool,
    mut arguments: JsonObject,
    api: &Api<'_>,
) -> Result<Map<String, Value>, Failure> {
    loop {
        let call = tool.call(arguments.clone(), api.caller.workspace_id.0)?;
        let PageTree { items, next } = api.get(call).await?;
        let text = written(&items);
        let Some(fewer) = fewer(text.chars().count(), items.len()) else {
            let next = next.map_or(Value::Null, |next| next.0.to_string().into());
            return Ok(Map::from_iter([
                ("tree".to_owned(), text.into()),
                ("next".to_owned(), next),
            ]));
        };
        arguments.insert(LIMIT.to_owned(), fewer.into());
    }
}

/// How many items to ask for instead, if so many with a text of this size are too much. It is always fewer, so there is
/// an end to asking. One item is never too much.
fn fewer(size: usize, items: usize) -> Option<usize> {
    let is_too_much = size > MOST && items > 1;
    is_too_much.then(|| (items * MOST / size).clamp(1, items - 1))
}

fn written(items: &[TreeItem]) -> String {
    if items.is_empty() {
        return NOTHING.to_owned();
    }
    let lines = items.iter().zip(shown_below(items));
    let lines: Vec<String> = lines.map(|(item, shown)| line(item, shown)).collect();
    lines.join("\n")
}

/// How many of the items are directly below each of them.
fn shown_below(items: &[TreeItem]) -> Vec<u16> {
    let mut shown = vec![0; items.len()];
    // What the next item can be in, with its depth: the item before it, and whatever that is in.
    let mut open: Vec<(usize, u8)> = Vec::new();
    for (at, item) in items.iter().enumerate() {
        open.retain(|(_, depth)| *depth < item.depth());
        let above = open.last().and_then(|(above, _)| shown.get_mut(*above));
        if let Some(count) = above {
            *count += 1;
        }
        open.push((at, item.depth()));
    }
    shown
}

fn line(item: &TreeItem, shown: u16) -> String {
    let indent = "  ".repeat(item.depth().into());
    let title = match item.title() {
        "" => "(no title)",
        title => title,
    };
    let detached = if item.is_detached() { "detached " } else { "" };
    let kind = match item {
        TreeItem::Space { .. } => "space ",
        TreeItem::Page { .. } => "",
        TreeItem::Database { .. } => "database ",
    };
    let id = item.id().0;
    format!(
        "{indent}{title} [{detached}{kind}{id}]{}",
        missing(item.subpages(), shown)
    )
}

/// What is below an item and not shown. Behind the highest number there is there may be more.
fn missing(subpages: SubpageCount, shown: u16) -> String {
    match subpages.get().saturating_sub(shown) {
        0 => String::new(),
        missing if subpages == SubpageCount::MAX => format!(" +{missing} or more"),
        missing => format!(" +{missing}"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zettel_api::{TokenScope, TreeItemId};

    use super::*;
    use crate::testing::{FakeApi, caller, catalog_of_the_api, run};
    use crate::tools::Tools;

    fn number(n: usize) -> String {
        format!("00000000-0000-7000-8000-{n:012}")
    }

    fn page(n: usize, title: &str, depth: u8, subpages: u16) -> Value {
        json!({ "kind": "page", "id": number(n), "title": title, "icon": null, "depth": depth,
                "subpages": subpages, "detached": false })
    }

    fn items(items: Value) -> Vec<TreeItem> {
        serde_json::from_value(items).unwrap()
    }

    #[test]
    fn a_line_says_where_a_page_is_and_what_is_missing_below_it() {
        let mut minutes = page(7, "Minutes", 0, 0);
        minutes["detached"] = true.into();
        let mut tasks = page(8, "Tasks", 0, 0);
        (tasks["detached"], tasks["kind"]) = (true.into(), "database".into());
        let tree = items(json!([
            { "kind": "space", "id": number(1), "title": "Family", "icon": "🌳", "depth": 0, "subpages": 5 },
            page(2, "Recipes [old]", 1, 2),
            page(3, "Soups", 2, 12),
            page(4, "", 2, 0),
            page(5, "Trips", 1, 1000),
            page(6, "Rome", 2, 0),
            minutes,
            tasks,
        ]));
        let expected = "\
Family [space 00000000-0000-7000-8000-000000000001] +3
  Recipes [old] [00000000-0000-7000-8000-000000000002]
    Soups [00000000-0000-7000-8000-000000000003] +12
    (no title) [00000000-0000-7000-8000-000000000004]
  Trips [00000000-0000-7000-8000-000000000005] +999 or more
    Rome [00000000-0000-7000-8000-000000000006]
Minutes [detached 00000000-0000-7000-8000-000000000007]
Tasks [detached database 00000000-0000-7000-8000-000000000008]";
        assert_eq!(written(&tree), expected);
        assert_eq!(written(&[]), NOTHING);
    }

    /// A part that is not the first one begins on the second level, without what that is in.
    #[test]
    fn a_later_part_counts_only_what_it_has() {
        let part = items(json!([
            page(1, "a", 1, 1),
            page(2, "b", 2, 0),
            page(3, "c", 1, 1)
        ]));
        assert_eq!(shown_below(&part), [1, 0, 0]);
    }

    #[test]
    fn asking_for_less_comes_to_an_end() {
        assert_eq!(fewer(MOST, 500), None);
        assert_eq!(fewer(MOST + 1, 1), None);
        assert_eq!(fewer(MOST + 1, 2), Some(1));
        assert_eq!(fewer(2 * MOST, 500), Some(250));
        for items in 2..=500 {
            let next = fewer(MOST + 1, items).unwrap();
            assert!((1..items).contains(&next), "{items}: {next}");
        }
    }

    /// A part of a list of pages with long titles, as the route answers it for this limit.
    fn long(limit: usize) -> Value {
        let pages: Vec<_> = (0..limit)
            .map(|n| page(n, &"ä".repeat(355), 0, 0))
            .collect();
        json!({ "items": pages, "next": number(limit - 1) })
    }

    #[tokio::test]
    async fn an_answer_that_is_too_long_is_asked_for_once_more() {
        let caller = caller(TokenScope::Read);
        let route = format!("GET /api/workspaces/{}/page-tree", caller.workspace_id.0);
        // Each line has 394 characters, and one more between two of them.
        let fake = FakeApi::default()
            .answers(format!("{route}?limit=500"), 200, long(500))
            .answers(format!("{route}?limit=101"), 200, long(101));
        let tools = Tools::read(&catalog_of_the_api()).unwrap();
        let asked = (TREE, json!({ "limit": 500 }));
        let answer = run(&tools, asked, &caller, &fake).await.unwrap();
        assert_eq!(fake.got().len(), 2);
        let text = answer["tree"].as_str().unwrap();
        assert_eq!(text.lines().count(), 101);
        assert!(text.chars().count() <= MOST);
        // It goes on where the shorter one ends.
        let next: TreeItemId = serde_json::from_value(answer["next"].clone()).unwrap();
        assert_eq!(next.0.to_string(), number(100));
        assert_eq!(answer.as_object().unwrap().len(), 2);
    }
}
