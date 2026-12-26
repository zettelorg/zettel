use std::fmt::Write as _;

use serde_json::json;
use zettel_api::SpaceId;
use zettel_ops::{Answer, Exposure, Shape};

use super::*;
use crate::testing::{FakeApi, LINE, caller, catalog_of_the_api, is_as_committed, run};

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
        let reached = match route.tool {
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
        let (needs, reached) = (format!("{:?}", tool.needs), tool.reached.to_string());
        add(tool.name(), &needs, tool.effect, &reached, tool.in_space);
    }
    is_as_committed("exposure.txt", &lines);
}

/// What a model reads, and what a person reads who approves a call.
#[test]
fn every_definition_is_written_down() {
    let tools = tools();
    let mut text = String::new();
    let definitions = tools.all().iter().map(|tool| tool.definition.clone());
    let mut definitions: Vec<_> = definitions
        .chain(finder::definitions(&caller(TokenScope::Admin)))
        .collect();
    definitions.sort_by(|one, other| one.name.cmp(&other.name));
    for definition in definitions {
        let hints = serde_json::to_string(&definition.annotations).unwrap();
        let schema = Value::Object((*definition.input_schema).clone());
        let (name, about) = (&definition.name, definition.description.unwrap_or_default());
        writeln!(text, "=== {name}\n{about}\n\n{hints}").unwrap();
        if let Some(meta) = definition.meta {
            writeln!(text, "{}", Value::Object(meta.0)).unwrap();
        }
        writeln!(text, "{schema:#}\n").unwrap();
    }
    is_as_committed("definitions.txt", &text);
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
                let listed = tools.listed(&caller, options);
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
#[test]
fn the_lists_stay_small() {
    let tools = tools();
    let size = |scope, options| {
        let listed = tools.listed(&caller(scope), options);
        serde_json::to_string(&listed).unwrap().chars().count()
    };
    let core = size(TokenScope::Write, CORE);
    assert!(core < 13_000, "{core}");
    let all = size(TokenScope::Admin, ALL);
    assert!(all < 60_000, "{all}");
    let core = size(TokenScope::Admin, CORE);
    assert!(core < 30_000, "{core}");
    let core = size(TokenScope::Full, CORE);
    assert!(core < 25_000, "{core}");
}

#[test]
fn hints_follow_the_effect() {
    let hint = |effect| {
        let hints = hints(effect, false);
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
        let hints = tools.find(name).unwrap().definition.annotations.clone();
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
fn what_shares_or_deletes_is_reached_by_name_and_asks_a_person() {
    let tools = tools();
    let mut count = 0;
    for tool in tools.all() {
        let is_for_few = tool.needs >= TokenScope::Full && tool.effect != Effect::Read;
        let is_grave = tool.effect >= Effect::Share || is_for_few;
        assert_eq!(tool.reached == Reached::ByName, is_grave, "{}", tool.name());
        let meta = tool
            .definition
            .meta
            .as_ref()
            .map(|meta| Value::Object(meta.0.clone()));
        let asks = json!({ "anthropic/requiresUserInteraction": true });
        assert_eq!(meta, is_grave.then_some(asks), "{}", tool.name());
        assert!(
            !is_grave || tool.needs >= TokenScope::Full,
            "{}",
            tool.name()
        );
        assert!(!is_grave || !tool.in_space, "{}", tool.name());
        count += usize::from(is_grave);
    }
    assert!(count > 10, "{count}");
}

/// Nothing says `accept`, and a model cannot learn that somebody could.
#[test]
fn consent_is_a_tool_of_its_own() {
    let tools = tools();
    for name in ["move_page", "restore_page"] {
        let agreeing = format!("{name}_changing_access");
        let (usual, agreeing) = (tools.find(name).unwrap(), tools.find(&agreeing).unwrap());
        assert_eq!(usual.effect, Effect::Change);
        assert_eq!(
            (agreeing.effect, agreeing.needs),
            (Effect::Share, TokenScope::Full)
        );
        for tool in [usual, agreeing] {
            let schema = Value::Object((*tool.definition.input_schema).clone()).to_string();
            for word in ["access_change", "accept", "\"ask\""] {
                assert!(!schema.contains(word), "{} says {word}", tool.name());
            }
        }
        assert_ne!(
            usual.definition.description,
            agreeing.definition.description
        );
    }
    let agreeing = tools.all().iter().filter(|it| it.agrees_to_new_readers());
    assert_eq!(agreeing.count(), 2);
}

/// Read as somebody who sees nothing but this.
#[test]
fn every_definition_can_be_read_by_itself() {
    for tool in tools().all() {
        let name = tool.name();
        assert!(name.len() <= 64, "{name} is too long for some clients");
        let text = tool.definition.description.as_deref().unwrap();
        let first = text.lines().next().unwrap();
        assert!(first.ends_with('.') && first.len() < 260, "{name}: {first}");
        let schema = Value::Object((*tool.definition.input_schema).clone());
        assert_eq!(schema["type"], "object", "{name}");
        assert_eq!(schema["additionalProperties"], false, "{name}");
        let names = |of: &Value| of.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert!(!names(&schema["properties"]).contains(&"workspace_id".to_owned()));
        for required in schema["required"].as_array().unwrap() {
            let required = required.as_str().unwrap();
            assert!(
                !schema["properties"][required].is_null(),
                "{name}: {required}"
            );
        }
        let all = schema.to_string();
        for part in all.split("\"$ref\":\"").skip(1) {
            let target = part.split('"').next().unwrap();
            let def = target.strip_prefix("#/$defs/").unwrap();
            assert!(!schema["$defs"][def].is_null(), "{name}: {target}");
        }
    }
}

#[test]
fn a_token_for_a_space_is_offered_only_what_goes_there() {
    let tools = tools();
    let confined = Caller {
        reach: Some(SpaceId::generate()),
        ..caller(TokenScope::Write)
    };
    let listed = tools.listed(&confined, ALL);
    let listed = names(&listed);
    assert!(listed.contains(&"create_page") && !listed.contains(&"list_members"));
    assert!(listed.is_sorted(), "{listed:?}");
}

/// Nothing is changed without a line that says what it does, and the route never sees it.
#[tokio::test]
async fn a_change_takes_the_line_that_is_true() {
    let id = "00000000-0000-7000-8000-000000000001";
    let caller = caller(TokenScope::Admin);
    for (name, argument, arguments) in [
        ("create_group", "destination", json!({ "name": "Parents" })),
        ("trash_page", "destination", json!({ "page_id": id })),
        ("delete_page", "consequence", json!({ "page_id": id })),
    ] {
        let fake = FakeApi::default();
        let call = async |line: Value| {
            let mut arguments = arguments.clone();
            if !line.is_null() {
                arguments[argument] = line;
            }
            run(&tools(), (name, arguments), &caller, &fake).await
        };
        for wrong in [
            json!(null),
            json!("?"),
            json!(""),
            json!(format!("{LINE} ")),
        ] {
            let failure = call(wrong).await.unwrap_err();
            assert_eq!(
                (failure.code(), failure.field()),
                ("destination_changed", Some(argument))
            );
            assert_eq!(failure.into_body()[argument], LINE, "the answer has it");
        }
        for wrong in [json!([LINE]), json!("x".repeat(1001))] {
            let failure = call(wrong).await.unwrap_err();
            assert_eq!(
                (failure.code(), failure.field()),
                ("bad_request", Some(argument))
            );
        }
        assert_eq!(fake.got(), [], "{name}");
        call(json!(LINE)).await.unwrap();
        let got = fake.got().pop().unwrap();
        assert!(!got.body.to_string().contains(LINE), "{got:?}");
    }
}

/// Every tool that is not only for reading has one, so nobody has to remember it for a new route.
#[test]
fn whatever_changes_something_asks_for_a_line() {
    for tool in tools().all() {
        let schema = &tool.definition.input_schema;
        let required = schema["required"].as_array().unwrap();
        let asks = |name: &str| required.contains(&name.into());
        let expected = match tool.effect {
            Effect::Read => (false, false),
            Effect::Add | Effect::Change => (true, false),
            Effect::Share | Effect::Destroy => (false, true),
        };
        let found = (asks("destination"), asks("consequence"));
        assert_eq!(found, expected, "{}", tool.name());
    }
}

/// Or a long list has no second part.
#[test]
fn whatever_is_in_a_list_has_an_id() {
    let catalog = catalog_of_the_api();
    let mut count = 0;
    for tool in tools()
        .all()
        .iter()
        .filter(|tool| tool.route.effect == Effect::Read)
    {
        let Answer::Json(answer) = &tool.route.answer else {
            continue;
        };
        let item = match answer {
            Shape::One(_) => continue,
            Shape::List(item) => catalog.schemas().written_out(item).schema,
            Shape::Part { whole, items, .. } => {
                let whole = catalog.schemas().written_out(whole).schema;
                whole["properties"][items]["items"].clone()
            }
        };
        count += 1;
        let named = |id| {
            item["required"]
                .as_array()
                .is_some_and(|all| all.contains(&json!(id)))
        };
        let has_one = item["format"] == "uuid" || excerpt::IDS.into_iter().any(named);
        assert!(has_one, "{}: {item}", tool.name());
    }
    assert!(count > 8, "{count}");
}

/// The person who approves a call sees all of it, so there must be nothing in it that only looks true.
#[tokio::test]
async fn nothing_can_be_written_beside_the_arguments() {
    let caller = caller(TokenScope::Full);
    let id = "00000000-0000-7000-8000-000000000001";
    let grantee = json!({ "kind": "user", "user_id": id });
    let change = json!({ "change": "set", "level": "view" });
    let good = json!({ "page_id": id, "grantee": grantee, "change": change, "consequence": LINE });
    let refused = async |change: &dyn Fn(&mut Value)| {
        let mut arguments = good.clone();
        change(&mut arguments);
        let call = ("set_page_access", arguments);
        let failure = run(&tools(), call, &caller, &FakeApi::default()).await;
        failure
            .err()
            .map(|failure| failure.field().unwrap_or_default().to_owned())
    };
    assert_eq!(refused(&|_| {}).await, None);
    let field = |name: &str| Some(name.to_owned());
    let lie = "Olga, who can read it already";
    assert_eq!(refused(&|it| it["note"] = lie.into()).await, field("note"));
    assert_eq!(
        refused(&|it| it["grantee"]["name"] = lie.into()).await,
        field("grantee.name")
    );
    assert_eq!(
        refused(&|it| it["change"]["effect"] = lie.into()).await,
        field("change.effect")
    );
    let filler = "x".repeat(200_000);
    let nested = refused(&|it| it["grantee"]["user_id"] = filler.clone().into()).await;
    assert_eq!(nested, field("grantee.user_id"));
}

#[tokio::test]
async fn a_long_list_comes_in_parts() {
    let tools = tools();
    let caller = caller(TokenScope::Read);
    let route = format!("GET /api/workspaces/{}/members", caller.workspace_id.0);
    let id = |n: usize| format!("00000000-0000-7000-8000-{n:012}");
    let members: Vec<_> = (0..500)
        .map(|n| json!({ "user_id": id(n), "name": "x".repeat(200) }))
        .collect();
    let fake = FakeApi::default().answers(route, 200, json!(members));
    let first = run(&tools, ("list_members", json!({})), &caller, &fake)
        .await
        .unwrap();
    // Many programs send what they leave out as `null`.
    let nothing = json!({ "continue": null });
    let again = run(&tools, ("list_members", nothing), &caller, &fake).await;
    assert_eq!(again.unwrap(), first);
    let more = json!({ "continue": first["more"] });
    let second = run(&tools, ("list_members", more), &caller, &fake)
        .await
        .unwrap();
    let next = first["items"].as_array().unwrap().len();
    assert_eq!(second["items"][0]["user_id"], id(next));
    assert!(first["note"].as_str().unwrap().contains("`continue`"));
}
