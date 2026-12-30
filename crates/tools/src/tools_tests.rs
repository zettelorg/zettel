use serde_json::json;
use zettel_ops::{Answer, Reason, Shape};

use super::*;
use crate::testing::{FakeApi, caller, catalog_of_the_api, run};

fn tools() -> Tools {
    Tools::read(&catalog_of_the_api()).unwrap()
}

/// A token that only writes neither shares nor deletes for good, and one for a space even less.
#[test]
fn what_shares_or_deletes_takes_a_token_that_may() {
    let tools = tools();
    let grave = tools.all().iter().filter(|it| it.effect >= Effect::Share);
    let grave: Vec<_> = grave.collect();
    assert!(grave.len() > 10, "{}", grave.len());
    for tool in grave {
        let is_for_few = tool.needs >= TokenScope::Full && !tool.in_space && !tool.is_core();
        assert!(is_for_few, "{}", tool.name());
    }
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

/// One call does it, and nobody has to say what it does.
#[tokio::test]
async fn a_change_takes_one_call() {
    let id = "00000000-0000-7000-8000-000000000001";
    let caller = caller(TokenScope::Admin);
    for (name, arguments) in [
        ("create_group", json!({ "name": "Parents" })),
        ("trash_page", json!({ "page_id": id })),
        ("delete_page", json!({ "page_id": id })),
    ] {
        let fake = FakeApi::default();
        let done = run(&tools(), (name, arguments), &caller, &fake).await;
        assert_eq!(done.unwrap(), json!({ "done": true }));
        let got = fake.got();
        assert_eq!(got.len(), 1, "{name}: {got:?}");
        let tool = got[0].by.as_ref().map(|(tool, _)| tool.as_str());
        assert_eq!(tool, Some(name));
    }
}

/// A client with an old definition hears that the argument is gone.
#[test]
fn no_tool_asks_for_a_line() {
    for tool in tools().all() {
        for line in ["destination", "consequence"] {
            let asked = &tool.schema()["properties"][line];
            assert!(asked.is_null(), "{}: {line}", tool.name());
        }
    }
}

/// A text without a limit in the document is taken for an id or the like, and refused when it is long. So the text of
/// a page has to say how long it may be, or no program can write one.
#[test]
fn every_text_that_somebody_writes_says_how_long_it_may_be() {
    fn look(schema: &Value, at: &str, found: &mut Vec<String>) {
        let is_short = |name: &str| name.ends_with("_id") || name.ends_with("_ids");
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
        ("write_page", json!({ "page_id": id, "body": body })),
        (
            "create_page",
            json!({ "parent": place, "order": { "to": "last" }, "title": "x", "markdown": long }),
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
        let arguments = json!({ "page_id": id, "name": "a b.json", "content": content });
        let told = run(&tools(), ("upload_file", arguments), &caller, &fake).await;
        told.map(|_| fake.got().pop().unwrap())
    };
    // `{"a":1}`
    let got = call(json!("eyJhIjoxfQ==")).await.unwrap();
    let workspace = caller.workspace_id.0;
    let route =
        format!("POST /api/workspaces/{workspace}/pages/{id}/files?name=a+b.json&show=true");
    assert_eq!((got.route, got.body), (route, json!({ "a": 1 })));
    assert_eq!(got.headers["content-type"], "application/octet-stream");
    assert_eq!(got.headers["content-length"], "7");
    for wrong in [json!("{\"a\":1}"), json!("A".repeat(960_000))] {
        let failure = call(wrong).await.unwrap_err();
        assert_eq!(
            (failure.code(), failure.field()),
            ("bad_request", Some("content"))
        );
    }
}

/// The API has a route for each way in which a file comes, and a model has one tool. What it does not say is said the way
/// that it is meant: the page shows the file.
#[tokio::test]
async fn a_file_with_an_address_goes_to_the_route_that_fetches_it() {
    let id = "00000000-0000-7000-8000-000000000001";
    let url = "https://example.org/a.png";
    let caller = caller(TokenScope::Write);
    let call = async |arguments: Value| {
        let fake = FakeApi::default();
        let told = run(&tools(), ("upload_file", arguments), &caller, &fake).await;
        told.map(|_| fake.got().pop().unwrap())
    };
    let workspace = caller.workspace_id.0;
    let route = format!("POST /api/workspaces/{workspace}/pages/{id}/files/fetch");
    for (arguments, body) in [
        (
            json!({ "page_id": id, "url": url }),
            json!({ "url": url, "show": true }),
        ),
        (
            json!({ "page_id": id, "url": url, "content": null, "name": null, "show": null }),
            json!({ "url": url, "show": true }),
        ),
        (
            json!({ "page_id": id, "url": url, "name": "a b.png", "show": false }),
            json!({ "url": url, "name": "a b.png", "show": false }),
        ),
    ] {
        let got = call(arguments).await.unwrap();
        assert_eq!((got.route, got.body), (route.clone(), body));
        // It is one tool, whichever route it asks.
        assert_eq!(got.by.map(|(tool, _)| tool).as_deref(), Some("upload_file"));
        assert!(got.headers.contains_key("change-key"));
    }
    for (wrong, field) in [
        (json!({ "page_id": id }), "url"),
        (
            json!({ "page_id": id, "url": url, "content": "aGk=" }),
            "content",
        ),
        // Without an address nobody knows what it is called.
        (json!({ "page_id": id, "content": "aGk=" }), "name"),
        (json!({ "page_id": id, "url": 7 }), "url"),
    ] {
        let failure = call(wrong.clone()).await.unwrap_err();
        let told = (failure.code(), failure.field());
        assert_eq!(told, ("bad_request", Some(field)), "{wrong}");
    }
}

/// A route says itself that it needs no tool because another one asks it. This is where that is true.
#[test]
fn every_route_that_leaves_its_tool_to_another_has_one_that_asks_it() {
    let catalog = catalog_of_the_api();
    let left = catalog.operations().iter();
    let left = left.filter(|route| route.tool == Exposure::Off(Reason::InAnother));
    let left: Vec<_> = left.map(|route| route.id.as_str()).collect();
    assert_eq!(left, [crate::file::FETCH]);
    let tools = tools();
    assert!(tools.find(crate::file::FETCH).is_none());
    let upload = tools.find(crate::file::UPLOAD).unwrap();
    let schema = upload.schema();
    let names: Vec<_> = schema["properties"].as_object().unwrap().keys().collect();
    assert_eq!(names, ["content", "name", "page_id", "show", "url"]);
    assert_eq!(schema["required"], json!(["page_id"]));
    assert_eq!(schema["properties"]["url"]["type"], "string");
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

/// A route passes over what it does not know, and a model would never hear that it had no effect.
#[tokio::test]
async fn nothing_can_be_written_beside_the_arguments() {
    let caller = caller(TokenScope::Full);
    let id = "00000000-0000-7000-8000-000000000001";
    let grantee = json!({ "kind": "user", "user_id": id });
    let change = json!({ "change": "set", "level": "view" });
    let good = json!({ "page_id": id, "grantee": grantee, "change": change });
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
