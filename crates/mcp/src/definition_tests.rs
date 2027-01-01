use std::fmt::Write as _;

use serde_json::{Value, json};
use zettel_api::{SpaceId, TokenScope};
use zettel_ops::Exposure;

use super::*;
use crate::finder::Runs;
use crate::testing::{caller, catalog_of_the_api, catalog_once_all_is_built, is_as_committed};

fn tools() -> Tools {
    Tools::read(&catalog_of_the_api()).unwrap()
}

/// What there is now, and what there is once every route is built: a rule holds for both.
fn now_and_once_built() -> [Tools; 2] {
    [tools(), Tools::read(&catalog_once_all_is_built()).unwrap()]
}

/// A token of every kind that can be made.
fn callers() -> Vec<Caller> {
    let everywhere = TokenScope::ALL.iter().map(|scope| caller(*scope));
    let confined = [TokenScope::Read, TokenScope::Write].map(|scope| Caller {
        reach: Some(SpaceId::generate()),
        ..caller(scope)
    });
    everywhere.chain(confined).collect()
}

fn names(definitions: &[Definition]) -> Vec<&str> {
    definitions.iter().map(|it| it.name.as_ref()).collect()
}

const ALL: Options = Options { tools: Shown::All };
const CORE: Options = Options { tools: Shown::Core };

/// How a client with this list gets to a tool: it is in the list, or this runs it.
fn way(tool: &Tool, shown: Shown) -> &'static str {
    match (is_listed(tool, shown), finder::runner_of(tool)) {
        (true, _) => "listed",
        (false, Runs::OnlyReading) => "run_read_tool",
        (false, Runs::Everything) => "run_tool",
    }
}

/// Every route, how it is a tool, and how a client gets to it with the usual list and with the list of all.
#[test]
fn how_every_route_is_exposed_is_written_down() {
    let catalog = catalog_of_the_api();
    let tools = Tools::read(&catalog).unwrap();
    let mut lines = String::new();
    let mut add = |id: &str, needs: &str, effect: Effect, reached: &str, tool: Option<&Tool>| {
        let ways = [Shown::Core, Shown::All].map(|shown| tool.map_or("-", |tool| way(tool, shown)));
        let place = match tool {
            Some(tool) if tool.in_space() => "in a space",
            Some(_) | None => "-",
        };
        let (effect, [core, all]) = (effect.to_string(), ways);
        let line = format!("{id:32} {needs:8} {effect:8} {reached:18} {core:14} {all:14} {place}");
        writeln!(lines, "{}", line.trim_end()).unwrap();
    };
    for route in catalog.operations() {
        let tool = tools.find(route.id.as_str());
        let reached = match route.tool {
            Exposure::Core => "core".to_owned(),
            Exposure::Listed => "listed".to_owned(),
            Exposure::Off(reason) => format!("no: {reason:?}"),
        };
        let needs = format!("{:?}", route.token);
        add(route.id.as_str(), &needs, route.effect, &reached, tool);
    }
    is_as_committed("exposure.txt", &lines);
}

fn written_down(definition: Definition, schema: &Value) -> String {
    let hints = serde_json::to_string(&definition.annotations).unwrap();
    let (name, about) = (&definition.name, definition.description.unwrap_or_default());
    let mut text = format!("=== {name}\n{about}\n\n{hints}\n");
    if let Some(meta) = definition.meta {
        writeln!(text, "{}", Value::Object(meta.0)).unwrap();
    }
    writeln!(text, "{schema:#}\n").unwrap();
    text
}

/// What there is to know about each tool, as `find_tools` tells it, and the tools of this crate as an admin is
/// given them: in the usual list, and in the list of all where they are not the same there.
#[test]
fn every_definition_is_written_down() {
    let tools = tools();
    let admin = caller(TokenScope::Admin);
    let usual: Vec<_> = finder::definitions(&tools, &admin, Shown::Core).collect();
    let mut of_all: Vec<_> = finder::definitions(&tools, &admin, Shown::All).collect();
    of_all.retain(|finder| !usual.contains(finder));
    for finder in &mut of_all {
        finder.name = format!("{} (tools=all)", finder.name).into();
    }
    let finders = usual.into_iter().chain(of_all);
    let mut texts: Vec<_> = finders
        .map(|finder| {
            let schema = Value::Object((*finder.input_schema).clone());
            (finder.name.to_string(), written_down(finder, &schema))
        })
        .collect();
    texts.extend(tools.all().iter().map(|tool| {
        let mut definition = define(tool);
        definition.description = Some(tool.text().to_owned().into());
        let schema = Value::Object(tool.schema().as_ref().clone());
        (tool.name().to_owned(), written_down(definition, &schema))
    }));
    texts.sort();
    let text: String = texts.into_iter().map(|(_, text)| text).collect();
    is_as_committed("definitions.txt", &text);
}

