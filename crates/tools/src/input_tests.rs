use std::collections::BTreeSet;

use zettel_api::TokenScope;
use zettel_ops::Catalog;

use super::*;
use crate::Caller;
use crate::testing::{
    FakeApi, caller, catalog, catalog_of_the_api, change, object, reference, run, run_from,
};
use crate::tools::Tools;

/// What the API gets for a call of a tool of today.
async fn sent(name: &str, arguments: Value) -> Result<(String, Value), Failure> {
    let (tools, fake) = (
        Tools::read(&catalog_of_the_api()).unwrap(),
        FakeApi::default(),
    );
    let caller = caller(TokenScope::Admin);
    run(&tools, (name, arguments), &caller, &fake).await?;
    let got = fake.got().pop().unwrap();
    let workspace = caller.workspace_id.0.to_string();
    Ok((got.route.replace(&workspace, "W"), got.body))
}

async fn refused(name: &str, arguments: Value) -> (String, Option<String>) {
    let failure = sent(name, arguments).await.unwrap_err();
    (
        failure.code().to_owned(),
        failure.field().map(str::to_owned),
    )
}

fn bad(field: &str) -> (String, Option<String>) {
    ("bad_request".to_owned(), Some(field.to_owned()))
}

const ONE: &str = "00000000-0000-7000-8000-000000000001";
const TWO: &str = "00000000-0000-7000-8000-000000000002";

#[tokio::test]
async fn arguments_go_where_the_route_wants_them() {
    let sent = async |name, arguments| sent(name, arguments).await.unwrap();
    let none = Value::Null;
    for (name, arguments, route, body) in [
        (
            "get_workspace",
            json!({}),
            "GET /api/workspaces/W".to_owned(),
            none.clone(),
        ),
        (
            "add_group_member",
            json!({ "user_id": TWO, "group_id": ONE }),
            format!("PUT /api/workspaces/W/groups/{ONE}/members/{TWO}"),
            none.clone(),
        ),
        (
            "list_pages",
            json!({ "ids": [ONE, TWO] }),
            format!("GET /api/workspaces/W/pages?ids={ONE}%2C{TWO}"),
            none.clone(),
        ),
        (
            "list_page_tree",
            json!({ "after": ONE }),
            format!("GET /api/workspaces/W/tree?after={ONE}"),
            none.clone(),
        ),
        (
            "list_page_tree",
            json!({ "after": null }),
            "GET /api/workspaces/W/tree".to_owned(),
            none,
        ),
        (
            "rename_group",
            json!({ "group_id": ONE, "name": "Parents" }),
            format!("PATCH /api/workspaces/W/groups/{ONE}"),
            json!({ "name": "Parents" }),
        ),
        (
            "change_space",
            json!({ "space_id": ONE, "body": { "edit": "rename", "name": "Home" } }),
            format!("PATCH /api/workspaces/W/spaces/{ONE}"),
            json!({ "edit": "rename", "name": "Home" }),
        ),
    ] {
        assert_eq!(sent(name, arguments).await, (route, body), "{name}");
    }
}

/// The route would look at something else than what was asked for, or pass over it.
#[tokio::test]
async fn an_argument_that_is_wrong_is_an_error_and_names_itself() {
    for (name, arguments, field) in [
        (
            "rename_group",
            json!({ "group_id": format!("../../{ONE}"), "name": "x" }),
            "group_id",
        ),
        (
            "rename_group",
            json!({ "group_id": format!("{ONE}/members"), "name": "x" }),
            "group_id",
        ),
        (
            "rename_group",
            json!({ "group_id": format!("{ONE}?x=1"), "name": "x" }),
            "group_id",
        ),
        (
            "rename_group",
            json!({ "group_id": 7, "name": "x" }),
            "group_id",
        ),
        ("rename_group", json!({ "name": "x" }), "group_id"),
        (
            "rename_group",
            json!({ "group_id": ONE, "name": "x", "nmae": "y" }),
            "nmae",
        ),
        (
            "get_workspace",
            json!({ "workspace_id": ONE }),
            "workspace_id",
        ),
        ("list_page_tree", json!({ "after": "x&after=y" }), "after"),
        ("list_pages", json!({ "ids": ONE }), "ids"),
        ("list_pages", json!({ "ids": [ONE, "x"] }), "ids"),
        (
            "change_space",
            json!({ "space_id": ONE, "edit": "clear_icon" }),
            "edit",
        ),
        (
            "change_space",
            json!({ "space_id": ONE, "body": "clear_icon" }),
            "body",
        ),
        ("change_space", json!({ "space_id": ONE }), "body"),
    ] {
        assert_eq!(
            refused(name, arguments.clone()).await,
            bad(field),
            "{name} {arguments}"
        );
    }
}

