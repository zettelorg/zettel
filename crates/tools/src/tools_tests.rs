use serde_json::json;
use zettel_ops::{Answer, Shape};

use super::*;
use crate::testing::{FakeApi, LINE, caller, catalog_of_the_api, run};

fn tools() -> Tools {
    Tools::read(&catalog_of_the_api()).unwrap()
}

/// An "always allow" for a tool that runs others must never cover these.
#[test]
fn what_shares_or_deletes_is_reached_only_by_name() {
    let tools = tools();
    let mut count = 0;
    for tool in tools.all() {
        let is_for_few = tool.needs >= TokenScope::Full && tool.effect != Effect::Read;
        let is_grave = tool.effect >= Effect::Share || is_for_few;
        assert_eq!(tool.reached == Reached::ByName, is_grave, "{}", tool.name());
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
            let schema = Value::Object(tool.schema().as_ref().clone()).to_string();
            for word in ["access_change", "accept", "\"ask\""] {
                assert!(!schema.contains(word), "{} says {word}", tool.name());
            }
        }
        assert_ne!(usual.text(), agreeing.text());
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
        let text = tool.text();
        let first = text.lines().next().unwrap();
        assert!(first.ends_with('.') && first.len() < 260, "{name}: {first}");
        let schema = Value::Object(tool.schema().as_ref().clone());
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
        let call = async |line: Option<Value>| {
            let mut arguments = arguments.clone();
            if let Some(line) = line {
                arguments[argument] = line;
            }
            run(&tools(), (name, arguments), &caller, &fake).await
        };
        for wrong in [
            None,
            Some(json!(null)),
            Some(json!("?")),
            Some(json!("")),
            Some(json!(format!("{LINE} "))),
        ] {
            let failure = call(wrong.clone()).await.unwrap_err();
            // Whoever asks for the line, or does not know of it, has done nothing wrong.
            let code = match wrong.as_ref().and_then(Value::as_str) {
                None | Some("?") => "destination_needed",
                Some(_) => "destination_changed",
            };
            assert_eq!((failure.code(), failure.field()), (code, Some(argument)));
            assert_eq!(failure.into_body()[argument], LINE, "the answer has it");
        }
        for wrong in [json!([LINE]), json!("x".repeat(100_001))] {
            let failure = call(Some(wrong)).await.unwrap_err();
            assert_eq!(
                (failure.code(), failure.field()),
                ("bad_request", Some(argument))
            );
        }
        assert_eq!(fake.got(), [], "{name}");
        call(Some(json!(LINE))).await.unwrap();
        let got = fake.got().pop().unwrap();
        assert!(!got.body.to_string().contains(LINE), "{got:?}");
    }
}