/// The same tools as the lists show them: the usual ones, which are whole, and the others, which are in short.
#[test]
fn every_tool_of_a_list_is_written_down() {
    let [mut usual, mut short] = [String::new(), String::new()];
    for tool in tools().all() {
        let definition = define(tool);
        let schema = Value::Object((*definition.input_schema).clone());
        let text = if tool.is_core() {
            &mut usual
        } else {
            &mut short
        };
        *text += &written_down(definition, &schema);
    }
    is_as_committed("usual.txt", &usual);
    is_as_committed("short.txt", &short);
}

/// A route that is new adds one tool in short to the longest list, and no more than this.
const MOST_OF_ONE: usize = 950;

/// So whoever adds a route hears that its first sentence or its plain arguments are too long, and not that there is
/// no room for it.
#[test]
fn no_tool_in_short_is_long() {
    for tool in tools().all() {
        // What is only found is in no list, and is told whole to whoever looks for it.
        if !tool.is_core() && !is_only_found(tool) {
            let size = serde_json::to_string(&define(tool)).unwrap();
            let size = size.chars().count();
            assert!(size <= MOST_OF_ONE, "{}: {size}", tool.name());
        }
    }
}

/// `tools/list`, for every kind of token and both options.
#[test]
fn every_list_is_written_down() {
    let tools = tools();
    let mut text = String::new();
    for (place, reach) in [
        ("a space", Some(SpaceId::generate())),
        ("the workspace", None),
    ] {
        for scope in TokenScope::ALL {
            let caller = Caller {
                reach,
                ..caller(*scope)
            };
            // No such token can be made.
            if reach.is_some() && *scope > TokenScope::Write {
                continue;
            }
            for (option, options) in [("core", CORE), ("all", ALL)] {
                let listed = listed(&tools, &caller, options);
                let size = serde_json::to_string(&listed).unwrap().chars().count();
                let (scope, count) = (scope.as_str(), listed.len());
                writeln!(
                    text,
                    "=== {scope}, {place}, tools={option}: {count} tools, {size} characters"
                )
                .unwrap();
                writeln!(text, "{}\n", names(&listed).join("\n")).unwrap();
            }
        }
    }
    is_as_committed("lists.txt", &text);
}

/// Every token that lists them pays for it in each conversation.
///
/// When the longest list is full, there are too many tools to choose from, however short each is. Then those that
/// hardly anybody needs leave the list of `all` and are found and run as those of `core` are: `ONLY_FOUND` names what
/// they are about. Do not cut a description for it.
#[test]
fn the_lists_stay_small() {
    // Also once every route is built: whoever writes a handler finds room for its tool.
    for tools in now_and_once_built() {
        let size = |scope, options| {
            let listed = listed(&tools, &caller(scope), options);
            serde_json::to_string(&listed).unwrap().chars().count()
        };
        // They are chosen one by one (`MAX_CORE`). A token that may do more than write shares a page as well.
        let core = size(TokenScope::Write, CORE);
        assert!(core < 15_500, "{core}");
        for scope in [TokenScope::Full, TokenScope::Admin] {
            let core = size(scope, CORE);
            assert!(core < 16_700, "{core}");
        }
        let all = size(TokenScope::Admin, ALL);
        assert!(all < 38_000, "{all}");
    }
}

/// Whichever list a token asks for, nothing that it may use is out of its reach: a tool is in the list under its
/// name, or the list has what finds it and what runs it.
#[test]
fn whatever_a_list_lacks_can_be_run_from_it() {
    for tools in now_and_once_built() {
        for (caller, options) in callers()
            .into_iter()
            .flat_map(|caller| [CORE, ALL].map(|options| (caller.clone(), options)))
        {
            let listed = listed(&tools, &caller, options);
            let listed = names(&listed);
            for tool in tools.all().iter().filter(|tool| tool.is_for(&caller)) {
                let way = way(tool, options.tools);
                let is_there = match way {
                    "listed" => listed.contains(&tool.name()),
                    runner => listed.contains(&"find_tools") && listed.contains(&runner),
                };
                assert!(
                    is_there,
                    "{caller:?}, {options:?}: {} by {way}",
                    tool.name()
                );
            }
        }
    }
}

