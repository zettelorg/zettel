//! What a model gets of the tree: a list that is indented as people see it, in one text. As JSON every page would say the
//! same names of fields again, and a model would have to count how deep it is.

use serde_json::{Map, Value};
use uuid::Uuid;
use zettel_api::{IdText, PageTree, SubpageCount, TreeItem, TreeItemKind, TreeLimit};

use crate::JsonObject;
use crate::api::Api;
use crate::excerpt::MOST;
use crate::failure::Failure;
use crate::tool_call::ToolCall;
use crate::tools::Tool;

/// The tool whose answer this is.
pub(crate) const TREE: &str = "get_page_tree";

/// Its argument that says how much there may be in one answer.
const LIMIT: &str = "limit";

/// The pages that it is asked about, and where a later part of an answer begins.
const PAGES: &str = "page_ids";
const AFTER: &str = "after";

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
    (api, by): (&Api<'_>, &ToolCall),
) -> Result<Map<String, Value>, Failure> {
    let named = named(&arguments);
    loop {
        let call = tool.call(arguments.clone(), api.caller.workspace_id.0)?;
        let PageTree { items, next } = api.get(&call, by).await?;
        let text = Text::of(&items, &named);
        let Some(fewer) = text.fewer(limit_of(&arguments)) else {
            let next = next.map_or(Value::Null, |next| String::from(next).into());
            return Ok(Map::from_iter([
                ("tree".to_owned(), text.lines.join("\n").into()),
                ("next".to_owned(), next),
            ]));
        };
        arguments.insert(LIMIT.to_owned(), fewer.into());
    }
}

/// The pages that these arguments ask about by their ids. None for a later part of an answer, which has only the one list that
/// was too long.
fn named(arguments: &JsonObject) -> Vec<Uuid> {
    let is_given = |name: &str| arguments.get(name).is_some_and(|value| !value.is_null());
    if is_given(AFTER) {
        return Vec::new();
    }
    let ids = arguments.get(PAGES).and_then(Value::as_array);
    let ids = ids.into_iter().flatten().filter_map(Value::as_str);
    ids.filter_map(|id| IdText::IdOrAddress.read(id)).collect()
}

/// The most items that these arguments ask for. The route has let them in, so they have a limit that is one, or none.
fn limit_of(arguments: &JsonObject) -> usize {
    let limit = arguments.get(LIMIT).and_then(Value::as_u64);
    let limit = limit.and_then(|limit| usize::try_from(limit).ok());
    limit.unwrap_or_else(|| TreeLimit::default().get().into())
}

/// The lines of an answer, and how long they are in characters, each with the end of its line.
#[derive(Debug, PartialEq)]
struct Text {
    lines: Vec<String>,
    /// Those of the pages that were named, which are there whatever the limit is.
    named: usize,
    others: usize,
    /// How many the others are.
    count: usize,
}

impl Text {
    fn of(items: &[TreeItem], named: &[Uuid]) -> Self {
        let mut text = Self {
            lines: Vec::new(),
            named: 0,
            others: 0,
            count: 0,
        };
        for (item, shown) in items.iter().zip(shown_below(items)) {
            let line = line(item, shown);
            let size = line.chars().count() + 1;
            if item.depth() == 0 && !named.is_empty() {
                text.named += size;
            } else {
                text.others += size;
                text.count += 1;
            }
            text.lines.push(line);
        }
        let is_there = |id: &&Uuid| items.iter().any(|item| item.id().0 == **id);
        let missing: Vec<_> = named.iter().filter(|id| !is_there(id)).collect();
        if !missing.is_empty() {
            let line = not_found(&missing);
            text.named += line.chars().count() + 1;
            text.lines.push(line);
        }
        if text.lines.is_empty() {
            text.lines.push(NOTHING.to_owned());
        }
        text
    }

    /// The limit to ask with instead, if this is too long. It is always less than `limit`, so there is an end to asking.
    fn fewer(&self, limit: usize) -> Option<usize> {
        let is_too_much = self.named + self.others > MOST && limit > 1;
        let room = MOST.saturating_sub(self.named);
        is_too_much.then(|| (self.count * room / self.others.max(1)).clamp(1, limit - 1))
    }
}

