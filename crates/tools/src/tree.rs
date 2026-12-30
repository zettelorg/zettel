//! What a model gets of the tree: a list that is indented as people see it, in one text. As JSON every page would say the
//! same names of fields again, and a model would have to count how deep it is.

use serde_json::{Map, Value};
use zettel_api::{PageTree, SubpageCount, TreeItem, TreeItemKind, TreeLimit};

use crate::JsonObject;
use crate::api::Api;
use crate::excerpt::MOST;
use crate::failure::Failure;
use crate::tools::Tool;

/// The tool whose answer this is.
pub(crate) const TREE: &str = "get_page_tree";

/// Its argument that says how much there may be in one answer.
const LIMIT: &str = "limit";

/// Said beside what the route says about itself. A model that does only what is said here reads the whole tree: the test
/// `whoever_does_as_the_tool_says_reads_everything_in_a_few_calls` in `crates/db/tests/db/tree/crawl.rs` counts its calls.
pub(crate) const ABOUT: &str = "The answer has the list as `tree`: a line for each item, indented below what it is in, with \
    its title and then its id in the last brackets of the line. `+5` at the end means that 5 pages are directly below, and none \
    of them is shown. To read on, collect all ids with a `+` and send them together as `page_ids`, up to 100 in one call. \
    Only an id with `space` in its brackets goes alone, as `space_id`. `+5 rows` is a database: send its id only if you want \
    its rows. If `next` is not null, one list was too long: call again with it as `after`, and with nothing else that says \
    where. For everything there is, send `depth` 5 and `limit` 500 each time.";

/// For somebody who can open nothing of what they have asked for.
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
        let Some(fewer) = fewer(text.chars().count(), items.len(), limit_of(&arguments)) else {
            let next = next.map_or(Value::Null, |next| String::from(next).into());
            return Ok(Map::from_iter([
                ("tree".to_owned(), text.into()),
                ("next".to_owned(), next),
            ]));
        };
        arguments.insert(LIMIT.to_owned(), fewer.into());
    }
}

/// The most items that these arguments ask for. The route has let them in, so they have a limit that is one, or none.
fn limit_of(arguments: &JsonObject) -> usize {
    let limit = arguments.get(LIMIT).and_then(Value::as_u64);
    let limit = limit.and_then(|limit| usize::try_from(limit).ok());
    limit.unwrap_or_else(|| TreeLimit::default().get().into())
}

/// The limit to ask with instead, if so many items with a text of this size are too much. It is always less than `limit`, so
/// there is an end to asking. The pages that a model names are not counted by the limit, so they are there however long
/// their titles are.
fn fewer(size: usize, items: usize, limit: usize) -> Option<usize> {
    let is_too_much = size > MOST && limit > 1;
    is_too_much.then(|| (items.min(limit) * MOST / size).max(1))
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
    let (kind, of) = match item.kind() {
        TreeItemKind::Space => ("space ", ""),
        TreeItemKind::Page => ("", ""),
        TreeItemKind::Database => ("database ", " rows"),
    };
    let id = item.id().0;
    let below = below(item.subpages(), shown, of);
    format!("{indent}{title} [{detached}{kind}{id}]{below}")
}