/// The list of `all` has every tool under its name but those that are only found, and each area and each tool that is
/// named there is one that there is, or will be.
#[test]
fn only_what_is_named_is_in_no_list() {
    let [now, built] = now_and_once_built();
    for tools in [&now, &built] {
        let all = listed(tools, &caller(TokenScope::Admin), ALL);
        let all = names(&all);
        for tool in tools.all() {
            assert_eq!(
                all.contains(&tool.name()),
                !is_only_found(tool),
                "{}",
                tool.name()
            );
        }
    }
    for area in ONLY_FOUND {
        let mut all = built.all().iter();
        assert!(
            all.any(|tool| tool.route().group.as_str() == area),
            "{area}"
        );
    }
    for name in ONLY_FOUND_ALONE {
        assert!(built.find(name).is_some_and(is_only_found), "{name}");
    }
}

/// What a client has at first is the same few tools for everybody, as far as their token goes: with one that only reads those
/// that read, and with one that shares the one that shares a page.
#[test]
fn the_usual_list_has_the_tools_of_every_day() {
    let tools = tools();
    let reads = [
        "find_tools",
        "get_page_tree",
        "list_threads",
        "read_page",
        "run_read_tool",
        "search_pages",
    ];
    let writes = [
        "add_comment",
        "change_page",
        "create_page",
        "move_pages",
        "restore_pages",
        "restore_version",
        "run_tool",
        "tag_pages",
        "trash_pages",
        "upload_file",
        "write_page",
    ];
    for caller in callers() {
        let mut expected = reads.to_vec();
        if caller.scope() >= TokenScope::Write {
            expected.extend(writes);
        }
        if caller.scope() >= TokenScope::Full {
            expected.push("set_page_access");
        }
        expected.sort_unstable();
        assert_eq!(
            names(&listed(&tools, &caller, CORE)),
            expected,
            "{caller:?}"
        );
    }
}

/// Some tools say that a client is to have them from the start. That is all that any of them says beside the protocol: no
/// client is told to ask a person, because whoever made the token has said what it may do.
#[test]
fn a_definition_says_only_that_it_is_to_be_there_from_the_start() {
    for tools in now_and_once_built() {
        for (caller, options) in callers()
            .into_iter()
            .flat_map(|caller| [CORE, ALL].map(|options| (caller.clone(), options)))
        {
            for definition in listed(&tools, &caller, options) {
                let name = definition.name.as_ref();
                let mark = json!({ ALWAYS_LOAD: true });
                let expected = ALWAYS_THERE.contains(&name).then_some(mark);
                let said = definition.meta.map(|meta| Value::Object(meta.0));
                assert_eq!(said, expected, "{name}");
            }
        }
        for name in ALWAYS_THERE {
            assert!(tools.find(name).is_some_and(Tool::is_core), "{name}");
        }
    }
}

/// Nobody is offered what does nothing yet: a route that is not built is no tool, in no list, found by no words
/// and run by nothing. Without its mark it would be one.
#[test]
fn a_route_that_is_not_built_is_no_tool() {
    let catalog = catalog_of_the_api();
    let [now, built] = now_and_once_built();
    let admin = caller(TokenScope::Admin);
    for route in catalog.operations().iter().filter(|it| !it.is_built) {
        let name = route.id.as_str();
        assert_eq!(route.tool, Exposure::Off(zettel_ops::Reason::NotBuilt));
        assert!(now.find(name).is_none(), "{name}");
        for options in [CORE, ALL] {
            let listed = listed(&now, &admin, options);
            assert!(!names(&listed).contains(&name), "{name}");
        }
    }
    let stubs = catalog.operations().iter().filter(|it| !it.is_built);
    assert_eq!(built.all().len() > now.all().len(), stubs.count() > 0);
}