/// Said of the ids that were asked about and are not there. A hidden page and one that never was are the same here.
fn not_found(ids: &[&Uuid]) -> String {
    let ids: Vec<_> = ids.iter().map(ToString::to_string).collect();
    format!(
        "Not found as pages: {}. They are in the trash, hidden, or no pages: a space goes in `space_id`.",
        ids.join(", ")
    )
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
                "subpages": subpages, "detached": false, "parent_page_id": null, "space_id": number(0),
                "in_space_id": number(0) })
    }

    fn detached(kind: &str, n: usize, title: &str, subpages: u16) -> Value {
        let mut item = page(n, title, 0, subpages);
        (item["kind"], item["detached"], item["space_id"]) =
            (kind.into(), true.into(), Value::Null);
        item
    }

    fn written(items: &[TreeItem]) -> String {
        Text::of(items, &[]).lines.join("\n")
    }

    fn items(items: Value) -> Vec<TreeItem> {
        serde_json::from_value(items).unwrap()
    }

    #[test]
    fn a_line_says_where_a_page_is_and_what_is_below_it() {
        let tree = items(json!([
            { "kind": "space", "id": number(1), "title": "Family", "icon": "🌳", "depth": 0, "subpages": 2,
              "detached": false, "parent_page_id": null, "space_id": null, "in_space_id": null },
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

    /// It would look for them as if they were empty, or miss a whole space.
    #[test]
    fn ids_that_are_not_there_are_named() {
        let tree = items(json!([page(1, "a", 0, 0)]));
        let ids = [1, 2, 3].map(|n| Uuid::parse_str(&number(n)).unwrap());
        let text = Text::of(&tree, &ids).lines;
        assert_eq!(text.len(), 2);
        let missing = format!("Not found as pages: {}, {}. ", number(2), number(3));
        assert!(text[1].starts_with(&missing), "{text:?}");
        // A later part has only the list that was too long.
        let later = json!({ "page_ids": [number(1)], "after": "x" });
        assert!(named(later.as_object().unwrap()).is_empty());
        let first = json!({ "page_ids": [number(1)], "after": null });
        assert_eq!(named(first.as_object().unwrap()), [ids[0]]);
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
        let text = |named, others, count| Text {
            lines: Vec::new(),
            named,
            others,
            count,
        };
        assert_eq!(text(0, MOST, 500).fewer(500), None);
        assert_eq!(text(0, MOST + 1, 101).fewer(1), None);
        assert_eq!(text(0, MOST + 1, 2).fewer(2), Some(1));
        assert_eq!(text(0, 2 * MOST, 500).fewer(500), Some(250));
        // What is named stays, so the others have only the rest of the room, and are asked for once.
        assert_eq!(text(MOST / 2, MOST, 500).fewer(500), Some(250));
        assert_eq!(text(2 * MOST, 0, 0).fewer(500), Some(1));
        for limit in 2..=500 {
            for (named, count) in [(0, 1), (MOST, limit), (MOST / 3, limit)] {
                let next = text(named, MOST + 1, count).fewer(limit).unwrap();
                assert!((1..limit).contains(&next), "{count} of {limit}: {next}");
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
        let there: Vec<_> = (0..100).map(|n| page(n, "a", 0, 0)).collect();
        let tree = json!({ "items": there, "next": null });
        let fake =
            FakeApi::default().answers(format!("{route}?page_ids={}", ids.join(",")), 200, tree);
        let tools = Tools::read(&catalog_of_the_api()).unwrap();
        let answer = run(&tools, (TREE, json!({ "page_ids": ids })), &caller, &fake);
        let expected: Vec<_> = (0..100).map(|n| format!("a [{}]", number(n))).collect();
        assert_eq!(
            answer.await.unwrap(),
            json!({ "tree": expected.join("\n"), "next": null })
        );
    }
}
