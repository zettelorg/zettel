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

/// How a client with this list gets to a tool: it is in the list, or this runs it. `nothing` is a tool that
/// nobody can call.
fn way(tool: &Tool, shown: Shown) -> &'static str {
    match (is_listed(tool, shown), finder::runner_of(tool, shown)) {
        (true, _) => "listed",
        (false, Some(Runs::OnlyReading)) => "run_read_tool",
        (false, Some(Runs::Changes)) => "run_tool",
        (false, None) => "nothing",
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
            Exposure::ByName => "by name".to_owned(),
            Exposure::Off(reason) => format!("no: {reason:?}"),
        };
        let needs = format!("{:?}", route.token);
        add(route.id.as_str(), &needs, route.effect, &reached, tool);
    }
    for tool in tools
        .all()
        .iter()
        .filter(|tool| tool.agrees_to_new_readers())
    {
        let (needs, reached) = (format!("{:?}", tool.needs()), tool.reached().to_string());
        add(tool.name(), &needs, tool.effect(), &reached, Some(tool));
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

/// The same tools as a list shows them that has them in short.
#[test]
fn every_tool_in_short_is_written_down() {
    let mut text = String::new();
    for tool in tools().all() {
        if !is_whole(tool) {
            let definition = define(tool);
            let schema = Value::Object((*definition.input_schema).clone());
            text += &written_down(definition, &schema);
        }
    }
    is_as_committed("short.txt", &text);
}

/// A route that is new adds one tool in short to the longest list, and no more than this.
const MOST_OF_ONE: usize = 1100;

/// So whoever adds a route hears that its first sentence or its plain arguments are too long, and not that there is
/// no room for it.
#[test]
fn no_tool_in_short_is_long() {
    for tool in tools().all() {
        if !is_whole(tool) {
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
/// In the usual list of an admin only those that share or delete for good are added.
#[test]
fn the_lists_stay_small() {
    // Also once every route is built: whoever writes a handler finds room for its tool.
    for tools in now_and_once_built() {
        let size = |scope, options| {
            let listed = listed(&tools, &caller(scope), options);
            serde_json::to_string(&listed).unwrap().chars().count()
        };
        // The usual tools are most of it, and are chosen one by one (`MAX_CORE`). More tokens add those that only
        // their own name reaches.
        let core = size(TokenScope::Write, CORE);
        assert!(core < 15_500, "{core}");
        let core = size(TokenScope::Full, CORE);
        assert!(core < 24_000, "{core}");
        let core = size(TokenScope::Admin, CORE);
        assert!(core < 30_000, "{core}");
        let all = size(TokenScope::Admin, ALL);
        assert!(all < 60_000, "{all}");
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

/// The list of `all` has every tool under its name but those of the areas that no list has, and each of those
/// areas is one that there will be tools about.
#[test]
fn only_the_tools_of_some_areas_are_in_no_list() {
    let [now, built] = now_and_once_built();
    for tools in [&now, &built] {
        let all = listed(tools, &caller(TokenScope::Admin), ALL);
        let all = names(&all);
        for tool in tools.all() {
            let area = tool.route().group.as_str();
            let is_away = ONLY_FOUND.contains(&area) && tool.reached() == Reached::ByFinding;
            assert_eq!(all.contains(&tool.name()), !is_away, "{}", tool.name());
        }
    }
    for area in ONLY_FOUND {
        let mut away = built
            .all()
            .iter()
            .filter(|tool| !is_listed(tool, Shown::All));
        assert!(
            away.any(|tool| tool.route().group.as_str() == area),
            "{area}"
        );
    }
}

/// The few that take full access and that the usual list leaves out: `run_tool` runs them there. None shares or
/// deletes for good, which the routes say themselves, and the list of all has each under its own name, where
/// nothing runs it. Everything else that only its own name reaches is in every list, and is run by nothing.
#[test]
fn what_is_found_with_full_access_neither_shares_nor_deletes_for_good() {
    let [now, built] = now_and_once_built();
    for name in FOUND_WITH_FULL_ACCESS {
        let tool = built.find(name).unwrap();
        assert_eq!(tool.reached(), Reached::ByName, "{name}");
        assert_eq!(tool.needs(), TokenScope::Full, "{name}");
        assert!(ONLY_FOUND.contains(&tool.route().group.as_str()), "{name}");
        assert!(
            matches!(tool.effect(), Effect::Add | Effect::Change),
            "{name}"
        );
        assert_eq!(
            (way(tool, Shown::Core), way(tool, Shown::All)),
            ("run_tool", "listed")
        );
        assert_eq!(finder::runner_of(tool, Shown::All), None, "{name}");
    }
    let admin = caller(TokenScope::Admin);
    for (tools, options) in [&now, &built]
        .into_iter()
        .flat_map(|tools| [CORE, ALL].map(|options| (tools, options)))
    {
        let listed = listed(tools, &admin, options);
        let listed = names(&listed);
        for tool in tools.all() {
            let is_grave =
                tool.reached() == Reached::ByName && !FOUND_WITH_FULL_ACCESS.contains(&tool.name());
            if is_grave || matches!(tool.effect(), Effect::Share | Effect::Destroy) {
                assert!(listed.contains(&tool.name()), "{}", tool.name());
                assert_eq!(
                    finder::runner_of(tool, options.tools),
                    None,
                    "{}",
                    tool.name()
                );
            }
        }
    }
}

/// Only its own name reaches a tool that shares, deletes for good, or changes something with a token that may do
/// more than write. `docs/mcp.md` says so in these words, and a client is asked to put each before a person.
#[test]
fn what_only_its_own_name_reaches_is_what_the_words_say() {
    for tools in now_and_once_built() {
        for tool in tools.all() {
            let is_grave = match tool.effect() {
                Effect::Share | Effect::Destroy => true,
                Effect::Add | Effect::Change => tool.needs() > TokenScope::Write,
                Effect::Read => false,
            };
            assert_eq!(
                tool.reached() == Reached::ByName,
                is_grave,
                "{}",
                tool.name()
            );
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

/// A client reads from that hint whether an answer can have text in it that nobody of the workspace wrote. Such a
/// tool says so in words too, in every list, and whatever runs it has the hint as well.
#[test]
fn a_tool_that_answers_with_text_of_strangers_says_so() {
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
            assert_eq!(is_open, is_one || runs_one, "{name}");
            let text = definition.description.unwrap_or_default();
            assert_eq!(text.contains(OF_STRANGERS), is_one, "{name}: {text}");
            open.extend(is_open.then_some(name));
        }
    }
    open.sort();
    open.dedup();
    assert_eq!(open, ["list_previews", "run_read_tool", "run_tool"]);
    for name in STRANGERS_SPEAK {
        let tool = tools.find(name).unwrap();
        assert!(tool.text().contains(OF_STRANGERS), "{name}");
        assert_eq!(tool.effect(), Effect::Read, "{name}");
    }
}

#[test]
fn hints_follow_the_effect() {
    let hint = |effect| {
        let hints = hints(effect, false, Words::OfTheWorkspace);
        (
            hints.read_only_hint,
            hints.destructive_hint,
            hints.open_world_hint,
        )
    };
    let of = |reads, may_destroy| (Some(reads), Some(may_destroy), Some(false));
    assert_eq!(hint(Effect::Read), of(true, false));
    assert_eq!(hint(Effect::Add), of(false, false));
    for effect in [Effect::Change, Effect::Share, Effect::Destroy] {
        assert_eq!(hint(effect), of(false, true), "{effect}");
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

/// The names in a list that have to ask a person each time, for this caller: a tool that only its own name
/// reaches where the list has it, and the tool that runs it where the list leaves it out.
fn asking(tools: &Tools, caller: &Caller, shown: Shown) -> Vec<String> {
    let grave = |tool: &&Tool| tool.is_for(caller) && tool.reached() == Reached::ByName;
    let through = |tool: &Tool| match way(tool, shown) {
        "listed" => tool.name().to_owned(),
        runner => runner.to_owned(),
    };
    tools.all().iter().filter(grave).map(through).collect()
}

/// An "always allow" for a tool that runs others must never cover what only its own name reaches. So whatever a
/// client is given for such a tool asks a person each time: the tool itself where the list has it, and the tool
/// that runs it where the list leaves it out. Nothing else has that mark.
#[test]
fn what_only_its_own_name_reaches_asks_a_person() {
    let asks = Some(json!({ "anthropic/requiresUserInteraction": true }));
    let mut count = 0;
    for tools in now_and_once_built() {
        for (caller, options) in callers()
            .into_iter()
            .flat_map(|caller| [CORE, ALL].map(|options| (caller.clone(), options)))
        {
            let given = asking(&tools, &caller, options.tools);
            count += given.len();
            let listed = listed(&tools, &caller, options);
            let missing = given
                .iter()
                .find(|name| !names(&listed).contains(&name.as_str()));
            assert_eq!(missing, None, "{caller:?}, {options:?}");
            for definition in listed {
                let meta = definition.meta.map(|meta| Value::Object(meta.0));
                let is_given = given.iter().any(|name| *name == definition.name);
                let expected = asks.clone().filter(|_| is_given);
                assert_eq!(
                    meta, expected,
                    "{caller:?}, {options:?}: {}",
                    definition.name
                );
            }
        }
    }
    assert!(count > 40, "{count}");
}

/// Once the two are built that the usual list leaves out: `run_tool` asks for a token that reaches them there,
/// and the list of all has each under its own name, with the mark.
#[test]
fn the_tool_that_runs_what_asks_a_person_asks_one() {
    let [_, built] = now_and_once_built();
    let has_mark = |scope, options, name: &str| {
        let listed = listed(&built, &caller(scope), options);
        let given = listed.into_iter().find(|it| it.name == name);
        given.map(|it| it.meta.is_some())
    };
    assert_eq!(has_mark(TokenScope::Write, CORE, "run_tool"), Some(false));
    assert_eq!(has_mark(TokenScope::Full, CORE, "run_tool"), Some(true));
    assert_eq!(has_mark(TokenScope::Admin, ALL, "run_tool"), Some(false));
    for name in FOUND_WITH_FULL_ACCESS {
        assert_eq!(has_mark(TokenScope::Full, CORE, name), None);
        assert_eq!(has_mark(TokenScope::Full, ALL, name), Some(true));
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

/// What the document for people says of this version is what the tools are: which areas no list has, which tools
/// above `write` the usual list leaves to `run_tool`, and that the changes it names as covered by an "always" for
/// `run_tool` are run by it. Its other sentences say the rule, which holds whatever is built. So the first handler
/// of an area that no list has is red here until the document names the area.
#[test]
fn the_document_for_people_says_what_the_lists_have() {
    let tools = tools();
    let in_no_list = tools
        .all()
        .iter()
        .filter(|tool| !is_listed(tool, Shown::All));
    let areas = in_no_list.map(|tool| tool.route().group.as_str().to_owned());
    assert_eq!(
        said_after("Areas whose tools are in no list, in this version:"),
        or_none(areas.collect())
    );
    let grave = tools.all().iter();
    let grave = grave.filter(|tool| tool.reached() == Reached::ByName);
    let left = grave.filter(|tool| !is_listed(tool, Shown::Core));
    assert_eq!(
        said_after("Of those, the usual list leaves to `run_tool`, in this version:"),
        or_none(left.map(|tool| format!("`{}`", tool.name())).collect())
    );
    let covered = said_after("covers the changes that the list leaves to it, such as");
    let covered: Vec<&str> = covered.split('`').skip(1).step_by(2).collect();
    assert!(covered.len() > 2, "{covered:?}");
    for name in covered {
        let tool = tools.find(name).unwrap();
        assert_eq!(way(tool, Shown::Core), "run_tool", "{name}");
    }
    let listed = said_after("\"ask me each time\" for the trash means that");
    assert!(listed.contains("`run_tool`"), "{listed}");
    let trash = tools.find("trash_page").unwrap();
    assert_eq!(way(trash, Shown::Core), "listed");
}