/// A client reads from that hint whether a tool goes further than this server: whether an answer can have text in it that
/// nobody of the workspace wrote, which such a tool says in words too, in every list, or whether a call can have this server
/// ask an address that the model chooses. Whatever runs such a tool has the hint as well.
#[test]
fn a_tool_that_goes_further_than_this_server_says_so() {
    let tools = tools();
    let admin = caller(TokenScope::Admin);
    let mut open = Vec::new();
    for options in [CORE, ALL] {
        for definition in listed(&tools, &admin, options) {
            let hints = definition.annotations.unwrap();
            let name = definition.name.to_string();
            let is_open = hints.open_world_hint == Some(true);
            let is_one = STRANGERS_SPEAK.contains(&name.as_str());
            let runs_one = ["run_read_tool", "run_tool"].contains(&name.as_str());
            let asks = tools.find(&name).is_some_and(Tool::asks_the_web);
            assert_eq!(is_open, is_one || runs_one || asks, "{name}");
            let text = definition.description.unwrap_or_default();
            assert_eq!(text.contains(OF_STRANGERS), is_one, "{name}: {text}");
            open.extend(is_open.then_some(name));
        }
    }
    open.sort();
    open.dedup();
    // The one tool that answers with words of others is in no list.
    let (ask, run) = (
        ["create_page", "upload_file", "write_page"],
        ["run_read_tool", "run_tool"],
    );
    let expected = [ask.as_slice(), &run].concat();
    let is_expected = |name: &String| expected.contains(&name.as_str());
    assert!(open.iter().all(is_expected), "{open:?}");
    assert_eq!(open.len(), expected.len(), "{open:?}");
    for name in STRANGERS_SPEAK {
        let tool = tools.find(name).unwrap();
        assert!(tool.text().contains(OF_STRANGERS), "{name}");
        let short = define(tool);
        assert!(short.description.unwrap().contains(OF_STRANGERS), "{name}");
        assert_eq!(short.annotations.unwrap().open_world_hint, Some(true));
        assert_eq!(tool.effect(), Effect::Read, "{name}");
    }
}

#[test]
fn hints_follow_the_effect() {
    let hint = |effect| {
        let hints = hints(effect, false, World::Closed);
        (
            hints.read_only_hint,
            hints.destructive_hint,
            hints.open_world_hint,
        )
    };
    let of = |reads, may_destroy| (Some(reads), may_destroy, Some(false));
    assert_eq!(hint(Effect::Read), of(true, None));
    assert_eq!(hint(Effect::Add), of(false, Some(false)));
    for effect in [Effect::Change, Effect::Share, Effect::Destroy] {
        // The protocol takes it for one that can destroy.
        assert_eq!(hint(effect), of(false, None), "{effect}");
    }
    let tools = tools();
    let is_repeatable = |name: &str| {
        let hints = define(tools.find(name).unwrap()).annotations;
        hints.unwrap().idempotent_hint == Some(true)
    };
    for (name, expected) in [
        ("set_page_access", true),
        ("delete_page", true),
        ("create_page", false),
        ("change_page", false),
        // An `append` that a client sends again is there two times.
        ("write_page", false),
        ("write_page_blocks", false),
    ] {
        assert_eq!(is_repeatable(name), expected, "{name}");
    }
}

#[test]
fn a_token_for_a_space_is_offered_only_what_goes_there() {
    let tools = tools();
    let confined = Caller {
        reach: Some(SpaceId::generate()),
        ..caller(TokenScope::Write)
    };
    let listed = listed(&tools, &confined, ALL);
    let listed = names(&listed);
    assert!(listed.contains(&"create_page") && !listed.contains(&"list_members"));
    assert!(listed.is_sorted(), "{listed:?}");
}

/// What follows `sentence` in `docs/mcp.md`, up to the full stop.
fn said_after(sentence: &str) -> String {
    let document = include_str!("../../../docs/mcp.md");
    let document = document.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((_, after)) = document.split_once(sentence) else {
        panic!("docs/mcp.md no longer says: {sentence}");
    };
    let said = after.split('.').next().unwrap_or_default();
    said.trim().to_owned()
}

fn or_none(mut names: Vec<String>) -> String {
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        return "none".to_owned();
    }
    names.join(", ")
}

/// What the document for people says of this version is what the tools are: which areas no list has. So the first
/// handler of such an area is red here until the document names the area.
#[test]
fn the_document_for_people_says_what_the_lists_have() {
    let tools = tools();
    let in_no_list = tools
        .all()
        .iter()
        .filter(|tool| !is_listed(tool, Shown::All));
    let (alone, areas): (Vec<_>, Vec<_>) =
        in_no_list.partition(|tool| ONLY_FOUND_ALONE.contains(&tool.name()));
    let areas = areas
        .iter()
        .map(|tool| tool.route().group.as_str().to_owned());
    assert_eq!(
        said_after("Areas whose tools are in no list, in this version:"),
        or_none(areas.collect())
    );
    let alone = alone.iter().map(|tool| format!("`{}`", tool.name()));
    assert_eq!(
        said_after("Single tools that are in no list:"),
        or_none(alone.collect())
    );
}