/// An id is written anew, so all its spellings are one and the same address.
#[tokio::test]
async fn an_id_reaches_the_address_only_as_an_id() {
    let odd = format!("urn:uuid:{}", ONE.to_uppercase());
    let (route, _) = sent("rename_group", json!({ "group_id": odd, "name": "x" }))
        .await
        .unwrap();
    assert_eq!(route, format!("PATCH /api/workspaces/W/groups/{ONE}"));
}

/// The place of a page is said in plain arguments, and nobody has to agree to anything twice.
#[tokio::test]
async fn a_page_goes_somewhere_else_by_plain_arguments() {
    let sent = async |name, arguments| sent(name, arguments).await.unwrap().1;
    let to = json!({ "page_id": ONE, "parent_page_id": TWO });
    assert_eq!(
        sent("move_page", to.clone()).await,
        json!({ "parent_page_id": TWO })
    );
    assert_eq!(
        sent("restore_page", to).await,
        json!({ "parent_page_id": TWO })
    );
    let back = json!({ "page_id": ONE });
    assert_eq!(sent("restore_page", back).await, json!({}));
    let beside = json!({ "page_id": ONE, "after_page_id": TWO, "access_change": "ask" });
    assert_eq!(
        sent("move_page", beside).await,
        json!({ "after_page_id": TWO, "access_change": "ask" })
    );
}

/// A client with the old definition hears what the argument is called now.
#[tokio::test]
async fn an_argument_of_before_says_what_it_is_now() {
    let parent = json!({ "in": "page", "page_id": TWO });
    let old = json!({ "page_id": ONE, "parent": parent });
    let failure = sent("move_page", old).await.unwrap_err().into_body();
    assert_eq!(failure["field"], "parent");
    let message = failure["message"].as_str().unwrap();
    assert!(
        message.contains("did you mean `parent_page_id`?"),
        "{message}"
    );
}

/// As `write_page` will be.
fn catalog_with_texts() -> Catalog {
    let word = |word: &str| json!({ "type": "string", "enum": [word] });
    let version = json!({ "type": ["string", "null"] });
    let text = json!({ "type": "string" });
    let types = json!({ "WriteMarkdown": { "oneOf": [
        object(&json!({ "mode": word("append"), "markdown": text })),
        object(&json!({ "mode": word("replace"), "markdown": text, "expected": version })),
    ] } });
    let route = change("change_text", &[], "WriteMarkdown");
    catalog(
        &json!({ "/api/workspaces/{workspace_id}/pages/{page_id}/markdown": { "put": route } }),
        &types,
    )
}

/// The route still takes it from a program of before, and a model is not to learn it.
#[test]
fn a_deprecated_field_is_no_argument() {
    let old = json!({ "type": "string", "deprecated": true });
    let body =
        json!({ "type": "object", "properties": { "title": reference("Title"), "edit": old } });
    let types = json!({ "Title": { "type": "string" }, "ChangeThing": body });
    let route = change("change_thing", &[], "ChangeThing");
    let paths =
        json!({ "/api/workspaces/{workspace_id}/pages/{page_id}/things": { "patch": route } });
    let tools = Tools::read(&catalog(&paths, &types)).unwrap();
    let schema = tools.find("change_thing").unwrap().schema();
    let names: Vec<_> = schema["properties"].as_object().unwrap().keys().collect();
    assert_eq!(names, ["page_id", "title"]);
}

/// Whoever replaces what they have not read undoes somebody else's work without knowing.
#[test]
fn a_text_is_replaced_only_by_whoever_has_read_it() {
    let tools = Tools::read(&catalog_with_texts()).unwrap();
    let call = |body: Value| {
        let arguments = json!({ "page_id": ONE, "body": body });
        let Value::Object(arguments) = arguments else {
            panic!("an object");
        };
        let call = tools
            .find("change_text")
            .unwrap()
            .call(arguments, Uuid::nil());
        call.map(drop)
            .map_err(|failure| failure.field().map(str::to_owned))
    };
    let expected = Err(Some("expected".to_owned()));
    assert_eq!(
        call(json!({ "mode": "replace", "markdown": "x" })),
        expected
    );
    assert_eq!(
        call(json!({ "mode": "replace", "markdown": "x", "expected": null })),
        expected
    );
    assert!(call(json!({ "mode": "replace", "markdown": "x", "expected": "7" })).is_ok());
    assert!(call(json!({ "mode": "append", "markdown": "x" })).is_ok());
}

