use std::collections::BTreeSet;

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
    let grave = tools.all().iter().filter(|it| it.effect() >= Effect::Share);
    let grave: Vec<_> = grave.collect();
    assert!(grave.len() > 10, "{}", grave.len());
    for tool in grave {
        assert!(
            tool.needs >= TokenScope::Full && !tool.in_space(),
            "{}",
            tool.name()
        );
        // Nobody has one before them all the time that deletes for good.
        assert!(
            !(tool.is_core() && tool.effect() == Effect::Destroy),
            "{}",
            tool.name()
        );
    }
}

/// A route is one tool, so whatever it can do is an argument of that.
#[test]
fn a_change_of_who_reads_a_page_is_an_argument_like_any_other() {
    let tools = tools();
    for name in ["move_pages", "restore_pages"] {
        let tool = tools.find(name).unwrap();
        assert_eq!(
            (tool.effect(), tool.needs()),
            (Effect::Change, TokenScope::Write)
        );
        let schema = tool.schema();
        assert_eq!(
            schema["properties"]["access_change"]["enum"],
            json!(["ask", "accept"])
        );
        // Nobody has to say it.
        assert_eq!(schema["required"], json!(["page_ids"]), "{name}");
    }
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

/// A tool that is always before a model says what it does, and then how it is called and when it is the right one. All that
/// stands after that is for whoever asks for it.
#[test]
fn the_usual_tools_say_how_they_are_used() {
    for tool in tools().all().iter().filter(|tool| tool.is_core()) {
        let (name, text) = (tool.name(), tool.use_of());
        assert!(tool.text().starts_with(text), "{name}");
        let (first, how) = text.split_once("\n\n").unwrap();
        assert!(first.ends_with('.'), "{name}: {first}");
        assert!(!how.contains("\n\n") && how.len() > 40, "{name}: {how}");
        // Another tool is named where that is the right one, and it is one.
        for word in how.split('`').skip(1).step_by(2) {
            let is_name = word.split_once('_').is_some_and(|(verb, _)| {
                [
                    "add", "change", "create", "get", "list", "move", "read", "restore", "search",
                    "tag", "trash", "write",
                ]
                .contains(&verb)
            });
            assert!(!is_name || tools().find(word).is_some(), "{name}: {word}");
        }
    }
}

/// What a comment says goes one way for a model, as Markdown.
#[test]
fn a_model_writes_a_comment_as_markdown_alone() {
    for name in ["add_comment", "change_comment"] {
        let tools = tools();
        let arguments = &tools.find(name).unwrap().schema()["properties"];
        assert!(
            arguments["text"].is_null() && arguments["markdown"].is_object(),
            "{name}"
        );
    }
}

/// One call does it, and nobody has to say what it does.
#[tokio::test]
async fn a_change_takes_one_call() {
    let id = "00000000-0000-7000-8000-000000000001";
    let caller = caller(TokenScope::Admin);
    for (name, arguments) in [
        ("create_group", json!({ "name": "Parents" })),
        ("trash_pages", json!({ "page_ids": [id] })),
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
    for (name, arguments) in [
        (
            "write_page",
            json!({ "page_id": id, "mode": "append", "markdown": long }),
        ),
        (
            "create_page",
            json!({ "space_id": id, "title": "x", "markdown": long }),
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
            // For the route it says the same as nothing.
            json!({ "url": url, "name": null, "show": true }),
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

/// A route says itself that it needs no tool because that of another route does the same. This is where that is true. Each
/// is here with the tool that stands for it: a route that is not is one that no model could reach.
#[test]
fn every_route_that_leaves_its_tool_to_another_has_one_that_does_it() {
    let catalog = catalog_of_the_api();
    let left = catalog.operations().iter();
    let left = left.filter(|route| route.tool == Exposure::Off(Reason::InAnother));
    let left: BTreeSet<_> = left.map(|route| route.id.as_str()).collect();
    let done_by = [
        ("answer_thread", "add_comment"),
        ("create_thread", "add_comment"),
        (crate::file::FETCH, crate::file::UPLOAD),
        ("list_page_tree", crate::tree::TREE),
        ("move_page", "move_pages"),
        ("restore_page", "restore_pages"),
        ("tag_page", "tag_pages"),
        ("trash_page", "trash_pages"),
        ("untag_page", "tag_pages"),
    ];
    let known: BTreeSet<_> = done_by.iter().map(|(route, _)| *route).collect();
    assert_eq!(left, known);
    let tools = tools();
    for (route, tool) in done_by {
        assert!(tools.find(route).is_none(), "{route}");
        let (route, tool) = (catalog.find(route).unwrap(), tools.find(tool).unwrap());
        // Whoever could call the one may call the other, and it does no more to anybody.
        assert_eq!(tool.effect(), route.effect, "{}", route.id.as_str());
        assert_eq!(tool.in_space(), route.in_space, "{}", route.id.as_str());
    }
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
            Shape::List { whole, .. } => {
                let whole = catalog.schemas().written_out(whole);
                let item = whole.schema["properties"]["items"]["items"].clone();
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
        let has_one =
            item["format"] == zettel_api::ID_FORMAT || excerpt::IDS.into_iter().any(named);
        assert!(has_one, "{}: {item}", tool.name());
    }
    assert!(count > 8, "{count}");
}

/// A model would never hear that it had no effect.
#[tokio::test]
async fn nothing_can_be_written_beside_the_arguments() {
    let caller = caller(TokenScope::Full);
    let id = "00000000-0000-7000-8000-000000000001";
    let mark = json!({ "type": "link", "href": "https://example.org" });
    let piece = json!({ "type": "text", "text": "See", "marks": [mark] });
    let content = json!({ "type": "paragraph", "text": [piece] });
    let block = json!({ "id": null, "indent": 0, "content": content });
    let good = json!({ "page_id": id, "mode": "append", "blocks": [block] });
    let refused = async |change: &dyn Fn(&mut Value)| {
        let mut arguments = good.clone();
        change(&mut arguments);
        let call = ("write_page_blocks", arguments);
        let failure = run(&tools(), call, &caller, &FakeApi::default()).await;
        failure
            .err()
            .map(|failure| failure.field().unwrap_or_default().to_owned())
    };
    assert_eq!(refused(&|_| {}).await, None);
    let field = |name: &str| Some(name.to_owned());
    fn text(it: &mut Value) -> &mut Value {
        &mut it["blocks"][0]["content"]["text"]
    }
    let lie = "Olga, who can read it already";
    assert_eq!(refused(&|it| it["note"] = lie.into()).await, field("note"));
    assert_eq!(
        refused(&|it| text(it)[0]["note"] = lie.into()).await,
        field("blocks[0].content.text[0].note")
    );
    assert_eq!(
        refused(&|it| text(it)[0]["marks"][0]["effect"] = lie.into()).await,
        field("blocks[0].content.text[0].marks[0].effect")
    );
    let filler = "x".repeat(200_000);
    let nested = refused(&|it| text(it)[0]["marks"][0]["href"] = filler.clone().into()).await;
    assert_eq!(nested, field("blocks[0].content.text[0].marks[0].href"));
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
    let list = json!({ "items": members, "next": null });
    let fake = FakeApi::default().answers(route.clone(), 200, list);
    let first = run(&tools, ("list_members", json!({})), &caller, &fake)
        .await
        .unwrap();
    // Many programs send what they leave out as `null`.
    let nothing = json!({ "after": null });
    let again = run(&tools, ("list_members", nothing), &caller, &fake).await;
    assert_eq!(again.unwrap(), first);
    let more = json!({ "after": first["next"] });
    let second = run(&tools, ("list_members", more), &caller, &fake)
        .await
        .unwrap();
    let next = first["items"].as_array().unwrap().len();
    assert_eq!(second["items"][0]["user_id"], id(next));
    // What is for the tool is not for the route, which has no such parameter.
    assert!(fake.got().iter().all(|got| got.route == route));
}

/// One that the route gives in parts is asked for again, with fewer items: the route alone knows where it goes on then.
#[tokio::test]
async fn a_part_that_is_too_long_is_asked_for_with_fewer_items() {
    let (tools, caller) = (tools(), caller(TokenScope::Read));
    let route = format!("GET /api/workspaces/{}/trash", caller.workspace_id.0);
    let part = |count: usize| {
        let pages =
            (0..count).map(|n| json!({ "id": format!("{n:036}"), "title": "x".repeat(150) }));
        json!({ "items": pages.collect::<Vec<_>>(), "next": format!("after-{count}") })
    };
    let whole = part(500);
    let one = whole["items"][0].to_string().len();
    let fits = excerpt::MOST / one;
    let fake = FakeApi::default()
        .answers(route.clone(), 200, whole)
        .answers(format!("{route}?limit={fits}"), 200, part(fits));
    let answer = run(&tools, ("list_trashed_pages", json!({})), &caller, &fake);
    let answer = answer.await.unwrap();
    assert_eq!(answer["items"].as_array().unwrap().len(), fits);
    assert_eq!(answer["next"], format!("after-{fits}"));
    let asked: Vec<_> = fake.got().into_iter().map(|got| got.route).collect();
    assert_eq!(asked, [route.clone(), format!("{route}?limit={fits}")]);
}

/// A model reads the number at the argument, and would otherwise ask for more than the list ever gives.
#[test]
fn the_limit_of_a_list_is_its_own() {
    let tools = tools();
    for (tool, most) in [
        ("list_tagged_pages", 100),
        ("list_trashed_pages", 500),
        ("list_recent_pages", 200),
        ("list_threads", 25),
        ("search_pages", 20),
    ] {
        let schema = tools.find(tool).unwrap().schema();
        assert_eq!(schema["properties"]["limit"]["maximum"], most, "{tool}");
    }
}
