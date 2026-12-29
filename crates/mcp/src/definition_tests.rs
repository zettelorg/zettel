use std::fmt::Write as _;

use serde_json::{Value, json};
use zettel_api::{SpaceId, TokenScope};
use zettel_ops::Exposure;

use super::*;
use crate::testing::{caller, catalog_of_the_api, is_as_committed};

fn tools() -> Tools {
    Tools::read(&catalog_of_the_api()).unwrap()
}

fn names(definitions: &[Definition]) -> Vec<&str> {
    definitions.iter().map(|it| it.name.as_ref()).collect()
}

const ALL: Options = Options { tools: Shown::All };
const CORE: Options = Options { tools: Shown::Core };

/// Every route, and how a client gets to it.
#[test]
fn how_every_route_is_exposed_is_written_down() {
    let catalog = catalog_of_the_api();
    let tools = Tools::read(&catalog).unwrap();
    let mut lines = String::new();
    let mut add = |id: &str, needs: &str, effect: Effect, reached: &str, in_space: bool| {
        let place = if in_space { "in a space" } else { "-" };
        let effect = effect.to_string();
        writeln!(lines, "{id:32} {needs:8} {effect:8} {reached:18} {place}").unwrap();
    };
    for route in catalog.operations() {
        let tool = tools.find(route.id.as_str());
        let reached = match route.tool {
            // What the route says of itself, but for the tools that this crate keeps out of every list.
            Exposure::Core | Exposure::Listed | Exposure::ByName
                if tool.is_some_and(is_only_found) =>
            {
                "only found".to_owned()
            }
            Exposure::Core => "core".to_owned(),
            Exposure::Listed => "listed".to_owned(),
            Exposure::ByName => "by name".to_owned(),
            Exposure::Off(reason) => format!("no: {reason:?}"),
        };
        let needs = format!("{:?}", route.token);
        add(
            route.id.as_str(),
            &needs,
            route.effect,
            &reached,
            route.in_space,
        );
    }
    for tool in tools
        .all()
        .iter()
        .filter(|tool| tool.agrees_to_new_readers())
    {
        let (needs, reached) = (format!("{:?}", tool.needs()), tool.reached().to_string());
        add(
            tool.name(),
            &needs,
            tool.effect(),
            &reached,
            tool.in_space(),
        );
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

/// What there is to know about each tool, as `find_tools` tells it, and the tools of this crate.
#[test]
fn every_definition_is_written_down() {
    let tools = tools();
    let mut texts: Vec<_> = finder::definitions(&tools, &caller(TokenScope::Admin), Shown::Core)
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
    let tools = tools();
    let size = |scope, options| {
        let listed = listed(&tools, &caller(scope), options);
        serde_json::to_string(&listed).unwrap().chars().count()
    };
    // The usual tools are most of it, and are chosen one by one (`MAX_CORE`). More tokens add those that only their
    // own name reaches.
    let core = size(TokenScope::Write, CORE);
    assert!(core < 15_500, "{core}");
    let core = size(TokenScope::Full, CORE);
    assert!(core < 24_000, "{core}");
    let core = size(TokenScope::Admin, CORE);
    assert!(core < 30_000, "{core}");
    let all = size(TokenScope::Admin, ALL);
    assert!(all < 60_000, "{all}");
}

/// Whichever list a token asks for, nothing that it may use is out of its reach: a tool is in the list under its
/// name, or the list has what finds it and what runs it.
#[test]
fn whatever_no_list_has_can_be_run_from_it() {
    let tools = tools();
    for scope in TokenScope::ALL {
        let caller = caller(*scope);
        for options in [CORE, ALL] {
            let listed = listed(&tools, &caller, options);
            let listed = names(&listed);
            for tool in tools.all().iter().filter(|tool| tool.is_for(&caller)) {
                let is_run = match finder::runner_of(tool) {
                    Some(finder::Runs::OnlyReading) => listed.contains(&"run_read_tool"),
                    Some(finder::Runs::Changes) => listed.contains(&"run_tool"),
                    None => false,
                };
                let is_found = listed.contains(&"find_tools") && is_run;
                assert!(
                    listed.contains(&tool.name()) || is_found,
                    "{scope:?}, {options:?}: {}",
                    tool.name()
                );
            }
        }
    }
}

/// The list of `all` has every tool under its name but those of the areas that no list has, and each of those
/// areas is one that there are tools about.
#[test]
fn only_the_tools_of_some_areas_are_in_no_list() {
    let tools = tools();
    let all = listed(&tools, &caller(TokenScope::Admin), ALL);
    let all = names(&all);
    for tool in tools.all() {
        let area = tool.route().group.as_str();
        let is_run_by_another =
            tool.reached() == Reached::ByFinding || FOUND_WITH_FULL_ACCESS.contains(&tool.name());
        let is_away = ONLY_FOUND.contains(&area) && is_run_by_another;
        assert_eq!(all.contains(&tool.name()), !is_away, "{}", tool.name());
    }
    for area in ONLY_FOUND {
        let mut theirs = tools.all().iter().filter(|tool| is_only_found(tool));
        assert!(
            theirs.any(|tool| tool.route().group.as_str() == area),
            "{area}"
        );
    }
}

/// `run_tool` runs these for a token with full access, so "always allow" for it covers them. A person is promised
/// that it covers nothing that shares, deletes for good or changes a name that others see: none of these does the
/// first two, which the routes say themselves. The third is for whoever adds one to the list to see, as the list
/// says: no route tells whose name it changes.
#[test]
fn what_is_found_with_full_access_neither_shares_nor_deletes_for_good() {
    let tools = tools();
    for name in FOUND_WITH_FULL_ACCESS {
        let tool = tools.find(name).unwrap();
        assert_eq!(tool.reached(), Reached::ByName, "{name}");
        assert_eq!(tool.needs(), TokenScope::Full, "{name}");
        let changes = matches!(tool.effect(), Effect::Add | Effect::Change);
        assert!(changes && is_only_found(tool), "{name}");
        assert_eq!(finder::runner_of(tool), Some(finder::Runs::Changes));
    }
    // Everything else that only its own name reaches is in the list of whoever may use it, and is run by nothing.
    let admin = caller(TokenScope::Admin);
    for options in [CORE, ALL] {
        let listed = listed(&tools, &admin, options);
        let listed = names(&listed);
        for tool in tools.all() {
            let is_grave =
                tool.reached() == Reached::ByName && !FOUND_WITH_FULL_ACCESS.contains(&tool.name());
            if is_grave {
                assert!(listed.contains(&tool.name()), "{}", tool.name());
                assert_eq!(finder::runner_of(tool), None, "{}", tool.name());
            }
        }
    }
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

/// An "always allow" for a tool that runs others must never cover these.
#[test]
fn what_is_reached_only_by_name_asks_a_person() {
    let mut count = 0;
    for tool in tools().all() {
        let is_grave = tool.reached() == Reached::ByName;
        let meta = define(tool).meta.map(|meta| Value::Object(meta.0));
        let asks = json!({ "anthropic/requiresUserInteraction": true });
        assert_eq!(meta, is_grave.then_some(asks), "{}", tool.name());
        count += usize::from(is_grave);
    }
    assert!(count > 10, "{count}");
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