/// What is said of the pages below an item that are not shown. A list of which only the beginning is there has no `+`: to ask
/// for the item once more would give the same again, and `next` goes on.
fn below(subpages: SubpageCount, shown: u16, of: &str) -> String {
    // Nobody has counted further than that.
    let more = if subpages == SubpageCount::MAX {
        " or more"
    } else {
        ""
    };
    let all = format!("{}{more}", subpages.get());
    if shown >= subpages.get() {
        String::new()
    } else if shown == 0 {
        format!(" +{all}{of}")
    } else {
        format!(" first {shown} of {all}{of}")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zettel_api::{TokenScope, TreeCursor};

    use super::*;
    use crate::testing::{FakeApi, caller, catalog_of_the_api, run};
    use crate::tools::Tools;

    fn number(n: usize) -> String {
        format!("00000000-0000-7000-8000-{n:012}")
    }

    fn page(n: usize, title: &str, depth: u8, subpages: u16) -> Value {
        json!({ "kind": "page", "id": number(n), "title": title, "icon": null, "depth": depth,
                "subpages": subpages, "detached": false, "parent_page_id": null, "space_id": number(0) })
    }

    fn detached(kind: &str, n: usize, title: &str, subpages: u16) -> Value {
        let mut item = page(n, title, 0, subpages);
        (item["kind"], item["detached"]) = (kind.into(), true.into());
        item
    }

    fn items(items: Value) -> Vec<TreeItem> {
        serde_json::from_value(items).unwrap()
    }

    #[test]
    fn a_line_says_where_a_page_is_and_what_is_below_it() {
        let tree = items(json!([
            { "kind": "space", "id": number(1), "title": "Family", "icon": "🌳", "depth": 0, "subpages": 2,
              "detached": false, "parent_page_id": null, "space_id": number(1) },
            page(2, "Recipes [old]", 1, 2),
            page(3, "Soups", 2, 12),
            page(4, "", 2, 0),
            page(5, "Trips", 1, 1000),
            detached("page", 7, "Minutes", 0),
            detached("database", 8, "Tasks", 7),
        ]));
        let expected = "\
Family [space 00000000-0000-7000-8000-000000000001]
  Recipes [old] [00000000-0000-7000-8000-000000000002]
    Soups [00000000-0000-7000-8000-000000000003] +12
    (no title) [00000000-0000-7000-8000-000000000004]
  Trips [00000000-0000-7000-8000-000000000005] +1000 or more
Minutes [detached 00000000-0000-7000-8000-000000000007]
Tasks [detached database 00000000-0000-7000-8000-000000000008] +7 rows";
        assert_eq!(written(&tree), expected);
        assert_eq!(written(&[]), NOTHING);
    }

    /// Whoever asked for it once more would get the same again.
    #[test]
    fn a_list_that_is_cut_has_no_sign_that_says_to_ask_for_its_item() {
        for (subpages, said) in [(3, "first 1 of 3"), (1000, "first 1 of 1000 or more")] {
            let cut = items(json!([page(1, "a", 0, subpages), page(2, "b", 1, 0)]));
            let expected = format!("a [{}] {said}\n  b [{}]", number(1), number(2));
            assert_eq!(written(&cut), expected);
        }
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
        assert_eq!(fewer(MOST, 500, 500), None);
        assert_eq!(fewer(MOST + 1, 101, 1), None);
        assert_eq!(fewer(MOST + 1, 2, 2), Some(1));
        assert_eq!(fewer(2 * MOST, 500, 500), Some(250));
        for limit in 2..=500 {
            // With as few as nothing but one page that was named, and as many as there can be.
            for items in [1, limit, limit + 100] {
                let next = fewer(MOST + 1, items, limit).unwrap();
                assert!((1..limit).contains(&next), "{items} of {limit}: {next}");
            }
        }
    }

    /// A part of a list of pages with long titles, as the route answers it for this limit.
    fn long(limit: usize) -> Value {
        let pages: Vec<_> = (0..limit)
            .map(|n| page(n, &"ä".repeat(355), 0, 0))
            .collect();
        json!({ "items": pages, "next": format!("detached_{}", number(limit - 1)) })
    }

    #[tokio::test]
    async fn an_answer_that_is_too_long_is_asked_for_once_more() {
        let caller = caller(TokenScope::Read);
        let route = format!("GET /api/workspaces/{}/page-tree", caller.workspace_id.0);
        // Each line has 394 characters, and one more between two of them.
        for (asked, first) in [(json!({ "limit": 500 }), 500), (json!({}), 300)] {
            let query = if first == 500 { "?limit=500" } else { "" };
            let fake = FakeApi::default()
                .answers(format!("{route}{query}"), 200, long(first))
                .answers(format!("{route}?limit=101"), 200, long(101));
            let tools = Tools::read(&catalog_of_the_api()).unwrap();
            let answer = run(&tools, (TREE, asked), &caller, &fake).await.unwrap();
            assert_eq!(fake.got().len(), 2);
            let text = answer["tree"].as_str().unwrap();
            assert_eq!(text.lines().count(), 101);
            assert!(text.chars().count() <= MOST);
            // It goes on where the shorter one ends.
            let next: TreeCursor = serde_json::from_value(answer["next"].clone()).unwrap();
            assert_eq!(String::from(next), format!("detached_{}", number(100)));
            assert_eq!(answer.as_object().unwrap().len(), 2);
        }
    }

    /// As many ids in one call as the text says.
    #[tokio::test]
    async fn several_pages_go_into_one_question() {
        let caller = caller(TokenScope::Read);
        let route = format!("GET /api/workspaces/{}/page-tree", caller.workspace_id.0);
        let ids: Vec<_> = (0..100).map(number).collect();
        let tree = json!({ "items": [page(1, "a", 0, 0)], "next": null });
        let fake =
            FakeApi::default().answers(format!("{route}?page_ids={}", ids.join(",")), 200, tree);
        let tools = Tools::read(&catalog_of_the_api()).unwrap();
        let answer = run(&tools, (TREE, json!({ "page_ids": ids })), &caller, &fake);
        let expected = format!("a [{}]", number(1));
        assert_eq!(
            answer.await.unwrap(),
            json!({ "tree": expected, "next": null })
        );
    }
}