#[test]
fn a_route_that_would_be_unclear_or_unsafe_as_a_tool_is_refused() {
    let query = |name: &str, schema: &str| json!({ "in": "query", "name": name, "required": true, "schema": reference(schema), "description": "x" });
    let path =
        json!({ "in": "path", "name": "name", "required": true, "schema": reference("Name") });
    let types = json!({
        "Name": { "type": "string" },
        "Same": object(&json!({ "title": reference("Name") })),
        "Plain": object(&json!({ "text": reference("Name") })),
        "Whole": { "oneOf": [reference("Same"), reference("Plain")] },
    });
    let fault = |parameters: &[Value], body: &str| {
        let route = change("change_thing", parameters, body);
        let mut address = "/api/workspaces/{workspace_id}/pages/{page_id}/things".to_owned();
        if parameters.first().is_some_and(|it| it["in"] == "path") {
            address.push_str("/{name}");
        }
        let catalog = catalog(&json!({ address: { "patch": route } }), &types);
        Tools::read(&catalog).err().map(|it| it.fault)
    };
    let same = |name: &str| Some(Fault::SameName(name.to_owned()));
    assert_eq!(fault(&[], "Plain"), None);
    assert_eq!(fault(&[query("name", "Name")], "Plain"), None);
    assert_eq!(fault(&[query("title", "Name")], "Same"), same("title"));
    assert_eq!(fault(&[query("body", "Name")], "Whole"), same("body"));
    assert_eq!(
        fault(&[path], "Plain"),
        Some(Fault::Parameter("name".to_owned()))
    );
    assert_eq!(
        fault(&[query("thing", "Plain")], "Same"),
        Some(Fault::Parameter("thing".to_owned()))
    );
}

#[tokio::test]
async fn answers_and_errors_become_something_a_model_can_read() {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let caller = caller(TokenScope::Read);
    let workspace = caller.workspace_id.0;
    let ask = async |status: u16, body: Value| {
        let route = format!("GET /api/workspaces/{workspace}/groups");
        let fake = FakeApi::default().answers(route, status, body);
        let answer = run(&tools, ("list_groups", json!({})), &caller, &fake).await;
        answer.map_err(Failure::into_body)
    };
    assert_eq!(
        ask(200, json!([{ "a": 1 }])).await,
        Ok(json!({ "items": [{ "a": 1 }] }))
    );
    assert_eq!(ask(200, json!({ "a": 1 })).await, Ok(json!({ "a": 1 })));
    assert_eq!(ask(204, json!(1)).await, Ok(json!({ "done": true })));
    let error = json!({ "code": "conflict", "message": "a name", "field": "name" });
    let mut with_wait = error.clone();
    with_wait["retry_after"] = 7.into();
    assert_eq!(ask(409, error).await, Err(with_wait));
    let internal = Err(Failure::internal().into_body());
    assert_eq!(ask(200, Value::Null).await, internal);
    assert_eq!(ask(502, Value::Null).await, internal);
    assert_eq!(ask(500, json!({ "sql": "SELECT" })).await, internal);
}

/// The route finds out by itself who it is, and from where. Nothing else of the outer request is passed on.
#[tokio::test]
async fn a_request_is_the_callers_own() {
    let tools = Tools::read(&catalog_of_the_api()).unwrap();
    let (fake, caller): (_, Caller) = (FakeApi::default(), caller(TokenScope::Read));
    let address = "192.0.2.7:4711".parse::<std::net::SocketAddr>().unwrap();
    let outer = axum::http::Request::post("/api/mcp")
        .header("x-forwarded-for", "198.51.100.1")
        .header("x-forwarded-for", "10.0.0.1")
        .header("cookie", "zettel_session=1")
        .header("origin", "https://evil.test")
        .extension(axum::extract::ConnectInfo(address));
    let (outer, ()) = outer.body(()).unwrap().into_parts();
    run_from(&tools, ("list_groups", json!({})), &caller, &fake, &outer)
        .await
        .unwrap();
    let got = fake.got().pop().unwrap();
    assert_eq!(got.address, Some(address));
    let names: BTreeSet<&str> = got.headers.keys().map(|name| name.as_str()).collect();
    assert_eq!(names, BTreeSet::from(["authorization", "x-forwarded-for"]));
    assert_eq!(got.headers["authorization"], caller.authorization);
    assert_eq!(got.headers.get_all("x-forwarded-for").iter().count(), 2);
}