/// A text without a limit in the document is taken for an id or the like, and refused when it is long. So the text of
/// a page has to say how long it may be, or no program can write one.
#[test]
fn every_text_that_somebody_writes_says_how_long_it_may_be() {
    fn look(schema: &Value, at: &str, found: &mut Vec<String>) {
        let is_short = |name: &str| {
            let own = ["destination", "consequence"].contains(&name);
            own || name.ends_with("_id") || name.ends_with("_ids")
        };
        let has_end = ["maxLength", "enum", "format"]
            .iter()
            .any(|key| !schema[*key].is_null());
        let name = at.rsplit(['/', ' ']).next().unwrap_or_default();
        if schema["type"] == "string" && !has_end && !is_short(name) {
            found.push(at.to_owned());
        }
        for (name, field) in schema["properties"].as_object().into_iter().flatten() {
            look(field, &format!("{at}/{name}"), found);
        }
        for (name, def) in schema["$defs"].as_object().into_iter().flatten() {
            look(def, &format!("{at}/{name}"), found);
        }
        for variant in schema["oneOf"].as_array().into_iter().flatten() {
            look(variant, at, found);
        }
        if schema["items"].is_object() {
            look(&schema["items"], at, found);
        }
    }
    let mut found = Vec::new();
    for tool in tools().all() {
        look(
            &Value::Object(tool.schema().as_ref().clone()),
            tool.name(),
            &mut found,
        );
    }
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn a_long_text_goes_through() {
    let id = "00000000-0000-7000-8000-000000000001";
    let caller = caller(TokenScope::Write);
    let long = "x".repeat(300_000);
    let body = json!({ "mode": "append", "markdown": long });
    let place = json!({ "in": "space", "space_id": id });
    for (name, arguments) in [
        (
            "write_page",
            json!({ "page_id": id, "body": body, "destination": LINE }),
        ),
        (
            "create_page",
            json!({ "parent": place, "order": { "to": "last" }, "title": "x", "markdown": long, "destination": LINE }),
        ),
    ] {
        let fake = FakeApi::default();
        run(&tools(), (name, arguments), &caller, &fake)
            .await
            .unwrap();
        assert_eq!(fake.got()[0].body["markdown"], json!(long), "{name}");
    }
}

/// The route gets the file itself, with its length, as from everybody else.
#[tokio::test]
async fn a_file_is_written_as_base64_and_sent_as_it_is() {
    let id = "00000000-0000-7000-8000-000000000001";
    let caller = caller(TokenScope::Write);
    let call = async |content: Value| {
        let fake = FakeApi::default();
        let arguments =
            json!({ "page_id": id, "name": "a b.json", "content": content, "destination": LINE });
        let told = run(&tools(), ("upload_file", arguments), &caller, &fake).await;
        told.map(|_| fake.got().pop().unwrap())
    };
    // `{"a":1}`
    let got = call(json!("eyJhIjoxfQ==")).await.unwrap();
    let workspace = caller.workspace_id.0;
    let route = format!("POST /api/workspaces/{workspace}/pages/{id}/files?name=a+b.json");
    assert_eq!((got.route, got.body), (route, json!({ "a": 1 })));
    assert_eq!(got.headers["content-type"], "application/octet-stream");
    assert_eq!(got.headers["content-length"], "7");
    for wrong in [json!("{\"a\":1}"), json!(null), json!("A".repeat(960_000))] {
        let failure = call(wrong).await.unwrap_err();
        assert_eq!(
            (failure.code(), failure.field()),
            ("bad_request", Some("content"))
        );
    }
}

/// Every tool that is not only for reading has one, so nobody has to remember it for a new route.
#[test]
fn whatever_changes_something_asks_for_a_line() {
    for tool in tools().all() {
        let schema = tool.schema();
        let required = schema["required"].as_array().unwrap();
        // It can be left out: that is how a program gets it.
        assert!(
            !["destination", "consequence"]
                .iter()
                .any(|line| required.contains(&json!(line)))
        );
        let asks = |name: &str| schema["properties"][name].is_object();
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
    // The tree is a text, and its parts are those of the route.
    for tool in tools().all().iter().filter(|tool| tool.list.is_some()) {
        let Answer::Json(answer) = &tool.route.answer else {
            continue;
        };
        let item = match answer {
            Shape::One(_) => continue,
            Shape::List(item) => catalog.schemas().written_out(item).schema,
            Shape::Part { whole, items, .. } => {
                let whole = catalog.schemas().written_out(whole);
                let item = whole.schema["properties"][items]["items"].clone();
                // A type that the answer has in other places too is written beside it.
                let shared = item["$ref"].as_str().and_then(|it| it.rsplit('/').next());
                shared.map_or(item.clone(), |name| whole.defs[name].clone())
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

/// Whether `serde_json` keeps the order of what a model sends depends on what else is built with it.
#[tokio::test]
async fn of_several_wrong_arguments_the_first_by_name_is_named() {
    let caller = caller(TokenScope::Full);
    for arguments in [r#"{"zebra":1,"ant":1}"#, r#"{"ant":1,"zebra":1}"#] {
        let arguments = serde_json::from_str(arguments).unwrap();
        let call = ("list_members", arguments);
        let failure = run(&tools(), call, &caller, &FakeApi::default()).await;
        assert_eq!(failure.unwrap_err().field(), Some("ant"));
    }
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
